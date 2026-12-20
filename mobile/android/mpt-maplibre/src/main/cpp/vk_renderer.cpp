// Vulkan backend of the MPT3D layer (MapLibre's default android-sdk artifact, 13.4.0+).
//
// MapLibre hands a custom layer its VkDevice, a compatible VkRenderPass and a command buffer
// that is already inside the render pass, with viewport and scissor set. It gives no queue, so
// nothing can be copied into device-local images: every tile is ONE host-visible, coherent
// buffer holding its vertex streams, indices and textures, and textures are read as uniform
// texel buffers (filtering, wrapping and mip selection in shaders/mpt.frag).
// GPU objects are freed a few frames after the layer stops using them, because the command
// buffers that reference them may still be in flight.
#include "layer.hpp"
#include "mln/vulkan_params.hpp"
#include "vk_shaders.h"

#include <vulkan/vulkan.h>

#include <algorithm>
#include <cmath>
#include <cstring>
#include <deque>
#include <unordered_map>

namespace mpt {
namespace {

constexpr uint64_t kFramesInFlight = 4;  // MapLibre records at most a few frames ahead

struct Push {
    float mvp[16];
    float baseColor[4];
    float emissiveCutoff[4];
    uint32_t info[4];
};
static_assert(sizeof(Push) == 112, "must match shaders/mpt.glsl");

enum : uint32_t {
    kModePoints = 1,
    kFlagClassColors = 1u << 8,
    kFlagTexture = 1u << 9,
    kFlagRgb = 1u << 10,
};

// pipeline variants
enum : uint32_t {
    kKeyNormal = 1,
    kKeyUv = 2,
    kKeyColor = 4,
    kKeyClass = 8,
    kKeyRgb = 16,
    kKeyPoints = 32,
    kKeyBlend = 64,
};

VkDeviceSize alignUp(VkDeviceSize v, VkDeviceSize a) { return (v + a - 1) / a * a; }

uint32_t wrapBits(uint32_t w) { return w == 33071 ? 1u : w == 33648 ? 2u : 0u; }

struct Allocation {
    VkBuffer buffer = VK_NULL_HANDLE;
    VkDeviceMemory memory = VK_NULL_HANDLE;
};

struct VkTex {
    VkBufferView view = VK_NULL_HANDLE;
    VkDescriptorSet set = VK_NULL_HANDLE;
    uint32_t width = 0, height = 0, levels = 0, wrap[2] = {};
};

struct VkLayer {
    uint32_t kind = 0;
    uint32_t vertexCount = 0, indexCount = 0;
    VkIndexType indexType = VK_INDEX_TYPE_UINT16;
    double offset[3] = {}, scale[3] = {1, 1, 1};
    uint32_t key = 0;  // kKey* attribute bits
    VkDeviceSize pos = 0, normal = 0, uv = 0, color = 0, cls = 0, index = 0;
    std::vector<MptGroup> groups;
    std::vector<MptMaterial> materials;
    std::vector<int> textures;  // layer texture -> VkTile::textures, -1: none
};

struct VkTile final : GpuTile {
    Allocation alloc;
    VkDescriptorPool pool = VK_NULL_HANDLE;
    std::vector<VkTex> textures;
    std::vector<VkLayer> layers;
};

/// RGBA8 mip chain, level after level, dropping top levels until it fits `maxTexels`.
struct MipChain {
    std::vector<uint8_t> rgba;
    uint32_t width = 0, height = 0, levels = 0;
};

MipChain buildMips(const Image& img, uint64_t maxTexels) {
    std::vector<std::vector<uint8_t>> levels;
    std::vector<std::pair<uint32_t, uint32_t>> sizes;
    levels.push_back(img.rgba);
    sizes.emplace_back(uint32_t(img.width), uint32_t(img.height));
    while (sizes.back().first > 1 || sizes.back().second > 1) {
        auto [w, h] = sizes.back();
        uint32_t nw = std::max(1u, w / 2), nh = std::max(1u, h / 2);
        const std::vector<uint8_t>& src = levels.back();
        std::vector<uint8_t> dst(size_t(nw) * nh * 4);
        for (uint32_t y = 0; y < nh; y++)
            for (uint32_t x = 0; x < nw; x++)
                for (int c = 0; c < 4; c++) {
                    uint32_t x0 = std::min(2 * x, w - 1), x1 = std::min(2 * x + 1, w - 1);
                    uint32_t y0 = std::min(2 * y, h - 1), y1 = std::min(2 * y + 1, h - 1);
                    uint32_t s = src[(size_t(y0) * w + x0) * 4 + c] + src[(size_t(y0) * w + x1) * 4 + c] + src[(size_t(y1) * w + x0) * 4 + c] + src[(size_t(y1) * w + x1) * 4 + c];
                    dst[(size_t(y) * nw + x) * 4 + c] = uint8_t((s + 2) / 4);
                }
        levels.push_back(std::move(dst));
        sizes.emplace_back(nw, nh);
    }
    size_t first = 0;
    auto texels = [&](size_t from) {
        uint64_t n = 0;
        for (size_t i = from; i < sizes.size(); i++) n += uint64_t(sizes[i].first) * sizes[i].second;
        return n;
    };
    while (first + 1 < sizes.size() && (texels(first) > maxTexels || sizes[first].first > 0xFFFF || sizes[first].second > 0xFFFF)) first++;
    MipChain m;
    if (texels(first) > maxTexels) return m;
    m.width = sizes[first].first;
    m.height = sizes[first].second;
    m.levels = uint32_t(std::min<size_t>(sizes.size() - first, 255));
    for (size_t i = first; i < first + m.levels; i++) m.rgba.insert(m.rgba.end(), levels[i].begin(), levels[i].end());
    return m;
}

class VkRenderer final : public Renderer {
public:
    explicit VkRenderer(const Options& o) : opt_(o) {}

