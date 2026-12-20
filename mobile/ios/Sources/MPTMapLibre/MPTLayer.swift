import Foundation
import MapLibre
import Metal
import MetalKit
import MptCore
import simd

/// An MPT3D tileset (LiDAR, city context, 3D models) drawn inside a MapLibre Native map (Metal).
///
/// LOD selection, frustum culling, load priority and the memory budget run in the shared Rust
/// core (MptCore.xcframework, rust/crates/mpt-runtime), the same code the web platform runs as
/// WASM and Android runs through libmpt.so. This class uploads tiles and draws them.
///
/// ```swift
/// MPTLayer.load(url: URL(string: "https://example.com/tiles/site/tileset.json")!) { result in
///     if case .success(let layer) = result { style.addLayer(layer) }
/// }
/// ```
public final class MPTLayer: MLNCustomStyleLayer {
    public struct Options {
        /// Pixels of geometric error allowed on screen before refining (lower = sharper, heavier).
        public var maxScreenError = 16.0
        /// Decoded tile budget in MB.
        public var budgetMB = 300.0
        /// Extra height of the tileset origin above the map surface, in metres.
        public var heightMetres = 0.0
        /// LiDAR point size in pixels.
        public var pointSize: Float = 2
        /// Colour LiDAR by ASPRS classification instead of RGB.
        public var classColors = false
        public init() {}
    }

    public enum LoadError: Error { case runtime(String) }

    private let baseURL: URL
    private let options: Options
    private let runtime: OpaquePointer
    private let device: MTLDevice
    private let session: URLSession
    private let lock = NSLock()           // arrivals, tiles, visible
    private var arrivals: [Arrival] = []
    private var tiles: [UInt32: GpuTile] = [:]
    private var visible: [UInt32] = []
    private var pipelines: Pipelines?

    /// Fetch tileset.json and build a layer; `done` runs on the main queue.
    public static func load(url: URL, identifier: String = "mpt3d-\(UUID().uuidString)", options: Options = Options(), done: @escaping (Result<MPTLayer, Error>) -> Void) {
        URLSession.shared.dataTask(with: url) { data, response, error in
            let result: Result<MPTLayer, Error>
            if let error {
                result = .failure(error)
            } else if let data, (response as? HTTPURLResponse).map({ (200..<300).contains($0.statusCode) }) ?? true {
                result = Result { try MPTLayer(identifier: identifier, url: url, tilesetJSON: data, options: options) }
            } else {
                result = .failure(URLError(.badServerResponse))
            }
            DispatchQueue.main.async { done(result) }
        }.resume()
    }

    public init(identifier: String, url: URL, tilesetJSON: Data, options: Options = Options()) throws {
        var o = mpt_default_options()
        o.max_screen_error = options.maxScreenError
        o.budget_bytes = UInt64(options.budgetMB * 1e6)
        guard let rt = tilesetJSON.withUnsafeBytes({ mpt_runtime_new($0.bindMemory(to: UInt8.self).baseAddress, $0.count, o) }) else {
            throw LoadError.runtime(MPTLayer.lastError())
        }
        var origin = [Double](repeating: 0, count: 4)
        guard mpt_runtime_origin(rt, &origin) else {
            mpt_runtime_free(rt)
            throw LoadError.runtime("tileset has no georeference (crs.origin): it cannot be placed on a map")
        }
        guard let device = MTLCreateSystemDefaultDevice() else {
            mpt_runtime_free(rt)
            throw LoadError.runtime("Metal is not available")
        }
        runtime = rt
        baseURL = url
        self.options = options
        self.device = device
        let config = URLSessionConfiguration.default
        config.httpMaximumConnectionsPerHost = 4
        config.requestCachePolicy = .returnCacheDataElseLoad  // tiles are immutable per URL
        session = URLSession(configuration: config)
        super.init(identifier: identifier)
    }

    deinit {
        session.invalidateAndCancel()
        for t in tiles.values { mpt_tile_free(t.tile) }
        for a in arrivals { if let t = a.tile { mpt_tile_free(t.tile) } }
        mpt_runtime_free(runtime)
    }

    // MARK: MLNCustomStyleLayer

    public override func willMove(from mapView: MLNMapView) {
        lock.lock()
        defer { lock.unlock() }
        for t in tiles.values { mpt_tile_free(t.tile) }
        tiles.removeAll()
        visible.removeAll()
        mpt_runtime_reset(runtime)
        pipelines = nil
    }

