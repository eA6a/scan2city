// MPT3D tileset layer for MapLibre Native on Android: the backend-independent part.
//
// The shared Rust core (libmpt.so, rust/crates/mpt-ffi) decides what to draw, load and free and
// builds the model-view-projection in f64. This file keeps the tiles, talks to Kotlin, and hands
// uploads and draws to a Renderer: Vulkan (vk_renderer.cpp, MapLibre's default backend since
// 13.0) or OpenGL ES 3 (gl_renderer.cpp, the android-sdk-opengl artifact).
// Threads: initialize/render/... run on MapLibre's render thread; tile bytes arrive from Kotlin
// on worker threads and are decoded there (mpt_tile_decode is thread-safe), then queued.

#include "layer.hpp"

#include <android/imagedecoder.h>
#include <jni.h>

#include <cmath>
#include <cstring>
#include <mutex>
#include <string>
#include <unordered_map>

namespace mpt {

const float kClassColors[20][3] = {
    {0.6f, 0.6f, 0.6f},  {0.6f, 0.6f, 0.6f},  {0.66f, 0.55f, 0.4f}, {0.55f, 0.75f, 0.4f}, {0.35f, 0.65f, 0.3f},
    {0.2f, 0.5f, 0.2f},  {0.85f, 0.4f, 0.35f}, {0.9f, 0.1f, 0.9f},  {0.6f, 0.6f, 0.6f},  {0.3f, 0.5f, 0.9f},
    {0.55f, 0.5f, 0.45f}, {0.4f, 0.4f, 0.45f}, {0.6f, 0.6f, 0.6f},  {0.9f, 0.8f, 0.3f},  {0.9f, 0.8f, 0.3f},
    {0.7f, 0.7f, 0.75f}, {0.9f, 0.8f, 0.3f},  {0.7f, 0.7f, 0.7f},  {0.9f, 0.1f, 0.9f},  {0.6f, 0.6f, 0.6f},
};

Image decodeImage(const MptTexture& t) {
    Image img;
    img.wrap[0] = t.wrap[0];
    img.wrap[1] = t.wrap[1];
    if (__builtin_available(android 30, *)) {
        AImageDecoder* dec = nullptr;
        if (AImageDecoder_createFromBuffer(t.data, t.len, &dec) != ANDROID_IMAGE_DECODER_SUCCESS) return img;
        AImageDecoder_setAndroidBitmapFormat(dec, ANDROID_BITMAP_FORMAT_RGBA_8888);
        AImageDecoder_setUnpremultipliedRequired(dec, true);
        const AImageDecoderHeaderInfo* info = AImageDecoder_getHeaderInfo(dec);
        int w = AImageDecoderHeaderInfo_getWidth(info), h = AImageDecoderHeaderInfo_getHeight(info);
        size_t stride = AImageDecoder_getMinimumStride(dec);
        std::vector<uint8_t> buf(stride * size_t(h));
        if (AImageDecoder_decodeImage(dec, buf.data(), stride, buf.size()) == ANDROID_IMAGE_DECODER_SUCCESS) {
            img.width = w;
            img.height = h;
            img.rgba.resize(size_t(w) * size_t(h) * 4);
            for (int y = 0; y < h; y++) std::memcpy(&img.rgba[size_t(y) * size_t(w) * 4], &buf[size_t(y) * stride], size_t(w) * 4);
        }
        AImageDecoder_delete(dec);
    }
    return img;
}

namespace {

struct Tile {
    MptTile* tile = nullptr;  // decoded tile, kept for picking
    std::unique_ptr<GpuTile> gpu;
};

/// Everything shared by MapLibre's host object and the Kotlin handle. Either side may go first.
class State {
public:
    State(JavaVM* vm, jobject listener, MptRuntime* rt, Options o) : vm_(vm), listener_(listener), rt_(rt), opt_(o), renderer_(makeRenderer(o)) {}