    void initialize(const mln::style::CustomLayerInitParameters& base) override {
        const auto& p = static_cast<const mpt_vk::InitParameters&>(base);
        device_ = p.device;
        physical_ = p.physicalDevice;
        vkGetPhysicalDeviceMemoryProperties(physical_, &memory_);
        VkPhysicalDeviceProperties props{};
        vkGetPhysicalDeviceProperties(physical_, &props);
        maxTexels_ = props.limits.maxTexelBufferElements;
        texelAlign_ = std::max<VkDeviceSize>(props.limits.minTexelBufferOffsetAlignment, 16);

        vert_ = shaderModule(kMptVertSpv, sizeof kMptVertSpv);
        frag_ = shaderModule(kMptFragSpv, sizeof kMptFragSpv);

        VkDescriptorSetLayoutBinding binding{0, VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER, 1, VK_SHADER_STAGE_FRAGMENT_BIT, nullptr};
        VkDescriptorSetLayoutCreateInfo dl{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, nullptr, 0, 1, &binding};
        vkCreateDescriptorSetLayout(device_, &dl, nullptr, &setLayout_);
        VkPushConstantRange range{VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(Push)};
        VkPipelineLayoutCreateInfo pl{VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, nullptr, 0, 1, &setLayout_, 1, &range};
        vkCreatePipelineLayout(device_, &pl, nullptr, &layout_);

        // stand-ins for missing attributes (bound with stride 0) and the untextured descriptor
        uint8_t dummy[64] = {};
        const int16_t up[3] = {0, 32767, 0};  // normal (0, 1, 0)
        std::memcpy(dummy + 0, up, sizeof up);
        std::memset(dummy + 16, 0xFF, 4);  // white, opaque
        dummy[20] = 1;                     // class 1 (unclassified)
        std::memset(dummy + 32, 0xFF, 4);  // 1 white texel
        dummy_ = allocate(sizeof dummy, VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_UNIFORM_TEXEL_BUFFER_BIT, dummy);
        dummyView_ = texelView(dummy_.buffer, 32, 4);
        VkDescriptorPoolSize size{VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER, 1};
        VkDescriptorPoolCreateInfo dp{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, nullptr, 0, 1, 1, &size};
        vkCreateDescriptorPool(device_, &dp, nullptr, &dummyPool_);
        dummySet_ = descriptor(dummyPool_, dummyView_);
        ready_ = vert_ && frag_ && layout_ && dummy_.buffer && dummySet_;
        if (!ready_) LOGW("Vulkan setup failed: the layer will not draw");
    }

