# Booth demo: residential master-plan showcase

A booth demo for real-estate exhibitors at Cityscape. Build a residential compound on a grid in a couple
of minutes, then flip to a polished touchscreen showcase where visitors explore the master plan and leave
their email.

No backend, no accounts: leads stay in the browser (`localStorage`) and export as CSV.

```bash
npm install
npm run dev      # opens straight into the demo compound, showcase mode
npm run build    # static build in dist/ — serve it from any machine at the booth
```

## The 90-second demo

1. **Open the app.** The demo compound is already there in Arabic. Buildings ripple in, the camera swoops down
   and starts a slow orbit; cars drive, people walk, the crane turns.
2. **Tap a tower.** The camera flies to it and the unit card slides up → **Register Interest** → email →
   **Send me the brochure**. Confetti, a thank-you and a scannable QR code. (Tap **EN** first for English judges.)
   **Or go inside:** **Explore floors & homes** → the tower opens into its 20 floors, every home coloured by
   availability → tap **2 bedrooms** to filter → pick floor 12 → home **1203** (plan, area, facing, view, price)
   → **Take the 3D tour**: the dollhouse, then **Walk inside** from room to room, with the real view of the
   compound from that floor outside the windows. Try a villa block too: majlis, stairs, roof terrace and pool.
3. **Flip to the editor** (pencil, top corner). Draw an **Avenue** (click points, Enter), switch to **Free**
   and drop a **Tower** next to it: it turns to follow the curve and hugs the pavement. Residences jump by 120.
4. **Site → search a district** (e.g. “Al Narjis, Riyadh”): the compound sits in the real neighbourhood with
   landmarks and distances. *(Needs internet; skip if the booth is offline.)*
5. **Get proposal:** fill the exhibitor’s company and email, tick consent → a one-page proposal with a snapshot
   of their plan → **Download PDF**.
6. **Leads → Export CSV.** “And that's a lead list the booth team takes home.”

Leave the showcase alone for 60 seconds and the attract screen takes over; the language resets for the next visitor.

### بالعربية: سيناريو العرض (90 ثانية)

1. **افتح التطبيق:** المشروع النموذجي جاهز بالعربية، والمباني تظهر تباعاً والكاميرا تدور، والسيارات والمشاة والرافعة تتحرك.
2. **المس برجاً:** تطير الكاميرا إليه وتظهر البطاقة ← **سجّل اهتمامك** ← البريد ← **أرسل لي الكتيّب**: احتفال ورسالة شكر ورمز QR.
   **أو ادخل المبنى:** **استكشف الأدوار والوحدات** ← ينفتح البرج إلى 20 دوراً وكل وحدة ملوّنة حسب توفرها ← فلتر **غرفتا نوم** ← الدور 12 ← الوحدة **1203** (المخطط والمساحة والواجهة والإطلالة والسعر) ← **ابدأ الجولة ثلاثية الأبعاد**: مخطط ثلاثي الأبعاد ثم **تجوّل بالداخل** من غرفة لأخرى، والإطلالة الحقيقية من ذلك الدور تظهر من النوافذ. جرّب الفلل أيضاً: المجلس والدرج والسطح والمسبح.
3. **المحرر:** ارسم **شارعاً منحنياً** (نقاط ثم Enter)، ثم اختر **حر** وضع **برجاً** بجانبه: يدور مع المنحنى ويلتصق بالرصيف، ويزيد العدد 120 وحدة.
4. **الموقع ← ابحث عن حي** (مثل "النرجس، الرياض"): يظهر المشروع وسط الحي الحقيقي مع المعالم والمسافات. *(يحتاج إنترنت)*
5. **عرض سعر:** شركة العارض وبريده والموافقة ← عرض من صفحة واحدة بصورة مخططه ← **تنزيل PDF**.
6. **العملاء ← تصدير CSV:** "وهذه قائمة العملاء التي يأخذها فريق الجناح معه".

## Booth checklist

- Open with `?fps` once on the booth PC and check it stays near 60; use `?fx=off` on a weak machine.
- Kiosk mode: Chrome `--kiosk http://localhost:8080` (or **F** for full screen). The screen is kept awake in
  showcase; right-click/long-press menus are disabled; if the GPU or the page ever fails, the app shows
  “Resuming…” and reloads itself (leads are kept).
- Export leads at the end of every day (**Leads → Export CSV**): they live only in this browser.

## Inside the buildings: floors, homes and walk-throughs

