// LoD2 buildings layer (lod2_layer.cpp): the interface its GPU backends implement.
#pragma once

#include "mln/custom_layer_host.hpp"
#include "mpt.h"

#include <android/log.h>

#include <cstdint>
#include <memory>
#include <vector>

#ifndef LOGW
#define LOGW(...) __android_log_print(ANDROID_LOG_WARN, "MptLod2", __VA_ARGS__)
#endif

namespace mpt {

/// Colour-table width: feature k reads texel (k % W, (k / W) * 2 + surface). Same as the web layer.
constexpr uint32_t kTableWidth = 256;

struct Lod2Options {
    uint32_t minzoom = 13, maxzoom = 16;
    uint64_t memoryBytes = 192ull << 20;
    size_t maxInFlight = 6, uploadsPerFrame = 4;
};

/// GPU copy of one built tile (mesh + colour table). Destructor must not touch the GPU.
struct Lod2GpuTile {
    virtual ~Lod2GpuTile() = default;
};

struct Lod2Draw {
    const Lod2GpuTile* tile = nullptr;
    float mvp[16];  // tile-local metres (heights scaled) -> clip space
};

class Lod2Renderer {
public:
    virtual ~Lod2Renderer() = default;
    /// False if the backend cannot run (the layer then draws nothing).
    virtual bool initialize() = 0;
    virtual std::unique_ptr<Lod2GpuTile> upload(const MptLod2Mesh&) = 0;
    /// RGBA8 colour table, `width × rows` (walls on even rows, roofs on odd rows).
    virtual void setTable(Lod2GpuTile&, const uint8_t* rgba, uint32_t width, uint32_t rows) = 0;
    virtual void destroy(std::unique_ptr<Lod2GpuTile>) = 0;
    virtual void draw(const mln::style::CustomLayerRenderParameters&, const std::vector<Lod2Draw>&) = 0;
    virtual void contextLost() = 0;
    virtual void deinitialize() = 0;
};

/// The backend this build was compiled for; null when there is none (Vulkan, for now).
std::unique_ptr<Lod2Renderer> makeLod2Renderer();

} // namespace mpt