    std::unique_ptr<GpuTile> upload(const Arrival& a) override {
        if (!ready_) return nullptr;
        auto t = std::make_unique<VkTile>();
        uint32_t n = mpt_tile_layer_count(a.tile);

        // 1. lay out every stream of every layer, then the textures, in one buffer
        struct Copy {
            VkDeviceSize at;
            const void* data;
            size_t bytes;
        };
        std::vector<Copy> copies;
        std::vector<MipChain> mips;
        VkDeviceSize size = 0;
        auto place = [&](const void* data, size_t bytes, VkDeviceSize align = 16) {
            size = alignUp(size, align);
            VkDeviceSize at = size;
            copies.push_back({at, data, bytes});
            size += bytes;
            return at;
        };
        for (uint32_t li = 0; li < n; li++) {
            MptLayerInfo info{};
            if (!mpt_tile_layer(a.tile, li, &info) || !info.vertex_count || !info.positions) continue;
            VkLayer l;
            l.kind = info.kind;
            l.vertexCount = info.vertex_count;
            std::memcpy(l.offset, info.offset, sizeof l.offset);
            std::memcpy(l.scale, info.scale, sizeof l.scale);
            const size_t vc = info.vertex_count;
            l.pos = place(info.positions, vc * 6);
            if (info.normals) l.key |= kKeyNormal, l.normal = place(info.normals, vc * 6);
            if (info.uvs) l.key |= kKeyUv, l.uv = place(info.uvs, vc * 8);
            if (info.colors && (info.color_components == 3 || info.color_components == 4)) {
                l.key |= kKeyColor | (info.color_components == 3 ? kKeyRgb : 0);
                l.color = place(info.colors, vc * info.color_components);
            }
            if (info.classification) l.key |= kKeyClass, l.cls = place(info.classification, vc);
            if (info.kind == MPT_LAYER_POINTS) l.key |= kKeyPoints;
            if (info.kind == MPT_LAYER_MESH && info.index_count) {
                l.indexCount = info.index_count;
                l.indexType = info.index_size == 4 ? VK_INDEX_TYPE_UINT32 : VK_INDEX_TYPE_UINT16;
                l.index = place(info.indices, size_t(info.index_count) * info.index_size);
            }
            for (uint32_t i = 0; i < info.group_count; i++) {
                MptGroup gr{};
                if (mpt_tile_group(a.tile, li, i, &gr)) l.groups.push_back(gr);
            }
            for (uint32_t i = 0; i < info.material_count; i++) {
                MptMaterial m{};
                if (mpt_tile_material(a.tile, li, i, &m)) l.materials.push_back(m);
            }
            if (li < a.images.size()) {
                for (const Image& img : a.images[li]) {
                    MipChain m = img.rgba.empty() ? MipChain{} : buildMips(img, maxTexels_);
                    if (m.rgba.empty()) {
                        l.textures.push_back(-1);
                        continue;
                    }
                    l.textures.push_back(int(mips.size()));
                    VkTex tex;
                    tex.width = m.width;
                    tex.height = m.height;
                    tex.levels = m.levels;
                    tex.wrap[0] = wrapBits(img.wrap[0]);
                    tex.wrap[1] = wrapBits(img.wrap[1]);
                    t->textures.push_back(tex);
                    mips.push_back(std::move(m));
                }
            }
            t->layers.push_back(std::move(l));
        }
        std::vector<VkDeviceSize> texAt;
        for (const MipChain& m : mips) texAt.push_back(place(m.rgba.data(), m.rgba.size(), texelAlign_));
        if (t->layers.empty() || !size) return nullptr;

        // 2. one host-visible buffer
        std::vector<uint8_t> bytes(size_t(size), 0);
        for (const Copy& c : copies) std::memcpy(bytes.data() + c.at, c.data, c.bytes);
        t->alloc = allocate(size, VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_INDEX_BUFFER_BIT | (mips.empty() ? 0 : VK_BUFFER_USAGE_UNIFORM_TEXEL_BUFFER_BIT), bytes.data());
        if (!t->alloc.buffer) return nullptr;

        // 3. texture views and descriptors
        if (!mips.empty()) {
            VkDescriptorPoolSize ps{VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER, uint32_t(mips.size())};
            VkDescriptorPoolCreateInfo dp{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, nullptr, 0, uint32_t(mips.size()), 1, &ps};
            vkCreateDescriptorPool(device_, &dp, nullptr, &t->pool);
            for (size_t i = 0; i < mips.size(); i++) {
                VkTex& tex = t->textures[i];
                tex.view = texelView(t->alloc.buffer, texAt[i], mips[i].rgba.size());
                tex.set = tex.view && t->pool ? descriptor(t->pool, tex.view) : VK_NULL_HANDLE;
            }
        }
        return t;
    }

