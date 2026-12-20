package mpt.maplibre

import android.os.Handler
import android.os.Looper
import org.json.JSONArray
import org.json.JSONObject
import org.maplibre.android.maps.Style
import org.maplibre.android.style.layers.CustomLayer
import java.io.File
import java.net.HttpURLConnection
import java.net.URI
import java.net.URL
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * LoD2 buildings in a MapLibre Native map: roofs and walls built at runtime from the footprints
 * and roof attributes (`height`, `roof:shape`, `roof:height`, `roof:direction`, ...) of an MLT
 * tileset made by `mpt tiles`, and styled with ordinary MapLibre expressions.
 *
 * Paint properties: `roof-color`, `roof-opacity`, `wall-color`, `wall-opacity`, `height-scale`.
 * Expressions are evaluated by the shared Rust core (checked against MapLibre's own engine), so a
 * style behaves the same here, on iOS and on the web layer.
 *
 * ```kotlin
 * Lod2Layer.load("https://example.com/gis/site/mlt/metadata.json",
 *     paint = mapOf("roof-color" to JSONArray("""["match",["get","roof:shape"],"gabled","#b5553c","#8a8a8a"]"""))) { layer ->
 *     layer.addTo(style)
 *     layer.setPaintProperty("wall-color", "#e8e4dc")
 * }
 * ```
 * Needs the `opengl` flavor (MapLibre's android-sdk-opengl); the Vulkan renderer is not written yet.
 */
class Lod2Layer private constructor(
    val id: String,
    private val tileTemplate: String,
    style: JSONObject,
    sourceLayer: String,
    minzoom: Int,
    maxzoom: Int,
    options: Options,
) {
    data class Options(
        /** GPU memory cap for built tiles, in MB (least recently drawn tiles go first). */
        val memoryMB: Double = 192.0,
        /** Parallel tile downloads + builds. */
        val workerThreads: Int = 3,
    )

    private val workers: ExecutorService = Executors.newFixedThreadPool(options.workerThreads)
    private var handle: Long = nativeCreate(style.toString(), sourceLayer, minzoom, maxzoom, options.memoryMB)
    private var layer: CustomLayer? = null

    /** Add the layer to a loaded style (optionally below another layer id). Call once. */
    fun addTo(style: Style, below: String? = null): CustomLayer {
        check(layer == null) { "Lod2Layer $id is already on a style" }
        check(handle != 0L) { "Lod2Layer $id was released" }
        val l = CustomLayer(id, nativeHost(handle))
        if (below != null) style.addLayerBelow(l, below) else style.addLayer(l)
        layer = l
        return l
    }

    /**
     * Set a paint property: a constant (`"#ff0000"`, `0.8`), an expression ([JSONArray]) or null
     * for the default. Throws IllegalArgumentException for an unknown property or a bad expression.
     */
    fun setPaintProperty(name: String, value: Any?) {
        check(handle != 0L) { "Lod2Layer $id was released" }
        nativeSetPaint(handle, name, json(value))
        layer?.update()
    }

    /** Filter expression ([JSONArray]), or null to show every building. */
    fun setFilter(filter: JSONArray?) {
        check(handle != 0L) { "Lod2Layer $id was released" }
        nativeSetFilter(handle, filter?.toString())
        layer?.update()
    }

    /** `{"tiles", "gpuBytes", "inFlight", "built"}` */
    fun stats(): JSONObject = JSONObject(if (handle != 0L) nativeStats(handle) else "{}")

    /** Remove from the style (if added) and free native memory. */
    fun release(style: Style? = null) {
        layer?.let { style?.removeLayer(it) }
        layer = null
        workers.shutdownNow()
        if (handle != 0L) nativeRelease(handle)
        handle = 0
    }

    // Called by the native layer on the render thread: fetch + build off-thread, report back.
    @Suppress("unused")
    private fun requestTile(z: Int, x: Int, y: Int) {
        val h = handle
        if (h == 0L) return
        val url = tileTemplate.replace("{z}", z.toString()).replace("{x}", x.toString()).replace("{y}", y.toString())
        try {
            workers.execute {
                val bytes = try {
                    fetchTile(url)
                } catch (e: Exception) {
                    null
                }
                if (handle != 0L) nativeTileData(h, z, x, y, bytes)
            }
        } catch (e: java.util.concurrent.RejectedExecutionException) {
            // released
        }
    }

    private external fun nativeCreate(styleJson: String, sourceLayer: String, minzoom: Int, maxzoom: Int, memoryMB: Double): Long
    private external fun nativeHost(handle: Long): Long
    private external fun nativeTileData(handle: Long, z: Int, x: Int, y: Int, bytes: ByteArray?)
    private external fun nativeSetPaint(handle: Long, name: String, json: String): Boolean
    private external fun nativeSetFilter(handle: Long, json: String?): Boolean
    private external fun nativeStats(handle: Long): String
    private external fun nativeRelease(handle: Long)

    companion object {
        init {
            System.loadLibrary("mpt")
            System.loadLibrary("mpt_maplibre")
        }

        private val main = Handler(Looper.getMainLooper())
        private val loader: ExecutorService = Executors.newSingleThreadExecutor()
        private var counter = 0

        internal fun json(v: Any?): String = when (v) {
            null -> "null"
            is JSONArray, is JSONObject -> v.toString()
            is String -> JSONObject.quote(v)
            is Number, is Boolean -> v.toString()
            else -> throw IllegalArgumentException("unsupported paint value ${v::class}")
        }

        /** Empty (null) for a missing tile: 204/404, or an HTML fallback page from a dev server. */
        internal fun fetchTile(url: String): ByteArray? {
            if (url.startsWith("file:")) return File(URI(url)).takeIf { it.exists() }?.readBytes()
            val c = URL(url).openConnection() as HttpURLConnection
            c.connectTimeout = 15_000
            c.readTimeout = 30_000
            c.useCaches = true
            try {
                val code = c.responseCode
                if (code == 204 || code == 404) return null
                if (code !in 200..299) throw java.io.IOException("HTTP $code for $url")
                if (c.contentType?.startsWith("text/html") == true) return null
                return c.inputStream.use { it.readBytes() }
            } finally {
                c.disconnect()
            }
        }

        /**
         * Read the tileset's TileJSON (`metadata.json` from `mpt tiles`) and build a layer;
         * [done] runs on the main thread.
         */
        fun load(
            metadataUrl: String,
            paint: Map<String, Any?> = emptyMap(),
            filter: JSONArray? = null,
            options: Options = Options(),
            id: String = "lod2-${counter++}",
            onError: (Exception) -> Unit = {},
            done: (Lod2Layer) -> Unit,
        ) {
            loader.execute {
                try {
                    val meta = JSONObject(String(MptLayer.fetch(metadataUrl)))
                    val tpl = meta.optJSONArray("tiles")?.optString(0) ?: throw IllegalArgumentException("metadata has no tiles")
                    // relative templates resolve against the metadata URL; keep the {z}/{x}/{y} braces
                    val template = MptLayer.resolve(metadataUrl, tpl.replace("{", "%7B").replace("}", "%7D")).replace("%7B", "{").replace("%7D", "}")
                    val layerName = meta.optJSONArray("vector_layers")?.optJSONObject(0)?.optString("id") ?: "buildings"
                    val style = JSONObject().put("paint", JSONObject().apply { paint.forEach { (k, v) -> put(k, v ?: JSONObject.NULL) } })
                    if (filter != null) style.put("filter", filter)
                    val layer = Lod2Layer(id, template, style, layerName, meta.optInt("minzoom", 13), meta.optInt("maxzoom", 16), options)
                    main.post { done(layer) }
                } catch (e: Exception) {
                    main.post { onError(e) }
                }
            }
        }
    }
}
