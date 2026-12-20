// Shared pieces of the Android MPT3D layer: what arrives from Kotlin, and the interface the
// two GPU backends (Vulkan: vk_renderer.cpp, OpenGL ES 3: gl_renderer.cpp) implement.
#pragma once

#include "mln/custom_layer_host.hpp"
#include "mpt.h"

#include <android/log.h>

#include <cstdint>
#include <memory>
#include <vector>

#define MPT_LOG_TAG "MptLayer"
#define LOGW(...) __android_log_print(ANDROID_LOG_WARN, MPT_LOG_TAG, __VA_ARGS__)
#define LOGI(...) __android_log_print(ANDROID_LOG_INFO, MPT_LOG_TAG, __VA_ARGS__)

namespace mpt {

struct Options {
    double maxScreenError = 16, budgetMB = 256, heightMetres = 0, pointSize = 3;
    bool classColors = false;
};

/// A decoded texture (RGBA8, sRGB, not premultiplied).
struct Image {
    int width = 0, height = 0;
    std::vector<uint8_t> rgba;
    uint32_t wrap[2] = {10497, 10497};  // glTF sampler: 10497 repeat, 33071 clamp, 33648 mirror
};

/// Decode PNG / JPEG / WebP / AVIF with the platform codec; empty when it can't.
Image decodeImage(const MptTexture& t);

/// A tile decoded off the render thread, waiting for upload.
struct Arrival {
    uint32_t id = 0;
    MptTile* tile = nullptr;                 // null: the load failed
    std::vector<std::vector<Image>> images;  // per layer, per texture
};

/// GPU copy of one tile. Owned by the layer state; created and destroyed by a Renderer.
struct GpuTile {
    virtual ~GpuTile() = default;  // must not touch the GPU (the context may be gone)
};

class Renderer {
public:
    virtual ~Renderer() = default;
    virtual void initialize(const mln::style::CustomLayerInitParameters&) = 0;
    /// Upload on the render thread (inside render()). Null if nothing could be uploaded.
    virtual std::unique_ptr<GpuTile> upload(const Arrival&) = 0;
    /// Free GPU memory (deferred if the GPU may still read it).
    virtual void destroy(std::unique_ptr<GpuTile>) = 0;
    /// Record the draws. `mvp` maps tileset metres to OpenGL clip space.
    virtual void draw(const mln::style::CustomLayerRenderParameters&, const float mvp[16], const std::vector<const GpuTile*>& tiles) = 0;
    /// The context is gone: forget GPU objects without calling the API.
    virtual void contextLost() = 0;
    /// Free everything (the context is current).
    virtual void deinitialize() = 0;
};

std::unique_ptr<Renderer> makeRenderer(const Options&);

/// ASPRS classes (same palette as CLASS_COLORS in src/mpt/gpu.ts)
extern const float kClassColors[20][3];

/// `mvp * translate(offset) * scale(scale)` in double, cast to float.
inline void layerMatrix(const float mvp[16], const double o[3], const double s[3], float out[16]) {
    for (int c = 0; c < 3; c++)
        for (int r = 0; r < 4; r++) out[c * 4 + r] = float(double(mvp[c * 4 + r]) * s[c]);
    for (int r = 0; r < 4; r++)
        out[12 + r] = float(double(mvp[r]) * o[0] + double(mvp[4 + r]) * o[1] + double(mvp[8 + r]) * o[2] + double(mvp[12 + r]));
}

inline MptMaterial defaultMaterial() { return MptMaterial{{1, 1, 1, 1}, 0, 1, {0, 0, 0}, 0, 0.5f, false, -1, -1, -1, -1}; }

} // namespace mpt
