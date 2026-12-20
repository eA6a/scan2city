import Foundation
import MapLibre
import Metal
import MetalKit
import MptCore
import simd

/// LoD2 buildings in a MapLibre Native map (Metal): roofs and walls built at runtime from the
/// footprints and roof attributes of an MLT tileset made by `mpt tiles`, styled with ordinary
/// MapLibre expressions (`roof-color`, `roof-opacity`, `wall-color`, `wall-opacity`, `height-scale`).
///
/// Tile cover, MLT decoding, the LoD2 build, the expression evaluator and the tile matrix run in
/// the shared Rust core (MptCore), the same code as Android and the web layer, so a style looks
/// the same everywhere. This class streams, caches and draws:
/// - at most `maxInFlight` downloads; tiles that left the view are dropped on arrival;
/// - LRU eviction under `memoryMB`; a missing tile is covered by its nearest loaded ancestor;
/// - colour tables are re-evaluated only on a style change, or a zoom change when it matters.
///
/// ```swift
/// MPTLod2Layer.load(url: URL(string: "https://example.com/gis/site/mlt/metadata.json")!,
///                   paint: ["roof-color": ["match", ["get", "roof:shape"], "gabled", "#b5553c", "#8a8a8a"]]) { result in
///     if case .success(let layer) = result { style.addLayer(layer) }
/// }
/// ```
public final class MPTLod2Layer: MLNCustomStyleLayer {
    public struct Options {
        public var memoryMB = 192.0
        public var maxInFlight = 6
        public init() {}
    }

    public enum LoadError: Error { case invalid(String) }

    private struct TileID: Hashable { let z: UInt32, x: UInt32, y: UInt32 }

    private final class Built {
        let id: TileID
        let tile: OpaquePointer?  // MptLod2Tile, nil when empty
        let vertices: MTLBuffer?
        let indices: MTLBuffer?
        let indexCount: Int
        let bytes: Int
        var table: MTLTexture?
        var tableRevision = UInt64.max
        var tableZoom = -1.0
        var lastDrawn = 0
        init(id: TileID, tile: OpaquePointer?, device: MTLDevice) {
            self.id = id
            self.tile = tile
            var m = MptLod2Mesh()
            if let tile, mpt_lod2_tile_mesh(tile, &m), m.index_count > 0, let vp = m.vertices, let ip = m.indices {
                vertices = device.makeBuffer(bytes: vp, length: Int(m.vertex_count) * Int(MPT_LOD2_VERTEX_STRIDE), options: .storageModeShared)
                indices = device.makeBuffer(bytes: ip, length: Int(m.index_count) * 4, options: .storageModeShared)
                indexCount = Int(m.index_count)
            } else {
                vertices = nil
                indices = nil
                indexCount = 0
            }
            bytes = (vertices?.length ?? 0) + (indices?.length ?? 0)
        }
        deinit { if let tile { mpt_lod2_tile_free(tile) } }
    }

    private let template: String
    private let sourceLayer: String
    private let minzoom: UInt32, maxzoom: UInt32
    private let options: Options
    private let style: OpaquePointer  // MptLod2Style
    private let device: MTLDevice
    private let session: URLSession
    private let lock = NSLock()  // everything below, and the style
    private var arrivals: [Built] = []
    private var tiles: [TileID: Built] = [:]
    private var inFlight = Set<TileID>()
    private var wanted = Set<TileID>()
    private var gpuBytes = 0
    private var frameNo = 0
    private var pipeline: (MTLRenderPipelineState, MTLDepthStencilState)?