    void destroy(std::unique_ptr<GpuTile> t) override {
        if (t) retired_.push_back({frame_ + kFramesInFlight, std::move(t)});
    }

    void draw(const mln::style::CustomLayerRenderParameters& base, const float mvpGl[16], const std::vector<const GpuTile*>& tiles) override {
        frame_++;
        collect(false);
        if (!ready_) return;
        const auto& p = static_cast<const mpt_vk::RenderParameters&>(base);
        if (p.device != device_ || !p.commandBuffer) return;
        if (p.renderPass != renderPass_) {
            // a new pass (e.g. the surface changed): pipelines are rebuilt against it
            for (auto& [key, pipe] : pipelines_) retiredPipelines_.push_back({frame_ + kFramesInFlight, pipe});
            pipelines_.clear();
            renderPass_ = p.renderPass;
        }

        // OpenGL clip space -> Vulkan: rotate for the surface pre-rotation, then flip y
        // (as MapLibre does for its own drawables). Depth stays [-w, w]; z < 0 is clipped there too.
        float mvp[16];
        const double r = p.screenPreRotationRadiansClockwise, c = std::cos(r), s = std::sin(r);
        for (int col = 0; col < 4; col++) {
            double x = mvpGl[col * 4 + 0], y = mvpGl[col * 4 + 1];
            mvp[col * 4 + 0] = float(c * x - s * y);
            mvp[col * 4 + 1] = float(-(s * x + c * y));
            mvp[col * 4 + 2] = mvpGl[col * 4 + 2];
            mvp[col * 4 + 3] = mvpGl[col * 4 + 3];
        }

        VkCommandBuffer cmd = p.commandBuffer;
        const uint32_t viewport = uint32_t(std::clamp(p.width, 1.0, 65535.0)) | (uint32_t(std::clamp(p.height, 1.0, 65535.0)) << 16);
        VkPipeline bound = VK_NULL_HANDLE;
        auto bind = [&](uint32_t key) {
            VkPipeline pipe = pipeline(key);
            if (pipe && pipe != bound) vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipe);
            bound = pipe;
            return pipe != VK_NULL_HANDLE;
        };