    ~State() {
        for (Arrival& a : arrivals_) mpt_tile_free(a.tile);
        for (auto& [id, t] : tiles_) mpt_tile_free(t.tile);  // GPU objects die with the context
        mpt_runtime_free(rt_);
        JNIEnv* env = env_();
        if (env && listener_) env->DeleteGlobalRef(listener_);
    }

    void detachListener() {
        std::lock_guard<std::mutex> lock(listenerMutex_);
        JNIEnv* env = env_();
        if (env && listener_) env->DeleteGlobalRef(listener_);
        listener_ = nullptr;
    }

    void arrive(Arrival a) {
        std::lock_guard<std::mutex> lock(mutex_);
        arrivals_.push_back(std::move(a));
    }

    void initialize(const mln::style::CustomLayerInitParameters& p) {
        std::lock_guard<std::mutex> lock(mutex_);
        renderer_->initialize(p);
        ready_ = true;
    }

    void render(const mln::style::CustomLayerRenderParameters& p) {
        std::vector<std::pair<uint32_t, std::string>> requests;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            renderLocked(p, requests);
        }
        // call into Kotlin without holding the state lock (it may report back synchronously)
        if (!requests.empty()) requestTiles(requests);
    }

    void contextLost() {
        std::lock_guard<std::mutex> lock(mutex_);
        renderer_->contextLost();
        for (auto& [id, t] : tiles_) {
            t.gpu.reset();
            mpt_tile_free(t.tile);
        }
        tiles_.clear();
        mpt_runtime_reset(rt_);
        ready_ = false;
    }

    void deinitialize() {
        std::lock_guard<std::mutex> lock(mutex_);
        for (auto& [id, t] : tiles_) {
            renderer_->destroy(std::move(t.gpu));
            mpt_tile_free(t.tile);
        }
        tiles_.clear();
        renderer_->deinitialize();
        mpt_runtime_reset(rt_);
        ready_ = false;
    }

    /// Feature under a screen point (normalised device coordinates) as JSON, or empty.
    std::string pick(double ndcX, double ndcY) {
        std::lock_guard<std::mutex> lock(mutex_);
        double o[3], d[3];
        if (!mpt_runtime_pick_ray(rt_, ndcX, ndcY, o, d)) return {};
        MptHit best{};
        const MptTile* bestTile = nullptr;
        for (uint32_t id : visible_) {
            auto it = tiles_.find(id);
            MptHit h{};
            if (it != tiles_.end() && mpt_tile_pick(it->second.tile, o, d, &h) && (!bestTile || h.distance < best.distance)) {
                best = h;
                bestTile = it->second.tile;
            }
        }
        if (!bestTile || best.feature == 0xFFFFFFFFu) return {};
        char* json = mpt_tile_feature_json(bestTile, best.layer, best.feature);
        std::string s = json ? json : "";
        mpt_string_free(json);
        return s;
    }

private:
    void renderLocked(const mln::style::CustomLayerRenderParameters& p, std::vector<std::pair<uint32_t, std::string>>& requests) {
        if (!ready_) return;

        // 1. upload what arrived; the runtime may no longer want it
        for (Arrival& a : arrivals_) {
            if (!a.tile) {
                mpt_runtime_tile_failed(rt_, a.id);
                continue;
            }
            std::unique_ptr<GpuTile> g = renderer_->upload(a);
            if (g && mpt_runtime_tile_loaded(rt_, a.id, mpt_tile_gpu_bytes(a.tile))) {
                tiles_[a.id] = Tile{a.tile, std::move(g)};
            } else {
                if (g) renderer_->destroy(std::move(g));
                else mpt_runtime_tile_failed(rt_, a.id);
                mpt_tile_free(a.tile);
            }
        }
        arrivals_.clear();

        // 2. the shared runtime picks tiles and builds the MVP (f64, relative to the tileset)
        MptMapView view{};
        std::memcpy(view.projection, p.projectionMatrix.data(), sizeof view.projection);
        view.world_size = 512.0 * std::exp2(p.zoom);
        view.viewport_height = p.height;
        view.fov_y_radians = p.fieldOfView;
        MptFrame frame{};
        if (!mpt_runtime_update_map(rt_, &view, opt_.heightMetres, &frame)) return;
        for (size_t i = 0; i < frame.evict_len; i++) {
            auto it = tiles_.find(frame.evict[i]);
            if (it == tiles_.end()) continue;
            renderer_->destroy(std::move(it->second.gpu));
            mpt_tile_free(it->second.tile);
            tiles_.erase(it);
        }
        for (size_t i = 0; i < frame.load_len; i++) {
            const char* path = mpt_runtime_content(rt_, frame.load[i]);
            requests.emplace_back(frame.load[i], path ? path : "");
        }
        visible_.assign(frame.visible, frame.visible + frame.visible_len);

        // 3. draw
        std::vector<const GpuTile*> draw;
        draw.reserve(visible_.size());
        for (uint32_t id : visible_) {
            auto it = tiles_.find(id);
            if (it != tiles_.end()) draw.push_back(it->second.gpu.get());
        }
        renderer_->draw(p, frame.mvp, draw);
    }

