// LoD2 buildings layer for MapLibre Native on Android: roofs and walls built at runtime from the
// footprints and roof attributes in MLT tiles, styled with MapLibre expressions.
//
// Everything that must behave the same on web, Android and iOS lives in the Rust core (libmpt.so):
// tile cover and priority (mpt_lod2_cover), MLT decode + LoD2 build (mpt_lod2_tile_build, run on
// Kotlin's worker threads), the expression evaluator and colour table (mpt_lod2_style_table, the
// same bytes as the web layer) and the f64 tile matrix (mpt_lod2_tile_mvp). This file streams,
// caches and draws:
// - at most `maxInFlight` tile requests; tiles that left the view are dropped on arrival;
// - LRU eviction under a GPU memory cap;
// - a missing tile is covered by its nearest loaded ancestor, so panning never shows holes;
// - colour tables are re-evaluated only when the style changes, or on zoom change when it is
//   zoom-dependent; geometry is never rebuilt for a restyle.
//
// Backend: OpenGL ES 3 (MapLibre's android-sdk-opengl artifact). With the Vulkan artifact the
// layer is refused at creation (see makeLod2Renderer).

#include "lod2_layer.hpp"

#include <jni.h>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <list>
#include <mutex>
#include <string>
#include <unordered_map>
#include <unordered_set>

namespace mpt {

#ifndef MPT_LOD2_GL
std::unique_ptr<Lod2Renderer> makeLod2Renderer() { return nullptr; }
#endif

namespace {

uint64_t key(uint32_t z, uint32_t x, uint32_t y) { return (uint64_t(z) << 58) | (uint64_t(x) << 29) | uint64_t(y); }

struct Lod2Arrival {
    uint64_t key = 0;
    MptLod2TileId id{};
    MptLod2Tile* tile = nullptr;  // null: empty or failed
};

struct Lod2Tile {
    MptLod2TileId id{};
    MptLod2Tile* tile = nullptr;  // kept for colour tables and feature lookups
    std::unique_ptr<Lod2GpuTile> gpu;
    uint64_t bytes = 0;
    uint64_t tableRevision = ~0ull;
    double tableZoom = -1;
    std::list<uint64_t>::iterator lru;
};

class Lod2State {
public:
    Lod2State(JavaVM* vm, jobject listener, MptLod2Style* style, Lod2Options o, std::unique_ptr<Lod2Renderer> r)
        : vm_(vm), listener_(listener), style_(style), opt_(o), renderer_(std::move(r)) {}

    ~Lod2State() {
        for (auto& a : arrivals_) mpt_lod2_tile_free(a.tile);
        for (auto& [k, t] : tiles_) mpt_lod2_tile_free(t.tile);
        mpt_lod2_style_free(style_);
        JNIEnv* env = env_();
        if (env && listener_) env->DeleteGlobalRef(listener_);
    }

    void detachListener() {
        std::lock_guard<std::mutex> lock(listenerMutex_);
        JNIEnv* env = env_();
        if (env && listener_) env->DeleteGlobalRef(listener_);
        listener_ = nullptr;
    }

    void arrive(Lod2Arrival a) {
        std::lock_guard<std::mutex> lock(mutex_);
        arrivals_.push_back(a);
    }

    /// Style changes come from the UI thread; the render thread reads the style under the lock.
    bool setPaint(const char* name, const std::string& json) {
        std::lock_guard<std::mutex> lock(mutex_);
        return mpt_lod2_style_set_paint(style_, name, reinterpret_cast<const uint8_t*>(json.data()), json.size());
    }
    bool setFilter(const std::string& json) {
        std::lock_guard<std::mutex> lock(mutex_);
        return mpt_lod2_style_set_filter(style_, reinterpret_cast<const uint8_t*>(json.data()), json.size());
    }

    void initialize() {
        std::lock_guard<std::mutex> lock(mutex_);
        ready_ = renderer_->initialize();
    }

    void render(const mln::style::CustomLayerRenderParameters& p) {
        std::vector<MptLod2TileId> requests;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            renderLocked(p, requests);
        }
        if (!requests.empty()) requestTiles(requests);
    }

    void contextLost() {
        std::lock_guard<std::mutex> lock(mutex_);
        renderer_->contextLost();
        dropAll(false);
        ready_ = false;
    }

    void deinitialize() {
        std::lock_guard<std::mutex> lock(mutex_);
        dropAll(true);
        renderer_->deinitialize();
        ready_ = false;
    }

