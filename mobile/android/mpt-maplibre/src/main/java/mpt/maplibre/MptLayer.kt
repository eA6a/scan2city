package mpt.maplibre

import android.os.Handler
import android.os.Looper
import org.maplibre.android.maps.Style
import org.maplibre.android.style.layers.CustomLayer
import java.io.File
import java.net.HttpURLConnection
import java.net.URI
import java.net.URL
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * An MPT3D tileset (LiDAR, city context, 3D models) drawn inside a MapLibre Native map.
 *
 * LOD selection, frustum culling, load priority and the memory budget run in the shared Rust
 * core (rust/crates/mpt-runtime via libmpt.so), the same code the web platform runs as WASM.
 * Rendering is a MapLibre custom layer (OpenGL ES 3, src/main/cpp/mpt_layer.cpp).
 *
 * ```kotlin
 * MptLayer.load("https://example.com/tiles/site/tileset.json") { layer ->
 *     layer.addTo(style, below = "building-labels")
 * }
 * ```
 */
class MptLayer private constructor(
    val id: String,
    private val baseUrl: String,
    tilesetJson: ByteArray,
    options: Options,
) {
    data class Options(
        /** Pixels of geometric error allowed on screen before refining (lower = sharper, heavier). */
        val maxScreenError: Double = 16.0,
        /** Decoded tile budget in MB. */
        val budgetMB: Double = 300.0,
        /** Extra height of the tileset origin above the map surface, in metres. */
        val heightMetres: Double = 0.0,
        /** Point size for LiDAR, in pixels. */
        val pointSize: Double = 2.0,
        /** Colour LiDAR by ASPRS classification instead of RGB. */
        val classColors: Boolean = false,
        /** Parallel tile downloads. */
        val fetchThreads: Int = 4,
    )

    private val fetcher: ExecutorService = Executors.newFixedThreadPool(options.fetchThreads)
    private var handle: Long = nativeCreate(tilesetJson, options.maxScreenError, options.budgetMB, options.heightMetres, options.pointSize, options.classColors)
    private var layer: CustomLayer? = null

    /** Add the layer to a loaded style (optionally below another layer id). Call once. */
    fun addTo(style: Style, below: String? = null): CustomLayer {
        check(layer == null) { "MptLayer $id is already on a style" }
        check(handle != 0L) { "MptLayer $id was released" }
        val l = CustomLayer(id, nativeHost(handle))
        if (below != null) style.addLayerBelow(l, below) else style.addLayer(l)
        layer = l
        return l
    }

    /**
     * Feature under a screen point (pixels, as MapLibre gives them in onMapClick), or null.
     * Returns the feature's properties as JSON (mpt_tile_feature_json).
     * Uses the camera of the last drawn frame.
     */
    fun pick(x: Float, y: Float, viewWidth: Int, viewHeight: Int): String? {
        if (handle == 0L || viewWidth <= 0 || viewHeight <= 0) return null
        val ndcX = x / viewWidth * 2.0 - 1.0
        val ndcY = 1.0 - y / viewHeight * 2.0
        return nativePick(handle, ndcX, ndcY)
    }

    /** Remove from the style (if added) and free native memory. */
    fun release(style: Style? = null) {
        layer?.let { style?.removeLayer(it) }
        layer = null
        fetcher.shutdownNow()
        if (handle != 0L) nativeRelease(handle)
        handle = 0
    }

    // Called by the native layer on the render thread: fetch off-thread, report back.
    @Suppress("unused")
    private fun requestTile(tileId: Int, path: String) {
        val h = handle
        if (h == 0L) return
        try {
            fetcher.execute {
                try {
                    val bytes = fetch(resolve(baseUrl, path))
                    if (handle != 0L) nativeTileData(h, tileId, bytes)
                } catch (e: Exception) {
                    if (handle != 0L) nativeTileFailed(h, tileId)
                }
            }
        } catch (e: java.util.concurrent.RejectedExecutionException) {
            // released
        }
    }

    private external fun nativeCreate(tilesetJson: ByteArray, maxScreenError: Double, budgetMB: Double, heightMetres: Double, pointSize: Double, classColors: Boolean): Long
    private external fun nativeHost(handle: Long): Long
    private external fun nativeTileData(handle: Long, tileId: Int, bytes: ByteArray)
    private external fun nativeTileFailed(handle: Long, tileId: Int)
    private external fun nativePick(handle: Long, ndcX: Double, ndcY: Double): String?
    private external fun nativeRelease(handle: Long)

    companion object {
        init {
            System.loadLibrary("mpt") // Rust core (cargo-ndk)
            System.loadLibrary("mpt_maplibre") // this layer (CMake)
        }

        private val main = Handler(Looper.getMainLooper())
        private val loader: ExecutorService = Executors.newSingleThreadExecutor()
        private var counter = 0

        /** Fetch tileset.json and build a layer; [done] runs on the main thread. */
        fun load(
            tilesetUrl: String,
            options: Options = Options(),
            id: String = "mpt3d-${counter++}",
            onError: (Exception) -> Unit = {},
            done: (MptLayer) -> Unit,
        ) {
            loader.execute {
                try {
                    val json = fetch(tilesetUrl)
                    val layer = MptLayer(id, tilesetUrl, json, options)
                    main.post { done(layer) }
                } catch (e: Exception) {
                    main.post { onError(e) }
                }
            }
        }

        internal fun resolve(base: String, path: String): String = URI(base).resolve(path).toString()

        /** http(s) and file:// URLs. Tiles are immutable per URL, so HTTP caching applies. */
        internal fun fetch(url: String): ByteArray {
            if (url.startsWith("file:")) return File(URI(url)).readBytes()
            val c = URL(url).openConnection() as HttpURLConnection
            c.connectTimeout = 15_000
            c.readTimeout = 30_000
            c.useCaches = true
            try {
                if (c.responseCode !in 200..299) throw java.io.IOException("HTTP ${c.responseCode} for $url")
                return c.inputStream.use { it.readBytes() }
            } finally {
                c.disconnect()
            }
        }
    }
}