Every residential building has a sales inventory derived from it (no data entry): the **tower** has a lobby and
20 floors of six homes round a central core (1–3 bedrooms), the **mid-rise** five floors of eight homes round a
shaded courtyard, a **villa block** three villas (4–5 bedrooms, majlis, maid’s room, roof annex, pool), and
**Phase 2** is the same tower sold off-plan. Counts always match the residences in the header.

- **Explorer** (unit card → *Explore floors & homes*): the building opens into its floors; homes are coloured by
  status (available / reserved / sold) or layout. Filter by bedrooms or *available only*; tap a floor to lift the
  floors above away and see the real plans with unit numbers; tap a home for its card: bedrooms, baths, internal
  and balcony area, floor, facing (true compass, follows the building and the real site), what the windows look
  onto (park, mosque, skyline…), price, and the floor plan with room names and areas.
- **Walk-through** (*Take the 3D tour*): a furnished model of that exact home in its own window: a dollhouse
  view, then *Walk inside*: tap a room (or the floor, or the mini plan) and the camera walks there through the
  doorways, up the villa stairs, onto the balcony or the roof terrace. *Auto tour* plays it hands-free (the
  booth won’t drop to the attract screen meanwhile). Outside the windows is the real view: the city rendered
  once from that home’s balcony at its floor height.
- **Register interest** from a home records it on the lead (`Unit` column in the CSV), e.g. `1203 · 2 BR · 110 m²`.

Prices, availability shares and per-floor premiums are illustrative demo values in
[`src/config/inventory.ts`](src/config/inventory.ts) (`showPrices: false` shows *Price on request*). Plans are
generated by [`src/lib/plans.ts`](src/lib/plans.ts) and floors/units by [`src/lib/inventory.ts`](src/lib/inventory.ts).

## Saudi architecture

Buildings and interiors follow Saudi vernacular and contemporary Riyadh (Salmani) design:

- **Najdi Villa** (2×2), **Townhouses** (3×2), **Souq** (3×2) and **Office Tower** (2×2) are in the editor
  toolbar next to the original types. Every building has Najdi details: stepped *shurfat* parapets,
  triangular *furjat* openings, mud-brick tones, timber beam ends, date palms and square tapering minarets.
- The **Najdi Villa**, **Villa Block** (three Salmani villas), **Townhouses**, **Souq** and **Office Tower** use
  hand-modelled, textured GLB models in [`public/models/`](public/models/) (about 1.5 MB together, Draco-compressed, preloaded in the
  background). They were built in Blender from the scripts in [`assets-src/blender/`](assets-src/blender/)
  (`saudi_lib.py` = procedural textures and Saudi building parts, `najdi_villa.py`, `salmani.py`,
  `souq_office.py`, `community.py`); the `.blend` files and preview renders are alongside.
- **Community amenities** (concept briefs in [`assets-src/blender/CONCEPTS.md`](assets-src/blender/CONCEPTS.md), chosen for
  Saudi family buyers and developers): **Compound Gate**, **Clubhouse & Padel**, **Family Clinic** and **Heritage Hotel**,
  all Blender models, in the toolbar and in the demo compound.
- **Model library** (Editor → *Model library*): the stock of every hand-made model (11, incl. the **Sales Pavilion** and
  the **Exhibition Centre** from the Cityscape 2025 research) with studio thumbnails (`public/thumbs/`), footprint and
  residences, filtered by Homes / Community / Business; tapping a card picks it as the build tool. To regenerate: in
  Blender's Python console `exec` `saudi_lib.py`, call `standard_materials()`, `exec` the model script, call
  its `build_*()` function, then `export_glb(obj, path)`. The procedural model is the loading/error fallback.
- **Inside**: carved gypsum frieze, mashrabiya lattice on majlis windows, sadu-woven floor seating, brass
  lanterns, dallah and incense burner, painted Najdi front door. **Outside**: crenellated boundary walls,
  tensile car shade, date palms, and a black goat-hair tent majlis with a fire pit on the roof terrace.

## Exhibitor data: brand, price list, floor plans, 3D models

Editor → **Exhibitor data** opens the studio. Nothing needs code or a rebuild, and it works offline.

