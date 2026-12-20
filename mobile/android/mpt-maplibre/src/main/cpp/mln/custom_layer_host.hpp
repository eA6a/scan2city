// MapLibre Native's custom layer interface as the Android SDK expects it behind
// org.maplibre.android.style.layers.CustomLayer(id, long host).
//
// The AAR ships no C++ headers, so this mirrors MapLibre Native 13.8.0:
//   include/mln/style/layers/custom_layer_host.hpp
//   include/mln/style/layers/custom_layer_init_parameters.hpp
//   include/mln/style/layers/custom_layer_render_parameters.hpp
// It MUST match the SDK version pinned in build.gradle.kts: same field order, same virtual
// method order. Diff it against that tag on every MapLibre upgrade. (13.5.1 renamed the mbgl
// namespace to mln; 13.4.0 added CustomLayerInitParameters and Vulkan support.)
#pragma once

#include <array>

namespace mln {

namespace gfx {
class Context;
} // namespace gfx

namespace style {

struct CustomLayerInitParameters {
    virtual ~CustomLayerInitParameters() = default;
};

struct CustomLayerRenderParameters {
    double width;
    double height;
    double latitude;
    double longitude;
    double zoom;
    double bearing;
    double pitch;
    double fieldOfView;
    /// world pixels (worldSize = 512 * 2^zoom), column-major, OpenGL clip space
    std::array<double, 16> projectionMatrix;
    std::array<double, 16> nearClippedProjectionMatrix;
    // (MapLibre's constructor from PaintParameters is not needed here: we never build one)
};

class CustomLayerHost {
public:
    virtual ~CustomLayerHost() = default;
    virtual void initialize(const CustomLayerInitParameters&) = 0;
    virtual void preRender(const mln::gfx::Context&, const CustomLayerRenderParameters&) {}
    virtual void render(const CustomLayerRenderParameters&) = 0;
    virtual void contextLost() = 0;
    virtual void deinitialize() = 0;
};

} // namespace style
} // namespace mln