        // opaque first, then blended materials (no depth writes) on top
        for (int pass = 0; pass < 2; pass++) {
            for (const GpuTile* gt : tiles) {
                const VkTile& t = static_cast<const VkTile&>(*gt);
                for (const VkLayer& l : t.layers) {
                    Push push{};
                    layerMatrix(mvp, l.offset, l.scale, push.mvp);
                    bindVertices(cmd, t, l);
                    if (l.kind == MPT_LAYER_POINTS) {
                        if (pass != 0 || !bind(l.key)) continue;
                        const bool classColors = (opt_.classColors || !(l.key & kKeyColor)) && (l.key & kKeyClass);
                        push.info[0] = kModePoints | (classColors ? kFlagClassColors : 0) | ((l.key & kKeyRgb) ? kFlagRgb : 0);
                        const float size = float(opt_.pointSize);
                        std::memcpy(&push.info[1], &size, 4);
                        push.info[2] = viewport;
                        vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, layout_, 0, 1, &dummySet_, 0, nullptr);
                        vkCmdPushConstants(cmd, layout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof push, &push);
                        vkCmdDraw(cmd, 4, l.vertexCount, 0, 0);
                        continue;
                    }
                    if (!l.indexCount) continue;
                    vkCmdBindIndexBuffer(cmd, t.alloc.buffer, l.index, l.indexType);
                    std::vector<MptGroup> groups = l.groups;
                    if (groups.empty()) groups.push_back({0, l.indexCount, 0xFFFFFFFFu});
                    for (const MptGroup& gr : groups) {
                        MptMaterial mat = gr.material < l.materials.size() ? l.materials[gr.material] : defaultMaterial();
                        const bool blend = mat.alpha_mode == 2;
                        if (blend != (pass == 1) || !bind(l.key | (blend ? kKeyBlend : 0))) continue;
                        std::memcpy(push.baseColor, mat.base_color, sizeof push.baseColor);
                        std::memcpy(push.emissiveCutoff, mat.emissive, 3 * sizeof(float));
                        push.emissiveCutoff[3] = mat.alpha_mode == 1 ? mat.alpha_cutoff : -1.0f;
                        push.info[0] = (l.key & kKeyRgb) ? kFlagRgb : 0;
                        VkDescriptorSet set = dummySet_;
                        const int ti = mat.base_color_texture >= 0 && size_t(mat.base_color_texture) < l.textures.size() ? l.textures[size_t(mat.base_color_texture)] : -1;
                        if (ti >= 0 && (l.key & kKeyUv) && t.textures[size_t(ti)].set) {
                            const VkTex& tex = t.textures[size_t(ti)];
                            set = tex.set;
                            push.info[0] |= kFlagTexture | (tex.wrap[0] << 12) | (tex.wrap[1] << 14) | (tex.levels << 16);
                            push.info[2] = tex.width | (tex.height << 16);
                        }
                        vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, layout_, 0, 1, &set, 0, nullptr);
                        vkCmdPushConstants(cmd, layout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof push, &push);
                        vkCmdDrawIndexed(cmd, gr.count, 1, gr.start, 0, 0);
                    }
                }
            }
        }
    }

    void contextLost() override {
        // the device is gone: forget the handles without calling Vulkan
        retired_.clear();  // ~GpuTile does not call Vulkan
        retiredPipelines_.clear();
        pipelines_.clear();
        *this = VkRenderer(opt_);
    }

    void deinitialize() override {
        if (!device_) return;
        vkDeviceWaitIdle(device_);
        collect(true);
        for (auto& [key, pipe] : pipelines_) vkDestroyPipeline(device_, pipe, nullptr);
        pipelines_.clear();
        if (dummyPool_) vkDestroyDescriptorPool(device_, dummyPool_, nullptr);
        if (dummyView_) vkDestroyBufferView(device_, dummyView_, nullptr);
        free(dummy_);
        if (layout_) vkDestroyPipelineLayout(device_, layout_, nullptr);
        if (setLayout_) vkDestroyDescriptorSetLayout(device_, setLayout_, nullptr);
        if (vert_) vkDestroyShaderModule(device_, vert_, nullptr);
        if (frag_) vkDestroyShaderModule(device_, frag_, nullptr);
        *this = VkRenderer(opt_);
    }