    public override func draw(in mapView: MLNMapView, with context: MLNStyleLayerDrawingContext) {
        guard let encoder = renderEncoder else { return }
        var requests: [(UInt32, String)] = []
        lock.lock()
        if pipelines == nil { pipelines = Pipelines(device: device, mapView: mapView) }
        guard let pipelines else { lock.unlock(); return }

        // 1. tiles decoded and uploaded off-thread; the runtime may no longer want them
        for a in arrivals {
            guard let t = a.tile else { mpt_runtime_tile_failed(runtime, a.id); continue }
            if mpt_runtime_tile_loaded(runtime, a.id, mpt_tile_gpu_bytes(t.tile)) { tiles[a.id] = t } else { mpt_tile_free(t.tile) }
        }
        arrivals.removeAll()

        // 2. the shared runtime picks tiles and builds the MVP (f64, relative to the tileset)
        var view = MptMapView()
        var proj = context.projectionMatrix
        withUnsafeBytes(of: &proj) { src in
            withUnsafeMutableBytes(of: &view.projection) { $0.copyMemory(from: UnsafeRawBufferPointer(rebasing: src.prefix(128))) }
        }
        view.world_size = 512 * exp2(context.zoomLevel)
        view.viewport_height = Double(context.size.height)
        view.fov_y_radians = Double(context.fieldOfView)
        var frame = MptFrame()
        guard mpt_runtime_update_map(runtime, &view, options.heightMetres, &frame) else { lock.unlock(); return }
        for i in 0..<frame.evict_len {
            if let t = tiles.removeValue(forKey: frame.evict[i]) { mpt_tile_free(t.tile) }
        }
        for i in 0..<frame.load_len {
            let id = frame.load[i]
            requests.append((id, mpt_runtime_content(runtime, id).map { String(cString: $0) } ?? ""))
        }
        visible = Array(UnsafeBufferPointer(start: frame.visible, count: frame.visible_len))
        let mvp = withUnsafeBytes(of: frame.mvp) { Array($0.bindMemory(to: Float.self)) }

        // 3. draw into MapLibre's pass
        encoder.pushDebugGroup("MPT3D")
        encoder.setDepthStencilState(pipelines.depthWrite)
        encoder.setCullMode(.none)  // the map's y-south frame flips winding; draw double-sided
        encoder.setFragmentSamplerState(pipelines.sampler, index: 0)
        for id in visible { if let t = tiles[id] { draw(t, mvp: mvp, encoder: encoder, pipelines: pipelines) } }
        encoder.popDebugGroup()
        lock.unlock()

        for (id, path) in requests { fetch(id, path) }
    }

    /// Feature under a point of the map view (points), as JSON properties, or nil.
    /// Uses the camera of the last drawn frame.
    public func pick(_ point: CGPoint, in mapView: MLNMapView) -> String? {
        let size = mapView.bounds.size
        guard size.width > 0, size.height > 0 else { return nil }
        let ndcX = Double(point.x / size.width) * 2 - 1
        let ndcY = 1 - Double(point.y / size.height) * 2
        lock.lock()
        defer { lock.unlock() }
        var o = [Double](repeating: 0, count: 3), d = [Double](repeating: 0, count: 3)
        guard mpt_runtime_pick_ray(runtime, ndcX, ndcY, &o, &d) else { return nil }
        var best: (MptHit, OpaquePointer)?
        for id in visible {
            guard let t = tiles[id] else { continue }
            var h = MptHit()
            if mpt_tile_pick(t.tile, o, d, &h), best == nil || h.distance < best!.0.distance { best = (h, t.tile) }
        }
        guard let (hit, tile) = best, hit.feature != UInt32.max, let s = mpt_tile_feature_json(tile, hit.layer, hit.feature) else { return nil }
        defer { mpt_string_free(s) }
        return String(cString: s)
    }

    // MARK: loading

    private func fetch(_ id: UInt32, _ path: String) {
        guard let url = URL(string: path, relativeTo: baseURL) else { return arrive(Arrival(id: id, tile: nil)) }
        session.dataTask(with: url) { [weak self] data, response, error in
            guard let self else { return }
            let ok = error == nil && ((response as? HTTPURLResponse).map { (200..<300).contains($0.statusCode) } ?? true)
            self.arrive(Arrival(id: id, tile: ok ? data.flatMap { GpuTile.make(bytes: $0, device: self.device) } : nil))
        }.resume()
    }