    /// Read the TileJSON (`metadata.json` from `mpt tiles`) and build a layer; `done` runs on main.
    public static func load(url: URL, identifier: String = "lod2-\(UUID().uuidString)", paint: [String: Any] = [:], filter: Any? = nil, options: Options = Options(), done: @escaping (Result<MPTLod2Layer, Error>) -> Void) {
        URLSession.shared.dataTask(with: url) { data, _, error in
            let result: Result<MPTLod2Layer, Error> = Result {
                if let error { throw error }
                guard let data, let meta = try JSONSerialization.jsonObject(with: data) as? [String: Any],
                      let tpl = (meta["tiles"] as? [String])?.first else { throw LoadError.invalid("metadata has no tiles") }
                // resolve relative templates against the metadata URL, keeping the braces
                let escaped = tpl.replacingOccurrences(of: "{", with: "%7B").replacingOccurrences(of: "}", with: "%7D")
                let absolute = (URL(string: escaped, relativeTo: url)?.absoluteString ?? tpl).replacingOccurrences(of: "%7B", with: "{").replacingOccurrences(of: "%7D", with: "}")
                let layerName = ((meta["vector_layers"] as? [[String: Any]])?.first?["id"] as? String) ?? "buildings"
                var styleObj: [String: Any] = ["paint": paint]
                if let filter { styleObj["filter"] = filter }
                return try MPTLod2Layer(identifier: identifier, template: absolute, sourceLayer: layerName, minzoom: meta["minzoom"] as? Int ?? 13, maxzoom: meta["maxzoom"] as? Int ?? 16, style: styleObj, options: options)
            }
            DispatchQueue.main.async { done(result) }
        }.resume()
    }

    public init(identifier: String, template: String, sourceLayer: String = "buildings", minzoom: Int = 13, maxzoom: Int = 16, style: [String: Any] = [:], options: Options = Options()) throws {
        let json = try JSONSerialization.data(withJSONObject: style)
        guard let s = json.withUnsafeBytes({ mpt_lod2_style_new($0.bindMemory(to: UInt8.self).baseAddress, $0.count) }) else {
            throw LoadError.invalid(MPTLod2Layer.lastError())
        }
        guard let device = MTLCreateSystemDefaultDevice() else {
            mpt_lod2_style_free(s)
            throw LoadError.invalid("Metal is not available")
        }
        self.style = s
        self.device = device
        self.template = template
        self.sourceLayer = sourceLayer
        self.minzoom = UInt32(max(0, minzoom))
        self.maxzoom = UInt32(max(minzoom, maxzoom))
        self.options = options
        let config = URLSessionConfiguration.default
        config.httpMaximumConnectionsPerHost = options.maxInFlight
        config.requestCachePolicy = .returnCacheDataElseLoad  // tiles are immutable per URL
        session = URLSession(configuration: config)
        super.init(identifier: identifier)
    }

    deinit {
        session.invalidateAndCancel()
        mpt_lod2_style_free(style)
    }

    // MARK: style

    /// A constant (`"#ff0000"`, `0.8`), an expression (`[Any]`) or nil for the default.
    public func setPaintProperty(_ name: String, _ value: Any?) throws {
        let data = try MPTLod2Layer.json(value)
        lock.lock()
        let ok = name.withCString { n in data.withUnsafeBytes { mpt_lod2_style_set_paint(style, n, $0.bindMemory(to: UInt8.self).baseAddress, $0.count) } }
        lock.unlock()
        if !ok { throw LoadError.invalid(MPTLod2Layer.lastError()) }
        setNeedsDisplay()
    }