| Tab | What the booth team does |
| --- | --- |
| **Brand** | Project names (Arabic/English), tagline, developer, colour, logo, opening language, idle time, brochure link, optional staff PIN. |
| **Price list** | Download a CSV template listing every home in the plan. Fill `indoor_m2`, `outdoor_m2`, price, status and view in Excel, then save as CSV UTF-8 and upload. Floor and layout values are checked against each unit; Arabic headers and status words (متاح / محجوز / مباع) are accepted, and invalid rows are listed by line. |
| **Floor plans** | Upload the architect's plan image per layout (villas: one per floor); visitors see it on the home card. **Trace for 3D**: draw a rectangle per room over the image (or start from the standard layout and adjust) and the walk-through uses that real layout. |
| **3D models** | Upload one combined GLB (glTF 2.0, metres; Draco/Meshopt compression supported) per building or for every building of a type. It may contain exterior and interior-floor geometry; the explorer reveals vertical floor sections from the model. Unit boundaries and unit metadata are not inferred from arbitrary GLB geometry. Fit to the plot or real size, rotate, scale and lift live. |
| **Packs** | Save the master plan on screen into the pack, **export a single `.mpb` file**, import it on the booth kiosk, switch exhibitors, go back to the demo. |

**Apply on this screen** saves the pack and restarts the app with it. Everything lives in the browser (IndexedDB);
export the pack to keep a copy. What to ask the exhibitor for is listed in the Packs tab.

Converting what architects usually send (done by our team, not in the kiosk): Revit / ArchiCAD → IFC or FBX →
Blender → glTF; SketchUp → glTF exporter; then `npx @gltf-transform/cli optimize in.glb out.glb --compress meshopt`
to shrink it. Plans in PDF → export each layout page as PNG.

## Arabic / English

The whole interface is bilingual with full right-to-left layout and a bundled Arabic font (Cairo), so it works offline.
Visitors switch with the **عربي / EN** button. The booth opens in `defaultLanguage` from `src/config/branding.ts`
(Arabic by default). Translations live in [`src/i18n/ar.ts`](src/i18n/ar.ts), keyed by the English text; buildings
can carry an Arabic `nameAr`.

## Rebranding for an exhibitor

Everything lives in [`src/config/branding.ts`](src/config/branding.ts):

| Field | What it does |
| --- | --- |
| `brandColor` | The one accent color: header mark, buttons, lead sheet, selection ring and pin, confetti. Text on it switches between black and white automatically. |
| `projectName`, `tagline`, `developer` | Header, attract screen, lead sheet, CSV and file names. |
| `projectNameAr`, `taglineAr`, `developerAr` | The same in Arabic. |
| `defaultLanguage` | `'ar'` or `'en'`: the language the booth opens in. |
| `logo` | Path to an image in `public/` (e.g. `"/logo.svg"`). `null` uses the built-in mark tinted with `brandColor`. |
| `brochureUrl` | Where the thank-you QR code points. Empty = the QR encodes a confirmation message instead. |
| `idleSeconds` | Seconds of no touch before the attract screen. |

## Editor

| Tool | Key | Notes |
| --- | --- | --- |
| Tower / Mid-Rise / Villa Block / Park | 1–4 | 120 / 40 / 24 / 0 units. Ghost shows blue when it fits, red when blocked. |
| Avenue | 5 | Click points and a smooth curved road follows (live blue preview). Click the last point, double-click or Enter to finish; Esc cancels. Snaps to roads and other avenues. Cars drive both lanes. |
| Grid road | 6 | Click-drag to draw. Palms line it and cars drive on it automatically. |
| Roundabout / Parking | 7–8 | Road pieces with circling traffic / parked cars. Avenues can run into roundabouts. |
| Green | 9 | Click-drag to paint landscaping. |
| Mosque / Mall / School / Phase 2 | — | Community buildings with their own cards; Phase 2 is a tower under construction with an animated crane and a “Coming soon” status. |
| Move | M | Click a building to pick it up; it follows the pointer and hugs roads. Click to drop, R / E rotate (90° steps against a road), Esc puts it back. |
| Delete | X | Click a building or avenue to remove it; drag to erase roads and greens. |
| Undo | Ctrl/Cmd+Z | Multi-level. A whole drag stroke undoes in one step. |