    JNIEnv* env_() {
        JNIEnv* env = nullptr;
        if (vm_->GetEnv(reinterpret_cast<void**>(&env), JNI_VERSION_1_6) == JNI_EDETACHED) vm_->AttachCurrentThread(&env, nullptr);
        return env;
    }

    void requestTiles(const std::vector<std::pair<uint32_t, std::string>>& requests) {
        std::lock_guard<std::mutex> lock(listenerMutex_);
        JNIEnv* env = env_();
        if (!env || !listener_) {
            for (const auto& r : requests) arrive(Arrival{r.first, nullptr, {}});  // nobody to fetch: fail them
            return;
        }
        jclass cls = env->GetObjectClass(listener_);
        jmethodID m = env->GetMethodID(cls, "requestTile", "(ILjava/lang/String;)V");
        for (const auto& [id, path] : requests) {
            jstring s = env->NewStringUTF(path.c_str());
            env->CallVoidMethod(listener_, m, jint(id), s);
            env->DeleteLocalRef(s);
        }
        env->DeleteLocalRef(cls);
    }

    JavaVM* vm_;
    jobject listener_;
    MptRuntime* rt_;
    Options opt_;
    std::unique_ptr<Renderer> renderer_;
    bool ready_ = false;
    std::mutex mutex_;          // tiles, arrivals, runtime, renderer
    std::mutex listenerMutex_;  // the Kotlin listener reference
    std::vector<Arrival> arrivals_;
    std::unordered_map<uint32_t, Tile> tiles_;
    std::vector<uint32_t> visible_;
};

/// What MapLibre owns (and deletes after deinitialize): a thin forwarder to the shared state.
class Host final : public mln::style::CustomLayerHost {
public:
    explicit Host(std::shared_ptr<State> s) : state_(std::move(s)) {}
    void initialize(const mln::style::CustomLayerInitParameters& p) override { state_->initialize(p); }
    void render(const mln::style::CustomLayerRenderParameters& p) override { state_->render(p); }
    void contextLost() override { state_->contextLost(); }
    void deinitialize() override { state_->deinitialize(); }

private:
    std::shared_ptr<State> state_;
};

/// What Kotlin holds: freed by nativeRelease.
struct Handle {
    std::shared_ptr<State> state;
    Host* host;  // owned by MapLibre once the layer is added
};

Handle* handle(jlong h) { return reinterpret_cast<Handle*>(h); }

void throwJava(JNIEnv* env, const char* msg) {
    jclass ex = env->FindClass("java/lang/IllegalArgumentException");
    env->ThrowNew(ex, msg);
}

} // namespace
} // namespace mpt

using namespace mpt;