    private func arrive(_ a: Arrival) {
        lock.lock()
        arrivals.append(a)
        lock.unlock()
        DispatchQueue.main.async { [weak self] in self?.setNeedsDisplay() }
    }

    private static func lastError() -> String { mpt_last_error().map { String(cString: $0) } ?? "unknown error" }

    // MARK: drawing

    private func draw(_ t: GpuTile, mvp: [Float], encoder: MTLRenderCommandEncoder, pipelines: Pipelines) {
        for l in t.layers {
            var u = Uniforms()
            u.mvp = layerMatrix(mvp, l.offset, l.scale)
            u.lightDir = SIMD4(0.38, 0.83, 0.41, 0)
            u.pointSize = options.pointSize
            u.colorComponents = l.colorComponents
            u.classColors = kClassColors
            var flags: UInt32 = 0
            encoder.setVertexBuffer(l.positions, offset: 0, index: 1)
            for (i, b) in [l.normals, l.uvs, l.colors, l.classes].enumerated() {
                encoder.setVertexBuffer(b ?? pipelines.dummy, offset: 0, index: i + 2)
                if b != nil { flags |= 1 << UInt32(i) }
            }
            if l.kind == UInt32(MPT_LAYER_POINTS) {
                u.mode = 1
                if (options.classColors || l.colors == nil) && l.classes != nil { flags |= 16 }
                u.flags = flags
                encoder.setRenderPipelineState(pipelines.opaque)
                encoder.setVertexBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 0)
                encoder.setFragmentBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 0)
                encoder.drawPrimitives(type: .point, vertexStart: 0, vertexCount: Int(l.vertexCount))
                continue
            }
            guard let indices = l.indices else { continue }
            let groups = l.groups.isEmpty ? [MptGroup(start: 0, count: l.indexCount, material: .max)] : l.groups
            for g in groups {
                var m = MptMaterial(base_color: (1, 1, 1, 1), metallic: 0, roughness: 1, emissive: (0, 0, 0), alpha_mode: 0, alpha_cutoff: 0.5, double_sided: false, base_color_texture: -1, normal_texture: -1, metal_rough_texture: -1, emissive_texture: -1)
                if Int(g.material) < l.materials.count { m = l.materials[Int(g.material)] }
                u.mode = 0
                u.baseColor = SIMD4(m.base_color.0, m.base_color.1, m.base_color.2, m.base_color.3)
                u.emissive = SIMD4(m.emissive.0, m.emissive.1, m.emissive.2, 0)
                u.alphaCutoff = m.alpha_mode == 1 ? m.alpha_cutoff : -1
                let tex = m.base_color_texture >= 0 && Int(m.base_color_texture) < l.textures.count ? l.textures[Int(m.base_color_texture)] : nil
                u.flags = flags | (tex != nil ? 32 : 0)
                let blend = m.alpha_mode == 2
                encoder.setRenderPipelineState(blend ? pipelines.blend : pipelines.opaque)
                encoder.setDepthStencilState(blend ? pipelines.depthTest : pipelines.depthWrite)
                encoder.setVertexBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 0)
                encoder.setFragmentBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 0)
                encoder.setFragmentTexture(tex ?? pipelines.white, index: 0)
                let stride = l.indexType == .uint32 ? 4 : 2
                encoder.drawIndexedPrimitives(type: .triangle, indexCount: Int(g.count), indexType: l.indexType, indexBuffer: indices, indexBufferOffset: Int(g.start) * stride)
            }
            encoder.setDepthStencilState(pipelines.depthWrite)
        }
    }
}

// MARK: - GPU resources

private struct Arrival {
    let id: UInt32
    let tile: GpuTile?  // nil: the load failed
}

private struct GpuLayer {
    var kind: UInt32 = 0
    var offset = SIMD3<Double>(0, 0, 0), scale = SIMD3<Double>(1, 1, 1)
    var vertexCount: UInt32 = 0, indexCount: UInt32 = 0, colorComponents: UInt32 = 4
    var positions: MTLBuffer!
    var normals: MTLBuffer?, uvs: MTLBuffer?, colors: MTLBuffer?, classes: MTLBuffer?, indices: MTLBuffer?
    var indexType: MTLIndexType = .uint16
    var groups: [MptGroup] = []
    var materials: [MptMaterial] = []
    var textures: [MTLTexture?] = []
}

private struct GpuTile {
    let tile: OpaquePointer  // the decoded tile, kept for picking; freed by the layer
    var layers: [GpuLayer] = []

