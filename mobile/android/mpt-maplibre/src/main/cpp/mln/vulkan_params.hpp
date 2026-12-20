// Vulkan subclasses of the custom layer parameters (MapLibre Native 13.8.0,
// include/mln/style/layers/vulkan/custom_layer_{init,render}_parameters.hpp), mirrored with
// plain Vulkan C handles so this library needs neither MapLibre's nor Vulkan-Hpp's headers.
// Layout: a reference is stored as a pointer, and vk::Device / vk::RenderPass / ... wrap exactly
// one C handle, so these structs match field for field.
// We do not use MapLibre's dispatcher: core Vulkan entry points come from libvulkan.so, which
// is the same loader MapLibre created the device with.
#pragma once

#include "custom_layer_host.hpp"

#include <vulkan/vulkan.h>

namespace mpt_vk {

struct InitParameters : mln::style::CustomLayerInitParameters {
    const void* dispatcher;  // const vk::detail::DispatchLoaderDynamic&
    VkDevice device;
    VkPhysicalDevice physicalDevice;
};

struct RenderParameters : mln::style::CustomLayerRenderParameters {
    const void* dispatcher;  // const vk::detail::DispatchLoaderDynamic&
    VkDevice device;
    /// compatible with the pass the commands are recorded in: use it to create pipelines
    VkRenderPass renderPass;
    /// inside the active render pass: record draws here
    VkCommandBuffer commandBuffer;
    /// non-zero when the renderer pre-rotates instead of the compositor: rotate clip space
    float screenPreRotationRadiansClockwise;
};

} // namespace mpt_vk