    std::string stats() {
        std::lock_guard<std::mutex> lock(mutex_);
        char b[160];
        std::snprintf(b, sizeof b, "{\"tiles\":%zu,\"gpuBytes\":%llu,\"inFlight\":%zu,\"built\":%llu}", tiles_.size(), (unsigned long long)gpuBytes_, inFlight_.size(), (unsigned long long)built_);
        return b;
    }

private:
    void dropAll(bool destroyGpu) {
        for (auto& [k, t] : tiles_) {
            if (destroyGpu) renderer_->destroy(std::move(t.gpu));
            else t.gpu.reset();
            mpt_lod2_tile_free(t.tile);
        }
        tiles_.clear();
        lru_.clear();
        inFlight_.clear();
        gpuBytes_ = 0;
    }

    void evict(uint64_t k) {
        auto it = tiles_.find(k);
        if (it == tiles_.end()) return;
        gpuBytes_ -= it->second.bytes;
        renderer_->destroy(std::move(it->second.gpu));
        mpt_lod2_tile_free(it->second.tile);
        lru_.erase(it->second.lru);
        tiles_.erase(it);
    }

    void touch(Lod2Tile& t) { lru_.splice(lru_.begin(), lru_, t.lru); }

    void renderLocked(const mln::style::CustomLayerRenderParameters& p, std::vector<MptLod2TileId>& requests) {
        if (!ready_) return;
        MptMapView view{};
        std::memcpy(view.projection, p.projectionMatrix.data(), sizeof view.projection);
        view.world_size = 512.0 * std::exp2(p.zoom);
        view.viewport_height = p.height;
        view.fov_y_radians = p.fieldOfView;

        // 1. what the view needs, most urgent first
        MptLod2TileId want[128];
        uint32_t n = mpt_lod2_cover(&view, opt_.minzoom, opt_.maxzoom, want, 128);
        wanted_.clear();
        for (uint32_t i = 0; i < n; i++) wanted_.insert(key(want[i].z, want[i].x, want[i].y));

        // 2. upload arrivals (within a per-frame budget); drop the ones the view no longer wants
        size_t uploaded = 0;
        std::vector<Lod2Arrival> later;
        for (Lod2Arrival& a : arrivals_) {
            inFlight_.erase(a.key);
            bool keep = wanted_.count(a.key) != 0;
            if (!keep || uploaded >= opt_.uploadsPerFrame) {
                if (keep) {
                    later.push_back(a);
                    inFlight_.insert(a.key);
                } else {
                    mpt_lod2_tile_free(a.tile);
                }
                continue;
            }
            Lod2Tile t;
            t.id = a.id;
            t.tile = a.tile;
            if (a.tile) {
                MptLod2Mesh m{};
                mpt_lod2_tile_mesh(a.tile, &m);
                t.gpu = renderer_->upload(m);
                t.bytes = uint64_t(m.vertex_count) * MPT_LOD2_VERTEX_STRIDE + uint64_t(m.index_count) * 4;
                built_ += m.feature_count;
            }
            lru_.push_front(a.key);
            t.lru = lru_.begin();
            gpuBytes_ += t.bytes;
            tiles_[a.key] = std::move(t);  // an empty tile is remembered too: no refetch
            uploaded++;
        }
        arrivals_.swap(later);

        // 3. evict least recently used tiles over the memory cap (never the ones in view)
        if (gpuBytes_ > opt_.memoryBytes) {
            std::vector<uint64_t> victims;
            uint64_t freed = 0;
            for (auto it = lru_.rbegin(); it != lru_.rend() && gpuBytes_ - freed > opt_.memoryBytes; ++it)
                if (!wanted_.count(*it)) {
                    victims.push_back(*it);
                    freed += tiles_[*it].bytes;
                }
            for (uint64_t k : victims) evict(k);
        }

        // 4. request what is missing
        for (uint32_t i = 0; i < n && inFlight_.size() < opt_.maxInFlight; i++) {
            uint64_t k = key(want[i].z, want[i].x, want[i].y);
            if (tiles_.count(k) || inFlight_.count(k)) continue;
            inFlight_.insert(k);
            requests.push_back(want[i]);
        }

        // 5. draw: each wanted tile, or its nearest loaded ancestor
        double zoom = p.zoom;
        double hs = mpt_lod2_style_height_scale(style_, zoom);
        uint64_t rev = mpt_lod2_style_revision(style_);
        bool zdep = mpt_lod2_style_zoom_dependent(style_);
        std::vector<Lod2Draw> draws;
        std::unordered_set<uint64_t> drawn;
        for (uint32_t i = 0; i < n; i++) {
            MptLod2TileId t = want[i];
            Lod2Tile* hit = nullptr;
            for (uint32_t z = t.z + 1; z-- > 0 && t.z - z <= 4;) {
                uint32_t s = t.z - z;
                auto it = tiles_.find(key(z, t.x >> s, t.y >> s));
                if (it != tiles_.end()) {
                    hit = &it->second;
                    break;
                }
            }
            if (!hit || !hit->gpu) continue;
            uint64_t k = key(hit->id.z, hit->id.x, hit->id.y);
            if (!drawn.insert(k).second) continue;
            touch(*hit);
            if (hit->tableRevision != rev || (zdep && std::fabs(hit->tableZoom - zoom) > 0.02)) {
                MptLod2Mesh m{};
                mpt_lod2_tile_mesh(hit->tile, &m);
                uint32_t rows = mpt_lod2_table_rows(m.feature_count, kTableWidth);
                std::vector<uint8_t> table(size_t(kTableWidth) * rows * 4);
                if (mpt_lod2_style_table(style_, hit->tile, zoom, kTableWidth, table.data(), table.size()))
                    renderer_->setTable(*hit->gpu, table.data(), kTableWidth, rows);
                hit->tableRevision = rev;
                hit->tableZoom = zoom;
            }
            Lod2Draw d;
            d.tile = hit->gpu.get();
            if (!mpt_lod2_tile_mvp(&view, hit->id.z, hit->id.x, hit->id.y, hs, d.mvp)) continue;
            draws.push_back(d);
        }
        renderer_->draw(p, draws);
    }

