// LiDAR upload and processing service, mounted on the Rsbuild dev and preview servers
// (rsbuild.config.ts -> server.setup). It receives LAS / LAZ files (and an optional GeoTIFF
// orthophoto) in resumable chunks, runs the Rust converter (`mpt lidar --profile web|mobile`,
// `mpt extract`) one job at a time, streams its progress to the browser (Server-Sent Events) and
// publishes:
//   web     public/tiles/uploads/<slug>/tileset.json           -> /?tileset=/tiles/uploads/<slug>/tileset.json
//   mobile  public/tiles/uploads/<slug>-mobile/ + mobile.json  -> public/downloads/<slug>-mobile.zip
//   gis     public/gis/<slug>/*.geojson + summary.json         -> public/downloads/<slug>-gis.zip
//
// Safety: it only answers requests from this machine (set LIDAR_ALLOW_LAN=1 to allow the local
// network), only accepts .las/.laz/.tif/.tiff names, never builds paths from user text except a
// sanitised slug, and only ever runs the converter binary with fixed arguments.
// Limits: LIDAR_MAX_GB (default 20) per job.
import { spawn } from 'node:child_process'
import { createReadStream, createWriteStream, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { randomBytes } from 'node:crypto'
import { join, resolve, sep, relative } from 'node:path'
import { Zip, ZipPassThrough } from 'fflate'

const ROOT = resolve(import.meta.dirname, '..')
const BIN = join(ROOT, 'rust', 'target', 'release', process.platform === 'win32' ? 'mpt.exe' : 'mpt')
const JOBS = join(ROOT, '.lidar-jobs')
const PUBLIC = join(ROOT, 'public')
const UPLOADS = join(PUBLIC, 'tiles', 'uploads')
const DOWNLOADS = join(PUBLIC, 'downloads')
const GIS = join(PUBLIC, 'gis')
const MAX_BYTES = (Number(process.env.LIDAR_MAX_GB) || 20) * 1e9
const FILE_RE = /^[\w.\- ]{1,120}\.(las|laz|tif|tiff)$/i
const ID_RE = /^[a-z0-9]{16}$/

/** Progress milestones from the converter's log (fraction of one target). */
const STAGES = [
  [/lidar: profile/, 0.02, 'start'],
  [/points in \d+ file/, 0.08, 'read'],
  [/lidar: classes/, 0.35, 'classify'],
  [/terrain raster/, 0.5, 'terrain'],
  [/buildings reconstructed/, 0.72, 'buildings'],
  [/lidar: \d+ trees/, 0.85, 'trees'],
  [/mobile\.json written|done in/, 0.97, 'write'],
  // mpt extract
  [/extract: roads/, 0.45, 'roads'],
  [/extract: \d+ water/, 0.55, 'water'],
  [/extract: \d+ buildings/, 0.8, 'buildings'],
  [/extract: \d+ trees/, 0.9, 'trees'],
]

const jobs = new Map()
let running = null
const queue = []

const slugify = (s) =>
  String(s ?? '')
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 40) || 'lidar'

const inside = (base, p) => {
  const r = relative(base, p)
  return r && !r.startsWith('..') && !r.includes(':') && !r.startsWith(sep)
}

function save(job) {
  const { listeners, proc, ...rest } = job
  writeFileSync(join(JOBS, job.id, 'job.json'), JSON.stringify(rest, null, 2))
}

function emit(job, event) {
  if (event.log) {
    job.log.push(event.log)
    if (job.log.length > 400) job.log.splice(0, job.log.length - 400)
  }
  const data = `data: ${JSON.stringify({ ...event, state: job.state, progress: job.progress, stage: job.stage, results: job.results, error: job.error })}\n\n`
  for (const res of job.listeners) res.write(data)
}

function publicJob(job) {
  const { listeners, proc, ...rest } = job
  return rest
}