- **Grid / Free placement** (top of the toolbar, or `G`): Free places buildings anywhere at any angle. Near a road they turn to follow it and slide back to the pavement edge, curved avenues included. `R` / `E` rotate 15° (Shift = 90°), or use the on-screen buttons on touch. Collisions use the rotated footprint.
- **Expand city**: each click adds five editable cells on every edge, up to 60 × 60. Use the existing road, green, avenue and building tools in the expanded area; existing features stay in place, the original plot remains outlined, and expansion is undoable and saved with the project.
- **Look:** Realistic (default: textured asphalt, grass and pavers, reflective curtain-wall glass with lit windows, ambient occlusion and bloom), Golden hour (pastel maquette) or Daylight, switch at the bottom of the toolbar. Post-processing turns itself off on slow GPUs; add `?fx=on` to keep it on.
- **Detailed buildings (Realistic look):** procedurally generated, textured designs: glass slab, limestone setback, round glass with helipad, tapered green-glass spire, white residential, Gulf sand towers; limestone, brick, white-balcony and sand mid-rises; stucco villas with pools. Shopfront podiums, rooftop AC units and tanks, lit windows. All generated in code (`src/scene/facades.ts`, `src/scene/detailed.ts`).
- **Alive:** detailed cars with head- and tail-lights on every road, residents walking pavements, the promenade and park paths, palms swaying in the wind.
- Right-drag orbits, scroll zooms (two fingers on touch). `Tab` flips between Editor and Showcase.
- **New Project** resets to the curated example in [`examples/demo-compound.json`](examples/demo-compound.json).
- **Save** downloads the layout as JSON; **Open** loads one back.

## Real-world sites and exhibitor proposals

- **Site** (editor bar): put the compound on real land. Search a district, paste coordinates or a Google Maps
  link, and the real neighbourhood loads around the plot from OpenStreetMap: buildings as a white massing model,
  roads, parks, and nearby landmarks with distances. The grid aligns to the local streets automatically and the
  sun comes from the real golden-hour direction. Needs internet; bake sites for offline booths with
  `npm run site:fetch -- --id <slug> --lat <lat> --lon <lon> --area "Name"` (add `--find-vacant` for a showcase plot).
- **Get proposal** (editor bar): an exhibitor fills a short form (with consent), the app snapshots their plan and
  generates a one-page proposal they can save as PDF. Packages and prices live in
  [`src/config/offer.ts`](src/config/offer.ts) (prices default to "Custom quote"). Offers appear in **Leads →
  Exhibitor offers** with CSV export.

## Performance

Built to stay smooth on unknown booth hardware:

- **One draw call per detailed building:** all facades live in one texture atlas and share one material;
  roughness, metalness, reflection and window glow are per-vertex data.
- **Instancing** for every repeated thing: cars (grid and avenue traffic), people, palms, shrubs, road tiles.
- **Pixel budget:** rendering is capped at ~3.7 MP (about 1440p), so a 4K kiosk renders at ~0.65x and upscales.
- **Adaptive quality:** resolution steps down/up with the measured frame rate; post-processing turns off only
  if the lowest resolution is still too slow.
- **Free-placement broad phase:** nearby road cells and avenue samples are queried through cached spatial
  buckets; exact oriented-box and distance checks still decide collisions.
- **Static shadows:** the shadow map re-renders only while something changes (edits, pop-in, sun/look);
  moving cars use soft contact shadows instead.
- **Code splitting:** the visitor screen loads first (~430 KB gzipped); the editor, staff panels,
  post-processing, map tools, QR and confetti load on demand.
- Demo compound, Realistic look: ~65 draw calls per frame (was ~380).

URL switches for the booth: `?fps` shows a frame-rate meter, `?fx=on` keeps post-processing on,
`?fx=off` forces it off, `?quality=fixed` disables adaptation.

## Tests

```bash
npm test           # unit tests (Vitest): placement rules, rotated collisions, road snapping,
                   # OpenStreetMap processing, project files, CSV, translations
npm run test:e2e   # browser tests (Playwright): judging demo path, Arabic flow, free placement
                   # with save/load, move tool, and a draw-call performance budget
npm run benchmark  # browser draw-call/mesh budget and frame-time sample
```

First run of the browser tests on a new machine: `npx playwright install chromium`.

## How it's built

React + Vite + TypeScript, Three.js via `@react-three/fiber`, Zustand, Framer Motion, Tailwind.

- `src/scene/` — the 3D world. One golden-hour light rig (`Lighting.tsx`); buildings are procedural
  low-poly models merged into one draw call each (`models.ts`); roads, greens, palms and shrubs are
  instanced. The demo compound renders in roughly 80 draw calls.
- `src/scene/CameraRig.tsx` — every camera move: intro swoop, showcase orbit, fly-to-building, attract
  drift and the editor view.
- `src/store/useStore.ts` — layout, tools, undo history, selection and lead flow.
- `src/ui/` — the HTML overlay: editor toolbar and HUD, showcase header, unit card / lead sheet, leads panel.