    JNIEnv* env_() {
        JNIEnv* env = nullptr;
        if (vm_->GetEnv(reinterpret_cast<void**>(&env), JNI_VERSION_1_6) == JNI_EDETACHED) vm_->AttachCurrentThread(&env, nullptr);
        return env;
    }

    void requestTiles(const std::vector<MptLod2TileId>& requests) {
        std::lock_guard<std::mutex> lock(listenerMutex_);
        JNIEnv* env = env_();
        if (!env || !listener_) {
            for (const auto& t : requests) arrive(Lod2Arrival{key(t.z, t.x, t.y), t, nullptr});
            return;
        }
        jclass cls = env->GetObjectClass(listener_);
        jmethodID m = env->GetMethodID(cls, "requestTile", "(III)V");
        for (const auto& t : requests) env->CallVoidMethod(listener_, m, jint(t.z), jint(t.x), jint(t.y));
        env->DeleteLocalRef(cls);
    }

    JavaVM* vm_;
    jobject listener_;
    MptLod2Style* style_;
    Lod2Options opt_;
    std::unique_ptr<Lod2Renderer> renderer_;
    bool ready_ = false;
    std::mutex mutex_;
    std::mutex listenerMutex_;
    std::vector<Lod2Arrival> arrivals_;
    std::unordered_map<uint64_t, Lod2Tile> tiles_;
    std::list<uint64_t> lru_;  // front: most recently drawn
    std::unordered_set<uint64_t> wanted_, inFlight_;
    uint64_t gpuBytes_ = 0, built_ = 0;
};

class Lod2Host final : public mln::style::CustomLayerHost {
public:
    explicit Lod2Host(std::shared_ptr<Lod2State> s) : state_(std::move(s)) {}
    void initialize(const mln::style::CustomLayerInitParameters&) override { state_->initialize(); }
    void render(const mln::style::CustomLayerRenderParameters& p) override { state_->render(p); }
    void contextLost() override { state_->contextLost(); }
    void deinitialize() override { state_->deinitialize(); }

private:
    std::shared_ptr<Lod2State> state_;
};

struct Lod2Handle {
    std::shared_ptr<Lod2State> state;
    Lod2Host* host;
    std::string layer;
};

Lod2Handle* handle(jlong h) { return reinterpret_cast<Lod2Handle*>(h); }

std::string str(JNIEnv* env, jstring s) {
    if (!s) return {};
    const char* c = env->GetStringUTFChars(s, nullptr);
    std::string out(c);
    env->ReleaseStringUTFChars(s, c);
    return out;
}

void throwJava(JNIEnv* env, const char* cls, const char* msg) { env->ThrowNew(env->FindClass(cls), msg); }

} // namespace
} // namespace mpt

using namespace mpt;