function loadJobs() {
  mkdirSync(JOBS, { recursive: true })
  for (const id of readdirSync(JOBS)) {
    const f = join(JOBS, id, 'job.json')
    if (!ID_RE.test(id) || !existsSync(f)) continue
    try {
      const job = { ...JSON.parse(readFileSync(f, 'utf8')), listeners: new Set() }
      if (job.state === 'running' || job.state === 'queued') job.state = 'failed', (job.error = 'interrupted (server restarted)')
      jobs.set(id, job)
    } catch {
      /* ignore a broken job file */
    }
  }
}

function readBody(req, limit = 1e5) {
  return new Promise((ok, fail) => {
    let size = 0
    const chunks = []
    req.on('data', (c) => {
      size += c.length
      if (size > limit) fail(new Error('body too large')), req.destroy()
      else chunks.push(c)
    })
    req.on('end', () => ok(Buffer.concat(chunks)))
    req.on('error', fail)
  })
}

const send = (res, code, body) => {
  res.statusCode = code
  res.setHeader('Content-Type', 'application/json; charset=utf-8')
  res.setHeader('Cache-Control', 'no-store')
  res.end(JSON.stringify(body))
}

function gisResult(slug) {
  const dir = join(GIS, slug)
  const zip = join(DOWNLOADS, `${slug}-gis.zip`)
  if (!existsSync(join(dir, 'summary.json'))) return null
  let summary = null
  try {
    summary = JSON.parse(readFileSync(join(dir, 'summary.json'), 'utf8'))
  } catch {
    /* unreadable summary */
  }
  return {
    slug,
    target: 'gis',
    dir: `/gis/${slug}/`,
    // the web tileset of the same upload, if any: the map link overlays the layers on it
    tileset: existsSync(join(UPLOADS, slug, 'tileset.json')) ? `/tiles/uploads/${slug}/tileset.json` : null,
    preview: existsSync(join(dir, 'preview.png')) ? `/gis/${slug}/preview.png` : null,
    files: readdirSync(dir).filter((f) => f.endsWith('.geojson')).map((f) => `/gis/${slug}/${f}`),
    summary,
    zip: existsSync(zip) ? `/downloads/${slug}-gis.zip` : null,
    bytes: existsSync(zip) ? statSync(zip).size : null,
    modified: statSync(join(dir, 'summary.json')).mtimeMs,
  }
}

function datasets() {
  const gis = existsSync(GIS) ? readdirSync(GIS).map(gisResult).filter(Boolean) : []
  if (!existsSync(UPLOADS)) return gis.sort((a, b) => b.modified - a.modified)
  return readdirSync(UPLOADS)
    .filter((d) => existsSync(join(UPLOADS, d, 'tileset.json')))
    .map((d) => {
      const mobile = existsSync(join(UPLOADS, d, 'mobile.json'))
      const zip = join(DOWNLOADS, `${d}.zip`)
      return {
        slug: d,
        target: mobile ? 'mobile' : 'web',
        tileset: `/tiles/uploads/${d}/tileset.json`,
        zip: mobile && existsSync(zip) ? `/downloads/${d}.zip` : null,
        bytes: mobile && existsSync(zip) ? statSync(zip).size : null,
        modified: statSync(join(UPLOADS, d, 'tileset.json')).mtimeMs,
      }
    })
    .concat(gis)
    .sort((a, b) => b.modified - a.modified)
}

/** Store the files of `dir` (already compressed tiles) in a zip, streaming. */
function zipDir(dir, out) {
  return new Promise((ok, fail) => {
    const ws = createWriteStream(out)
    const zip = new Zip((err, chunk, final) => {
      if (err) return fail(err)
      ws.write(chunk)
      if (final) ws.end(ok)
    })
    const files = []
    const walk = (d) => {
      for (const e of readdirSync(d, { withFileTypes: true })) (e.isDirectory() ? walk : (p) => files.push(p))(join(d, e.name))
    }
    walk(dir)
    const next = (i) => {
      if (i === files.length) return zip.end()
      const entry = new ZipPassThrough(relative(dir, files[i]).split(sep).join('/'))
      zip.add(entry)
      const rs = createReadStream(files[i])
      rs.on('data', (c) => entry.push(c))
      rs.on('end', () => (entry.push(new Uint8Array(0), true), next(i + 1)))
      rs.on('error', fail)
    }
    next(0)
  })
}