private:
    VkRenderer& operator=(VkRenderer&&) = default;
    VkRenderer(VkRenderer&&) = default;

    VkShaderModule shaderModule(const uint32_t* code, size_t bytes) {
        VkShaderModuleCreateInfo ci{VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, nullptr, 0, bytes, code};
        VkShaderModule m = VK_NULL_HANDLE;
        if (vkCreateShaderModule(device_, &ci, nullptr, &m) != VK_SUCCESS) LOGW("vkCreateShaderModule failed");
        return m;
    }

    Allocation allocate(VkDeviceSize size, VkBufferUsageFlags usage, const void* fill) {
        Allocation a;
        VkBufferCreateInfo bi{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, nullptr, 0, size, usage, VK_SHARING_MODE_EXCLUSIVE, 0, nullptr};
        if (vkCreateBuffer(device_, &bi, nullptr, &a.buffer) != VK_SUCCESS) return Allocation{};
        VkMemoryRequirements req{};
        vkGetBufferMemoryRequirements(device_, a.buffer, &req);
        const VkMemoryPropertyFlags want = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
        uint32_t type = UINT32_MAX;
        for (uint32_t i = 0; i < memory_.memoryTypeCount && type == UINT32_MAX; i++)
            if ((req.memoryTypeBits & (1u << i)) && (memory_.memoryTypes[i].propertyFlags & want) == want) type = i;
        VkMemoryAllocateInfo ai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, nullptr, req.size, type};
        void* mapped = nullptr;
        if (type == UINT32_MAX || vkAllocateMemory(device_, &ai, nullptr, &a.memory) != VK_SUCCESS || vkBindBufferMemory(device_, a.buffer, a.memory, 0) != VK_SUCCESS ||
            vkMapMemory(device_, a.memory, 0, VK_WHOLE_SIZE, 0, &mapped) != VK_SUCCESS) {
            LOGW("tile buffer allocation failed (%llu bytes)", static_cast<unsigned long long>(size));
            free(a);
            return Allocation{};
        }
        if (fill) std::memcpy(mapped, fill, size_t(size));
        vkUnmapMemory(device_, a.memory);
        return a;
    }

    void free(Allocation& a) {
        if (a.buffer) vkDestroyBuffer(device_, a.buffer, nullptr);
        if (a.memory) vkFreeMemory(device_, a.memory, nullptr);
        a = Allocation{};
    }

    VkBufferView texelView(VkBuffer buffer, VkDeviceSize offset, VkDeviceSize bytes) {
        VkBufferViewCreateInfo ci{VK_STRUCTURE_TYPE_BUFFER_VIEW_CREATE_INFO, nullptr, 0, buffer, VK_FORMAT_R8G8B8A8_UNORM, offset, bytes};
        VkBufferView v = VK_NULL_HANDLE;
        if (vkCreateBufferView(device_, &ci, nullptr, &v) != VK_SUCCESS) LOGW("vkCreateBufferView failed");
        return v;
    }

    VkDescriptorSet descriptor(VkDescriptorPool pool, VkBufferView view) {
        VkDescriptorSetAllocateInfo ai{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, nullptr, pool, 1, &setLayout_};
        VkDescriptorSet set = VK_NULL_HANDLE;
        if (vkAllocateDescriptorSets(device_, &ai, &set) != VK_SUCCESS) return VK_NULL_HANDLE;
        VkWriteDescriptorSet w{VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, nullptr, set, 0, 0, 1, VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER, nullptr, nullptr, &view};
        vkUpdateDescriptorSets(device_, 1, &w, 0, nullptr);
        return set;
    }

    void bindVertices(VkCommandBuffer cmd, const VkTile& t, const VkLayer& l) {
        VkBuffer b = t.alloc.buffer, d = dummy_.buffer;
        const VkBuffer buffers[5] = {b, (l.key & kKeyNormal) ? b : d, (l.key & kKeyUv) ? b : d, (l.key & kKeyColor) ? b : d, (l.key & kKeyClass) ? b : d};
        const VkDeviceSize offsets[5] = {l.pos, (l.key & kKeyNormal) ? l.normal : 0, (l.key & kKeyUv) ? l.uv : 8, (l.key & kKeyColor) ? l.color : 16, (l.key & kKeyClass) ? l.cls : 20};
        vkCmdBindVertexBuffers(cmd, 0, 5, buffers, offsets);
    }

    VkPipeline pipeline(uint32_t key) {
        auto it = pipelines_.find(key);
        if (it != pipelines_.end()) return it->second;
        const bool points = key & kKeyPoints, blend = key & kKeyBlend;
        const VkVertexInputRate rate = points ? VK_VERTEX_INPUT_RATE_INSTANCE : VK_VERTEX_INPUT_RATE_VERTEX;
        const VkVertexInputBindingDescription bindings[5] = {
            {0, 6, rate},
            {1, (key & kKeyNormal) ? 6u : 0u, rate},
            {2, (key & kKeyUv) ? 8u : 0u, rate},
            {3, (key & kKeyColor) ? ((key & kKeyRgb) ? 3u : 4u) : 0u, rate},
            {4, (key & kKeyClass) ? 1u : 0u, rate},
        };
        const VkVertexInputAttributeDescription attributes[8] = {
            {0, 0, VK_FORMAT_R16G16_UNORM, 0},
            {1, 0, VK_FORMAT_R16_UNORM, 4},
            {2, 1, VK_FORMAT_R16G16_SNORM, 0},
            {3, 1, VK_FORMAT_R16_SNORM, 4},
            {4, 2, VK_FORMAT_R32G32_SFLOAT, 0},
            {5, 3, VK_FORMAT_R8G8_UNORM, 0},
            {6, 3, (key & kKeyRgb) ? VK_FORMAT_R8_UNORM : VK_FORMAT_R8G8_UNORM, 2},
            {7, 4, VK_FORMAT_R8_UNORM, 0},
        };
        VkPipelineVertexInputStateCreateInfo vi{VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO, nullptr, 0, 5, bindings, 8, attributes};
        VkPipelineInputAssemblyStateCreateInfo ia{VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO, nullptr, 0, points ? VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP : VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST, VK_FALSE};
        VkPipelineViewportStateCreateInfo vp{VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO, nullptr, 0, 1, nullptr, 1, nullptr};
        VkPipelineRasterizationStateCreateInfo rs{};
        rs.sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
        rs.polygonMode = VK_POLYGON_MODE_FILL;
        rs.cullMode = VK_CULL_MODE_NONE;  // the y-south map frame flips winding: draw double-sided
        rs.frontFace = VK_FRONT_FACE_COUNTER_CLOCKWISE;
        rs.lineWidth = 1.0f;
        VkPipelineMultisampleStateCreateInfo ms{};
        ms.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
        ms.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;
        VkPipelineDepthStencilStateCreateInfo ds{};
        ds.sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;
        ds.depthTestEnable = VK_TRUE;
        ds.depthWriteEnable = blend ? VK_FALSE : VK_TRUE;
        ds.depthCompareOp = VK_COMPARE_OP_LESS_OR_EQUAL;
        VkPipelineColorBlendAttachmentState att{};
        att.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT | VK_COLOR_COMPONENT_B_BIT | VK_COLOR_COMPONENT_A_BIT;
        if (blend) {
            att.blendEnable = VK_TRUE;
            att.srcColorBlendFactor = VK_BLEND_FACTOR_SRC_ALPHA;
            att.dstColorBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
            att.colorBlendOp = VK_BLEND_OP_ADD;
            att.srcAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
            att.dstAlphaBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
            att.alphaBlendOp = VK_BLEND_OP_ADD;
        }
        VkPipelineColorBlendStateCreateInfo cb{};
        cb.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
        cb.attachmentCount = 1;
        cb.pAttachments = &att;
        const VkDynamicState dyn[2] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
        VkPipelineDynamicStateCreateInfo dy{VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO, nullptr, 0, 2, dyn};
        const VkPipelineShaderStageCreateInfo stages[2] = {
            {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, nullptr, 0, VK_SHADER_STAGE_VERTEX_BIT, vert_, "main", nullptr},
            {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, nullptr, 0, VK_SHADER_STAGE_FRAGMENT_BIT, frag_, "main", nullptr},
        };
        VkGraphicsPipelineCreateInfo ci{};
        ci.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
        ci.stageCount = 2;
        ci.pStages = stages;
        ci.pVertexInputState = &vi;
        ci.pInputAssemblyState = &ia;
        ci.pViewportState = &vp;
        ci.pRasterizationState = &rs;
        ci.pMultisampleState = &ms;
        ci.pDepthStencilState = &ds;
        ci.pColorBlendState = &cb;
        ci.pDynamicState = &dy;
        ci.layout = layout_;
        ci.renderPass = renderPass_;
        VkPipeline pipe = VK_NULL_HANDLE;
        if (vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &ci, nullptr, &pipe) != VK_SUCCESS) {
            LOGW("vkCreateGraphicsPipelines failed (variant %u)", key);
            pipe = VK_NULL_HANDLE;
        }
        pipelines_[key] = pipe;  // a failed variant is not retried every frame
        return pipe;
    }

    /// Free what no in-flight frame can still read (everything when `all`).
    void collect(bool all) {
        while (!retired_.empty() && (all || retired_.front().frame <= frame_)) {
            std::unique_ptr<GpuTile> g = std::move(retired_.front().tile);
            retired_.pop_front();
            auto& t = static_cast<VkTile&>(*g);
            for (VkTex& tex : t.textures)
                if (tex.view) vkDestroyBufferView(device_, tex.view, nullptr);
            if (t.pool) vkDestroyDescriptorPool(device_, t.pool, nullptr);
            free(t.alloc);
        }
        while (!retiredPipelines_.empty() && (all || retiredPipelines_.front().first <= frame_)) {
            if (retiredPipelines_.front().second) vkDestroyPipeline(device_, retiredPipelines_.front().second, nullptr);
            retiredPipelines_.pop_front();
        }
    }

    struct Retired {
        uint64_t frame;
        std::unique_ptr<GpuTile> tile;
    };

    Options opt_;
    bool ready_ = false;
    VkDevice device_ = VK_NULL_HANDLE;
    VkPhysicalDevice physical_ = VK_NULL_HANDLE;
    VkPhysicalDeviceMemoryProperties memory_{};
    uint64_t maxTexels_ = 65536;
    VkDeviceSize texelAlign_ = 256;
    VkShaderModule vert_ = VK_NULL_HANDLE, frag_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout setLayout_ = VK_NULL_HANDLE;
    VkPipelineLayout layout_ = VK_NULL_HANDLE;
    VkRenderPass renderPass_ = VK_NULL_HANDLE;
    std::unordered_map<uint32_t, VkPipeline> pipelines_;
    Allocation dummy_;
    VkBufferView dummyView_ = VK_NULL_HANDLE;
    VkDescriptorPool dummyPool_ = VK_NULL_HANDLE;
    VkDescriptorSet dummySet_ = VK_NULL_HANDLE;
    uint64_t frame_ = 0;
    std::deque<Retired> retired_;
    std::deque<std::pair<uint64_t, VkPipeline>> retiredPipelines_;
};

} // namespace

std::unique_ptr<Renderer> makeRenderer(const Options& o) { return std::make_unique<VkRenderer>(o); }

} // namespace mpt