extern "C" {

JNIEXPORT jlong JNICALL Java_mpt_maplibre_Lod2Layer_nativeCreate(JNIEnv* env, jobject thiz, jstring styleJson, jstring sourceLayer, jint minzoom, jint maxzoom, jdouble memoryMB) {
    std::unique_ptr<Lod2Renderer> r = makeLod2Renderer();
    if (!r) {
        throwJava(env, "java/lang/UnsupportedOperationException", "Lod2Layer needs the OpenGL ES build of MapLibre (opengl flavor); the Vulkan renderer is not written yet");
        return 0;
    }
    std::string s = str(env, styleJson);
    MptLod2Style* style = mpt_lod2_style_new(reinterpret_cast<const uint8_t*>(s.data()), s.size());
    if (!style) {
        throwJava(env, "java/lang/IllegalArgumentException", mpt_last_error());
        return 0;
    }
    JavaVM* vm = nullptr;
    env->GetJavaVM(&vm);
    Lod2Options o;
    o.minzoom = uint32_t(std::max(0, int(minzoom)));
    o.maxzoom = uint32_t(std::max(int(minzoom), int(maxzoom)));
    o.memoryBytes = uint64_t(std::max(16.0, double(memoryMB)) * 1048576.0);
    auto state = std::make_shared<Lod2State>(vm, env->NewGlobalRef(thiz), style, o, std::move(r));
    return reinterpret_cast<jlong>(new Lod2Handle{state, new Lod2Host(state), sourceLayer ? str(env, sourceLayer) : "buildings"});
}

/// The CustomLayerHost* for org.maplibre.android.style.layers.CustomLayer(id, host). Call once.
JNIEXPORT jlong JNICALL Java_mpt_maplibre_Lod2Layer_nativeHost(JNIEnv*, jobject, jlong h) {
    Lod2Host* host = handle(h)->host;
    handle(h)->host = nullptr;
    return reinterpret_cast<jlong>(static_cast<mln::style::CustomLayerHost*>(host));
}

/// MLT bytes of tile z/x/y arrived (Kotlin worker thread): build the LoD2 mesh here. Null data =
/// empty or failed (remembered, not refetched while cached).
JNIEXPORT void JNICALL Java_mpt_maplibre_Lod2Layer_nativeTileData(JNIEnv* env, jobject, jlong h, jint z, jint x, jint y, jbyteArray data) {
    Lod2Arrival a;
    a.id = MptLod2TileId{uint32_t(z), uint32_t(x), uint32_t(y)};
    a.key = key(a.id.z, a.id.x, a.id.y);
    if (data) {
        jsize len = env->GetArrayLength(data);
        jbyte* bytes = env->GetByteArrayElements(data, nullptr);
        a.tile = mpt_lod2_tile_build(reinterpret_cast<const uint8_t*>(bytes), size_t(len), a.id.z, a.id.x, a.id.y, handle(h)->layer.c_str());
        env->ReleaseByteArrayElements(data, bytes, JNI_ABORT);
        if (!a.tile) LOGW("lod2 tile %d/%d/%d: %s", z, x, y, mpt_last_error());
    }
    handle(h)->state->arrive(a);
}

JNIEXPORT jboolean JNICALL Java_mpt_maplibre_Lod2Layer_nativeSetPaint(JNIEnv* env, jobject, jlong h, jstring name, jstring json) {
    std::string n = str(env, name);
    bool ok = handle(h)->state->setPaint(n.c_str(), str(env, json));
    if (!ok) throwJava(env, "java/lang/IllegalArgumentException", mpt_last_error());
    return ok ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jboolean JNICALL Java_mpt_maplibre_Lod2Layer_nativeSetFilter(JNIEnv* env, jobject, jlong h, jstring json) {
    bool ok = handle(h)->state->setFilter(json ? str(env, json) : "null");
    if (!ok) throwJava(env, "java/lang/IllegalArgumentException", mpt_last_error());
    return ok ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jstring JNICALL Java_mpt_maplibre_Lod2Layer_nativeStats(JNIEnv* env, jobject, jlong h) {
    return env->NewStringUTF(handle(h)->state->stats().c_str());
}

JNIEXPORT void JNICALL Java_mpt_maplibre_Lod2Layer_nativeRelease(JNIEnv*, jobject, jlong h) {
    Lod2Handle* hd = handle(h);
    hd->state->detachListener();
    delete hd->host;  // only if it was never handed to MapLibre
    delete hd;
}

} // extern "C"