function runTarget(job, target, index, count) {
  return new Promise((ok, fail) => {
    const slug = target === 'mobile' ? `${job.slug}-mobile` : job.slug
    const base = target === 'gis' ? GIS : UPLOADS
    const out = join(base, slug)
    if (!inside(base, out)) return fail(new Error('bad output path'))
    rmSync(out, { recursive: true, force: true })
    const dir = join(JOBS, job.id, 'input')
    const clouds = job.files.filter((f) => /\.(las|laz)$/i.test(f.name)).map((f) => join(dir, f.name))
    const image = job.files.find((f) => /\.tiff?$/i.test(f.name))
    const o = job.options
    const args = target === 'gis' ? ['extract', ...clouds, '-o', out, '--name', slug] : ['lidar', ...clouds, '-o', out, '--profile', target, '--name', slug]
    if (image && target !== 'gis') args.push('--imagery', join(dir, image.name))
    if (o.epsg) args.push('--epsg', String(o.epsg))
    if (o.origin) args.push('--origin', `${o.origin.lat},${o.origin.lon}`)
    if (target !== 'gis') {
      if (!o.buildings) args.push('--no-buildings')
      if (!o.trees) args.push('--no-trees')
    }
    if (o.mobilePoints && target === 'mobile') args.push('--points')
    if (!o.points && target === 'web') args.push('--no-points')
    emit(job, { log: `▶ ${target}: mpt ${args.slice(1).map((a) => (a.startsWith(ROOT) ? relative(ROOT, a) : a)).join(' ')}` })
    const proc = spawn(BIN, args, { cwd: ROOT, windowsHide: true })
    job.proc = proc
    let tail = ''
    const onText = (buf) => {
      tail += buf.toString()
      const lines = tail.split(/\r?\n/)
      tail = lines.pop()
      for (const line of lines.filter(Boolean)) {
        for (const [re, frac, stage] of STAGES) {
          if (re.test(line)) {
            job.stage = `${target}:${stage}`
            job.progress = Math.max(job.progress, (index + frac) / count)
          }
        }
        emit(job, { log: line })
      }
    }
    proc.stdout.on('data', onText)
    proc.stderr.on('data', onText)
    proc.on('error', fail)
    proc.on('close', async (code) => {
      job.proc = null
      if (tail) emit(job, { log: tail })
      if (job.state === 'cancelled') return fail(new Error('cancelled'))
      if (code !== 0) return fail(new Error(`converter exited with code ${code}`))
      if (target === 'gis') {
        mkdirSync(DOWNLOADS, { recursive: true })
        emit(job, { log: `packing ${slug}-gis.zip` })
        try {
          await zipDir(out, join(DOWNLOADS, `${slug}-gis.zip`))
        } catch (e) {
          return fail(e)
        }
        job.results.gis = gisResult(slug)
        return ok()
      }
      const res = { tileset: `/tiles/uploads/${slug}/tileset.json` }
      if (target === 'web') res.view = `/?tileset=${encodeURIComponent(res.tileset)}`
      else {
        mkdirSync(DOWNLOADS, { recursive: true })
        const zip = join(DOWNLOADS, `${slug}.zip`)
        emit(job, { log: `packing ${slug}.zip` })
        try {
          await zipDir(out, zip)
        } catch (e) {
          return fail(e)
        }
        res.zip = `/downloads/${slug}.zip`
        res.bytes = statSync(zip).size
        res.manifest = `/tiles/uploads/${slug}/mobile.json`
      }
      job.results[target] = res
      ok()
    })
  })
}