    /// A filter expression, or nil to show every building.
    public func setFilter(_ filter: [Any]?) throws {
        let data = try MPTLod2Layer.json(filter)
        lock.lock()
        let ok = data.withUnsafeBytes { mpt_lod2_style_set_filter(style, $0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
        lock.unlock()
        if !ok { throw LoadError.invalid(MPTLod2Layer.lastError()) }
        setNeedsDisplay()
    }

    private static func json(_ v: Any?) throws -> Data {
        guard let v else { return Data("null".utf8) }
        return try JSONSerialization.data(withJSONObject: [v]).dropFirst().dropLast()  // fragments: wrap and unwrap
    }

    // MARK: MLNCustomStyleLayer

    public override func willMove(from mapView: MLNMapView) {
        lock.lock()
        tiles.removeAll()
        arrivals.removeAll()
        inFlight.removeAll()
        gpuBytes = 0
        pipeline = nil
        lock.unlock()
    }

    public override func draw(in mapView: MLNMapView, with context: MLNStyleLayerDrawingContext) {
        guard let encoder = renderEncoder else { return }
        var requests: [TileID] = []
        lock.lock()
        if pipeline == nil { pipeline = MPTLod2Layer.makePipeline(device: device, mapView: mapView) }
        guard let (pso, depth) = pipeline else { lock.unlock(); return }
        frameNo += 1

        var view = MptMapView()
        var proj = context.projectionMatrix
        withUnsafeBytes(of: &proj) { src in
            withUnsafeMutableBytes(of: &view.projection) { $0.copyMemory(from: UnsafeRawBufferPointer(rebasing: src.prefix(128))) }
        }
        view.world_size = 512 * exp2(context.zoomLevel)
        view.viewport_height = Double(context.size.height)
        view.fov_y_radians = Double(context.fieldOfView)

        // 1. what the view needs, most urgent first (shared Rust cover)
        var cover = [MptLod2TileId](repeating: MptLod2TileId(), count: 128)
        let n = Int(mpt_lod2_cover(&view, minzoom, maxzoom, &cover, 128))
        let want = cover.prefix(n).map { TileID(z: $0.z, x: $0.x, y: $0.y) }
        wanted = Set(want)

        // 2. arrivals (built off-thread); drop the ones no longer wanted
        for b in arrivals {
            inFlight.remove(b.id)
            guard wanted.contains(b.id) else { continue }
            tiles[b.id] = b
            gpuBytes += b.bytes
        }
        arrivals.removeAll()

        // 3. LRU eviction over the cap (never what is in view)
        let cap = Int(options.memoryMB * 1_048_576)
        if gpuBytes > cap {
            for b in tiles.values.sorted(by: { $0.lastDrawn < $1.lastDrawn }) where gpuBytes > cap && !wanted.contains(b.id) {
                tiles.removeValue(forKey: b.id)
                gpuBytes -= b.bytes
            }
        }

        // 4. requests
        for t in want where inFlight.count < options.maxInFlight && tiles[t] == nil && !inFlight.contains(t) {
            inFlight.insert(t)
            requests.append(t)
        }

        // 5. draw each wanted tile, or its nearest loaded ancestor
        let zoom = context.zoomLevel
        let hs = mpt_lod2_style_height_scale(style, zoom)
        let rev = mpt_lod2_style_revision(style)
        let zdep = mpt_lod2_style_zoom_dependent(style)
        let az = 315.0 * Double.pi / 180, el = 50.0 * Double.pi / 180  // same sun as the web layer
        var drawn = Set<TileID>()
        encoder.pushDebugGroup("LoD2")
        encoder.setRenderPipelineState(pso)
        encoder.setDepthStencilState(depth)
        encoder.setCullMode(.none)  // the y-flipped tile frame reverses winding
        for t in want {
            var hit: Built?
            var z = Int(t.z)
            while z >= 0 && Int(t.z) - z <= 4 {
                let s = UInt32(Int(t.z) - z)
                if let b = tiles[TileID(z: UInt32(z), x: t.x >> s, y: t.y >> s)] { hit = b; break }
                z -= 1
            }
            guard let b = hit, let vb = b.vertices, let ib = b.indices, let tile = b.tile, drawn.insert(b.id).inserted else { continue }
            b.lastDrawn = frameNo
            if b.tableRevision != rev || (zdep && abs(b.tableZoom - zoom) > 0.02) {
                b.table = makeTable(tile, zoom: zoom)
                b.tableRevision = rev
                b.tableZoom = zoom
            }
            guard let table = b.table else { continue }
            var u = Lod2Uniforms()
            let ok = withUnsafeMutableBytes(of: &u.mvp) { mpt_lod2_tile_mvp(&view, b.id.z, b.id.x, b.id.y, hs, $0.bindMemory(to: Float.self).baseAddress) }
            if !ok { continue }
            u.sun = SIMD4(Float(sin(az) * cos(el)), Float(cos(az) * cos(el)), Float(sin(el)), 0)
            encoder.setVertexBytes(&u, length: MemoryLayout<Lod2Uniforms>.stride, index: 0)
            encoder.setFragmentBytes(&u, length: MemoryLayout<Lod2Uniforms>.stride, index: 0)
            encoder.setVertexBuffer(vb, offset: 0, index: 1)
            encoder.setVertexTexture(table, index: 0)
            encoder.drawIndexedPrimitives(type: .triangle, indexCount: b.indexCount, indexType: .uint32, indexBuffer: ib, indexBufferOffset: 0)
        }
        encoder.popDebugGroup()
        lock.unlock()

        for t in requests { fetch(t) }
    }

    // MARK: streaming

    private func fetch(_ t: TileID) {
        let s = template.replacingOccurrences(of: "{z}", with: "\(t.z)").replacingOccurrences(of: "{x}", with: "\(t.x)").replacingOccurrences(of: "{y}", with: "\(t.y)")
        guard let url = URL(string: s) else { return arrive(Built(id: t, tile: nil, device: device)) }
        let layer = sourceLayer
        session.dataTask(with: url) { [weak self] data, response, error in
            guard let self else { return }
            let http = response as? HTTPURLResponse
            let html = http?.value(forHTTPHeaderField: "Content-Type")?.hasPrefix("text/html") == true  // dev-server fallback page
            let ok = error == nil && (http.map { (200..<300).contains($0.statusCode) && $0.statusCode != 204 } ?? true) && !html
            var tile: OpaquePointer?
            if ok, let data {
                tile = data.withUnsafeBytes { b in layer.withCString { mpt_lod2_tile_build(b.bindMemory(to: UInt8.self).baseAddress, b.count, t.z, t.x, t.y, $0) } }
            }
            self.arrive(Built(id: t, tile: tile, device: self.device))  // built and uploaded on this thread
        }.resume()
    }

    private func arrive(_ b: Built) {
        lock.lock()
        arrivals.append(b)
        lock.unlock()
        DispatchQueue.main.async { [weak self] in self?.setNeedsDisplay() }
    }

    /// A fresh texture each time (the GPU may still read the previous one this frame).
    private func makeTable(_ tile: OpaquePointer, zoom: Double) -> MTLTexture? {
        var m = MptLod2Mesh()
        guard mpt_lod2_tile_mesh(tile, &m) else { return nil }
        let w = 256, rows = Int(mpt_lod2_table_rows(m.feature_count, UInt32(w)))
        var bytes = [UInt8](repeating: 0, count: w * rows * 4)
        guard mpt_lod2_style_table(style, tile, zoom, UInt32(w), &bytes, bytes.count) else { return nil }
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm, width: w, height: rows, mipmapped: false)
        d.usage = .shaderRead
        guard let tex = device.makeTexture(descriptor: d) else { return nil }
        tex.replace(region: MTLRegionMake2D(0, 0, w, rows), mipmapLevel: 0, withBytes: bytes, bytesPerRow: w * 4)
        return tex
    }

    private static func makePipeline(device: MTLDevice, mapView: MLNMapView) -> (MTLRenderPipelineState, MTLDepthStencilState)? {
        guard let library = try? device.makeDefaultLibrary(bundle: .module) else { return nil }
        let mtk = mapView.subviews.lazy.compactMap { $0 as? MTKView }.first
        let d = MTLRenderPipelineDescriptor()
        d.vertexFunction = library.makeFunction(name: "lod2_vertex")
        d.fragmentFunction = library.makeFunction(name: "lod2_fragment")
        d.colorAttachments[0].pixelFormat = mtk?.colorPixelFormat ?? .bgra8Unorm
        let depth = mtk?.depthStencilPixelFormat ?? .depth32Float_stencil8
        d.depthAttachmentPixelFormat = depth
        if depth == .depth32Float_stencil8 || depth == .stencil8 { d.stencilAttachmentPixelFormat = depth }
        d.rasterSampleCount = mtk?.sampleCount ?? 1
        let c = d.colorAttachments[0]!
        c.isBlendingEnabled = true  // premultiplied, as the shader outputs
        c.sourceRGBBlendFactor = .one
        c.destinationRGBBlendFactor = .oneMinusSourceAlpha
        c.sourceAlphaBlendFactor = .one
        c.destinationAlphaBlendFactor = .oneMinusSourceAlpha
        let ds = MTLDepthStencilDescriptor()
        ds.depthCompareFunction = .lessEqual
        ds.isDepthWriteEnabled = true
        guard let pso = try? device.makeRenderPipelineState(descriptor: d), let dss = device.makeDepthStencilState(descriptor: ds) else { return nil }
        return (pso, dss)
    }

    private static func lastError() -> String { mpt_last_error().map { String(cString: $0) } ?? "unknown error" }
}

/// Matches `Lod2Uniforms` in Lod2Shaders.metal.
private struct Lod2Uniforms {
    var mvp: (Float, Float, Float, Float, Float, Float, Float, Float, Float, Float, Float, Float, Float, Float, Float, Float) = (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)
    var sun = SIMD4<Float>(0, 0, 1, 0)
}