    /// Decode and upload on the calling (network) thread: MTLDevice and MTKTextureLoader are thread-safe.
    static func make(bytes: Data, device: MTLDevice) -> GpuTile? {
        guard let tile = bytes.withUnsafeBytes({ mpt_tile_decode($0.bindMemory(to: UInt8.self).baseAddress, $0.count) }) else { return nil }
        var g = GpuTile(tile: tile)
        let loader = MTKTextureLoader(device: device)
        func buffer(_ p: UnsafeRawPointer?, _ bytes: Int) -> MTLBuffer? {
            guard let p, bytes > 0 else { return nil }
            return device.makeBuffer(bytes: p, length: bytes, options: .storageModeShared)
        }
        for li in 0..<mpt_tile_layer_count(tile) {
            var info = MptLayerInfo()
            guard mpt_tile_layer(tile, li, &info) else { continue }
            let vc = Int(info.vertex_count)
            var l = GpuLayer()
            l.kind = info.kind
            l.offset = SIMD3(info.offset.0, info.offset.1, info.offset.2)
            l.scale = SIMD3(info.scale.0, info.scale.1, info.scale.2)
            l.vertexCount = info.vertex_count
            l.colorComponents = info.color_components
            guard let pos = buffer(info.positions, vc * 6) else { continue }
            l.positions = pos
            l.normals = buffer(info.normals, vc * 6)
            l.uvs = buffer(info.uvs, vc * 8)
            l.colors = buffer(info.colors, vc * Int(info.color_components))
            l.classes = buffer(info.classification, vc)
            if info.kind == UInt32(MPT_LAYER_MESH), info.index_count > 0 {
                l.indexCount = info.index_count
                l.indexType = info.index_size == 4 ? .uint32 : .uint16
                l.indices = buffer(info.indices, Int(info.index_count) * Int(info.index_size))
            }
            for i in 0..<info.group_count {
                var gr = MptGroup()
                if mpt_tile_group(tile, li, i, &gr) { l.groups.append(gr) }
            }
            for i in 0..<info.material_count {
                var m = MptMaterial()
                if mpt_tile_material(tile, li, i, &m) { l.materials.append(m) }
            }
            for i in 0..<info.texture_count {
                var t = MptTexture()
                guard mpt_tile_texture(tile, li, i, &t), let p = t.data else { l.textures.append(nil); continue }
                let data = Data(bytes: p, count: t.len)
                l.textures.append(try? loader.newTexture(data: data, options: [.SRGB: true, .generateMipmaps: true, .textureStorageMode: MTLStorageMode.private.rawValue]))
            }
            g.layers.append(l)
        }
        return g
    }
}

private final class Pipelines {
    let opaque: MTLRenderPipelineState
    let blend: MTLRenderPipelineState
    let depthWrite: MTLDepthStencilState
    let depthTest: MTLDepthStencilState
    let sampler: MTLSamplerState
    let dummy: MTLBuffer
    let white: MTLTexture

    /// Pixel formats must match MapLibre's render pass: read them from its MTKView.
    init?(device: MTLDevice, mapView: MLNMapView) {
        guard let library = try? device.makeDefaultLibrary(bundle: .module) else { return nil }
        let mtk = mapView.subviews.lazy.compactMap { $0 as? MTKView }.first
        let d = MTLRenderPipelineDescriptor()
        d.vertexFunction = library.makeFunction(name: "mpt_vertex")
        d.fragmentFunction = library.makeFunction(name: "mpt_fragment")
        d.colorAttachments[0].pixelFormat = mtk?.colorPixelFormat ?? .bgra8Unorm
        let depth = mtk?.depthStencilPixelFormat ?? .depth32Float_stencil8
        d.depthAttachmentPixelFormat = depth
        if depth == .depth32Float_stencil8 || depth == .stencil8 { d.stencilAttachmentPixelFormat = depth }
        d.rasterSampleCount = mtk?.sampleCount ?? 1
        guard let opaque = try? device.makeRenderPipelineState(descriptor: d) else { return nil }
        let c = d.colorAttachments[0]!
        c.isBlendingEnabled = true
        c.sourceRGBBlendFactor = .sourceAlpha
        c.destinationRGBBlendFactor = .oneMinusSourceAlpha
        c.sourceAlphaBlendFactor = .one
        c.destinationAlphaBlendFactor = .oneMinusSourceAlpha
        guard let blend = try? device.makeRenderPipelineState(descriptor: d) else { return nil }

        let ds = MTLDepthStencilDescriptor()
        ds.depthCompareFunction = .lessEqual
        ds.isDepthWriteEnabled = true
        let dt = MTLDepthStencilDescriptor()
        dt.depthCompareFunction = .lessEqual
        dt.isDepthWriteEnabled = false
        let sd = MTLSamplerDescriptor()
        sd.minFilter = .linear
        sd.magFilter = .linear
        sd.mipFilter = .linear
        sd.sAddressMode = .repeat
        sd.tAddressMode = .repeat
        let td = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm, width: 1, height: 1, mipmapped: false)
        guard let depthWrite = device.makeDepthStencilState(descriptor: ds), let depthTest = device.makeDepthStencilState(descriptor: dt),
              let sampler = device.makeSamplerState(descriptor: sd), let dummy = device.makeBuffer(length: 64), let white = device.makeTexture(descriptor: td) else { return nil }
        var px: [UInt8] = [255, 255, 255, 255]
        white.replace(region: MTLRegionMake2D(0, 0, 1, 1), mipmapLevel: 0, withBytes: &px, bytesPerRow: 4)
        (self.opaque, self.blend, self.depthWrite, self.depthTest, self.sampler, self.dummy, self.white) = (opaque, blend, depthWrite, depthTest, sampler, dummy, white)
    }
}