async function pump() {
  if (running || !queue.length) return
  const job = queue.shift()
  running = job
  job.state = 'running'
  job.started = Date.now()
  job.progress = 0
  emit(job, { log: `job ${job.id} started` })
  try {
    for (const [i, t] of job.targets.entries()) await runTarget(job, t, i, job.targets.length)
    job.state = 'done'
    job.progress = 1
    job.stage = 'done'
    if (!job.options.keepInputs) rmSync(join(JOBS, job.id, 'input'), { recursive: true, force: true })
    emit(job, { log: `done in ${((Date.now() - job.started) / 1000).toFixed(0)} s` })
  } catch (e) {
    if (job.state !== 'cancelled') job.state = 'failed'
    job.error = e.message
    emit(job, { log: `✖ ${e.message}` })
  }
  job.finished = Date.now()
  save(job)
  running = null
  pump()
}

function serveStatic(req, res, next) {
  // outputs written after `rsbuild build` are not in dist/: serve them from public/ in preview too
  const url = decodeURIComponent(req.url.split('?')[0])
  if (!url.startsWith('/tiles/uploads/') && !url.startsWith('/downloads/') && !url.startsWith('/gis/')) return next()
  const file = resolve(PUBLIC, '.' + url)
  if (!inside(PUBLIC, file) || !existsSync(file) || !statSync(file).isFile()) return next()
  const type = file.endsWith('.geojson')
    ? 'application/geo+json'
    : file.endsWith('.json')
      ? 'application/json'
      : file.endsWith('.png')
        ? 'image/png'
        : file.endsWith('.zip')
          ? 'application/zip'
          : 'application/octet-stream'
  res.setHeader('Content-Type', type)
  res.setHeader('Content-Length', statSync(file).size)
  if (file.endsWith('.zip') || file.endsWith('.geojson')) res.setHeader('Content-Disposition', `attachment; filename="${url.split('/').pop()}"`)
  createReadStream(file).pipe(res)
}

const LOOPBACK = new Set(['127.0.0.1', '::1', '::ffff:127.0.0.1'])