extern "C" {

JNIEXPORT jlong JNICALL Java_mpt_maplibre_MptLayer_nativeCreate(JNIEnv* env, jobject thiz, jbyteArray tilesetJson, jdouble maxScreenError, jdouble budgetMB, jdouble heightMetres, jdouble pointSize, jboolean classColors) {
    jsize len = env->GetArrayLength(tilesetJson);
    std::vector<uint8_t> json(static_cast<size_t>(len));
    env->GetByteArrayRegion(tilesetJson, 0, len, reinterpret_cast<jbyte*>(json.data()));
    MptOptions o = mpt_default_options();
    o.max_screen_error = maxScreenError;
    o.budget_bytes = uint64_t(budgetMB * 1e6);
    MptRuntime* rt = mpt_runtime_new(json.data(), json.size(), o);
    if (!rt) {
        throwJava(env, mpt_last_error());
        return 0;
    }
    double origin[4];
    if (!mpt_runtime_origin(rt, origin)) {
        mpt_runtime_free(rt);
        throwJava(env, "tileset has no georeference (crs.origin): it cannot be placed on a map");
        return 0;
    }
    JavaVM* vm = nullptr;
    env->GetJavaVM(&vm);
    Options opt{maxScreenError, budgetMB, heightMetres, pointSize, classColors == JNI_TRUE};
    auto state = std::make_shared<State>(vm, env->NewGlobalRef(thiz), rt, opt);
    return reinterpret_cast<jlong>(new Handle{state, new Host(state)});
}

/// The CustomLayerHost* for org.maplibre.android.style.layers.CustomLayer(id, host).
/// MapLibre takes ownership: call once.
JNIEXPORT jlong JNICALL Java_mpt_maplibre_MptLayer_nativeHost(JNIEnv*, jobject, jlong h) {
    Host* host = handle(h)->host;
    handle(h)->host = nullptr;
    return reinterpret_cast<jlong>(static_cast<mln::style::CustomLayerHost*>(host));
}

/// Tile bytes arrived (any thread): decode here, upload on the next frame.
JNIEXPORT void JNICALL Java_mpt_maplibre_MptLayer_nativeTileData(JNIEnv* env, jobject, jlong h, jint id, jbyteArray data) {
    jsize len = env->GetArrayLength(data);
    jbyte* bytes = env->GetByteArrayElements(data, nullptr);
    Arrival a;
    a.id = uint32_t(id);
    a.tile = mpt_tile_decode(reinterpret_cast<const uint8_t*>(bytes), size_t(len));
    env->ReleaseByteArrayElements(data, bytes, JNI_ABORT);
    if (!a.tile) LOGW("tile %d: %s", id, mpt_last_error());
    else {
        for (uint32_t li = 0, n = mpt_tile_layer_count(a.tile); li < n; li++) {
            MptLayerInfo info{};
            std::vector<Image> imgs;
            if (mpt_tile_layer(a.tile, li, &info))
                for (uint32_t t = 0; t < info.texture_count; t++) {
                    MptTexture tex{};
                    imgs.push_back(mpt_tile_texture(a.tile, li, t, &tex) ? decodeImage(tex) : Image{});
                }
            a.images.push_back(std::move(imgs));
        }
    }
    handle(h)->state->arrive(std::move(a));
}

JNIEXPORT void JNICALL Java_mpt_maplibre_MptLayer_nativeTileFailed(JNIEnv*, jobject, jlong h, jint id) {
    Arrival a;
    a.id = uint32_t(id);
    handle(h)->state->arrive(std::move(a));
}

JNIEXPORT jstring JNICALL Java_mpt_maplibre_MptLayer_nativePick(JNIEnv* env, jobject, jlong h, jdouble ndcX, jdouble ndcY) {
    std::string s = handle(h)->state->pick(ndcX, ndcY);
    return s.empty() ? nullptr : env->NewStringUTF(s.c_str());
}

JNIEXPORT void JNICALL Java_mpt_maplibre_MptLayer_nativeRelease(JNIEnv*, jobject, jlong h) {
    Handle* hd = handle(h);
    hd->state->detachListener();
    delete hd->host;  // only if it was never handed to MapLibre
    delete hd;
}

} // extern "C"