// MARK: - maths and constants (mirrors mpt_layer.cpp)

/// Must match `struct Uniforms` in MptShaders.metal.
private struct Uniforms {
    var mvp = matrix_identity_float4x4
    var baseColor = SIMD4<Float>(1, 1, 1, 1)
    var emissive = SIMD4<Float>(0, 0, 0, 0)
    var lightDir = SIMD4<Float>(0, 1, 0, 0)
    var alphaCutoff: Float = -1
    var pointSize: Float = 2
    var mode: UInt32 = 0
    var flags: UInt32 = 0
    var colorComponents: UInt32 = 4
    var pad: (UInt32, UInt32, UInt32) = (0, 0, 0)
    var classColors = ClassColors()
}

/// 20 x float4, laid out inline (a Swift array is a pointer).
private struct ClassColors {
    var c: (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>,
            SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>) =
        (.zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero)
}

/// ASPRS classes (same palette as CLASS_COLORS in src/mpt/gpu.ts)
private let kClassColors: ClassColors = {
    let rgb: [(Float, Float, Float)] = [
        (0.6, 0.6, 0.6), (0.6, 0.6, 0.6), (0.66, 0.55, 0.4), (0.55, 0.75, 0.4), (0.35, 0.65, 0.3),
        (0.2, 0.5, 0.2), (0.85, 0.4, 0.35), (0.9, 0.1, 0.9), (0.6, 0.6, 0.6), (0.3, 0.5, 0.9),
        (0.55, 0.5, 0.45), (0.4, 0.4, 0.45), (0.6, 0.6, 0.6), (0.9, 0.8, 0.3), (0.9, 0.8, 0.3),
        (0.7, 0.7, 0.75), (0.9, 0.8, 0.3), (0.7, 0.7, 0.7), (0.9, 0.1, 0.9), (0.6, 0.6, 0.6),
    ]
    var out = ClassColors()
    withUnsafeMutableBytes(of: &out.c) { raw in
        let p = raw.bindMemory(to: SIMD4<Float>.self)
        for (i, c) in rgb.enumerated() { p[i] = SIMD4(c.0, c.1, c.2, 1) }
    }
    return out
}()

/// `mvp * translate(offset) * scale(scale)` in double, cast to float.
private func layerMatrix(_ m: [Float], _ o: SIMD3<Double>, _ s: SIMD3<Double>) -> simd_float4x4 {
    var out = [Float](repeating: 0, count: 16)
    for c in 0..<3 { for r in 0..<4 { out[c * 4 + r] = Float(Double(m[c * 4 + r]) * s[c]) } }
    for r in 0..<4 { out[12 + r] = Float(Double(m[r]) * o.x + Double(m[4 + r]) * o.y + Double(m[8 + r]) * o.z + Double(m[12 + r])) }
    return simd_float4x4(SIMD4(out[0], out[1], out[2], out[3]), SIMD4(out[4], out[5], out[6], out[7]), SIMD4(out[8], out[9], out[10], out[11]), SIMD4(out[12], out[13], out[14], out[15]))
}