export function createLidarService() {
  loadJobs()
  return async function lidarService(req, res, next) {
    const url = new URL(req.url, 'http://local')
    const path = url.pathname
    if (!path.startsWith('/api/lidar')) return serveStatic(req, res, next)
    if (!LOOPBACK.has(req.socket.remoteAddress) && process.env.LIDAR_ALLOW_LAN !== '1') return send(res, 403, { error: 'LiDAR processing is only available on this computer' })
    try {
      const parts = path.split('/').filter(Boolean).slice(2) // after api/lidar
      const m = req.method
      if (m === 'GET' && parts[0] === 'status') {
        return send(res, 200, { ok: true, converter: existsSync(BIN), maxBytes: MAX_BYTES, running: running?.id ?? null, queued: queue.length })
      }
      if (m === 'GET' && parts[0] === 'datasets') return send(res, 200, datasets())
      if (parts[0] !== 'jobs') return send(res, 404, { error: 'not found' })
      if (m === 'GET' && parts.length === 1) return send(res, 200, [...jobs.values()].map(publicJob).sort((a, b) => b.created - a.created).slice(0, 30))
      if (m === 'POST' && parts.length === 1) {
        const body = JSON.parse((await readBody(req)).toString() || '{}')
        const targets = ['web', 'mobile', 'gis'].filter((t) => body.targets?.includes(t))
        if (!targets.length) return send(res, 400, { error: 'choose web, mobile and/or gis' })
        const epsg = body.epsg ? Number(body.epsg) : null
        if (epsg !== null && !(Number.isInteger(epsg) && epsg > 1000 && epsg < 100000)) return send(res, 400, { error: 'bad EPSG code' })
        const lat = Number(body.origin?.lat)
        const lon = Number(body.origin?.lon)
        const origin = body.origin && Math.abs(lat) <= 90 && Math.abs(lon) <= 180 ? { lat, lon } : null
        const id = randomBytes(8).toString('hex')
        const job = {
          id,
          name: String(body.name ?? '').slice(0, 80) || 'LiDAR',
          slug: slugify(body.name),
          targets,
          options: { epsg, origin, buildings: body.buildings !== false, trees: body.trees !== false, points: body.points !== false, mobilePoints: !!body.mobilePoints, keepInputs: !!body.keepInputs },
          files: [],
          state: 'uploading',
          progress: 0,
          stage: 'upload',
          log: [],
          results: {},
          created: Date.now(),
          listeners: new Set(),
        }
        mkdirSync(join(JOBS, id, 'input'), { recursive: true })
        jobs.set(id, job)
        save(job)
        return send(res, 201, publicJob(job))
      }
      const job = ID_RE.test(parts[1] ?? '') ? jobs.get(parts[1]) : null
      if (!job) return send(res, 404, { error: 'no such job' })
      if (m === 'GET' && parts.length === 2) return send(res, 200, publicJob(job))
      if (m === 'GET' && parts[2] === 'events') {
        res.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-store', Connection: 'keep-alive' })
        res.write(`data: ${JSON.stringify({ state: job.state, progress: job.progress, stage: job.stage, results: job.results, error: job.error, history: job.log })}\n\n`)
        job.listeners.add(res)
        req.on('close', () => job.listeners.delete(res))
        return
      }
      if (m === 'PUT' && parts[2] === 'files' && parts[3]) {
        // resumable chunk: ?offset=<bytes already stored>
        const name = decodeURIComponent(parts[3])
        if (job.state !== 'uploading') return send(res, 409, { error: 'job is not accepting files' })
        if (!FILE_RE.test(name)) return send(res, 400, { error: 'only .las, .laz, .tif or .tiff files' })
        const file = join(JOBS, job.id, 'input', name)
        if (!inside(join(JOBS, job.id, 'input'), file)) return send(res, 400, { error: 'bad file name' })
        const have = existsSync(file) ? statSync(file).size : 0
        const offset = Number(url.searchParams.get('offset') ?? 0)
        if (offset !== have) return send(res, 409, { error: 'offset mismatch', have })
        const total = job.files.reduce((s, f) => s + (f.name === name ? 0 : f.size), 0) + have + Number(req.headers['content-length'] ?? 0)
        if (total > MAX_BYTES) return send(res, 413, { error: `job is limited to ${MAX_BYTES / 1e9} GB` })
        await new Promise((ok, fail) => {
          const ws = createWriteStream(file, { flags: 'a' })
          req.pipe(ws)
          ws.on('finish', ok)
          ws.on('error', fail)
          req.on('error', fail)
        })
        const size = statSync(file).size
        const f = job.files.find((x) => x.name === name)
        if (f) f.size = size
        else job.files.push({ name, size })
        return send(res, 200, { name, size })
      }
      if (m === 'POST' && parts[2] === 'start') {
        if (job.state !== 'uploading') return send(res, 409, { error: `job is ${job.state}` })
        if (!job.files.some((f) => /\.(las|laz)$/i.test(f.name))) return send(res, 400, { error: 'upload at least one .las or .laz file' })
        if (!existsSync(BIN)) return send(res, 503, { error: 'converter not built: run npm run mpt:build' })
        job.state = 'queued'
        job.stage = 'queued'
        queue.push(job)
        save(job)
        emit(job, { log: `queued (${queue.length} ahead incl. this one)` })
        pump()
        return send(res, 202, publicJob(job))
      }
      if (m === 'DELETE' && parts.length === 2) {
        const was = job.state
        job.state = 'cancelled'
        job.proc?.kill()
        const qi = queue.indexOf(job)
        if (qi >= 0) queue.splice(qi, 1)
        rmSync(join(JOBS, job.id, 'input'), { recursive: true, force: true })
        emit(job, { log: 'cancelled' })
        if (was !== 'running') save(job)
        return send(res, 200, publicJob(job))
      }
      return send(res, 404, { error: 'not found' })
    } catch (e) {
      return send(res, 500, { error: e.message })
    }
  }
}
