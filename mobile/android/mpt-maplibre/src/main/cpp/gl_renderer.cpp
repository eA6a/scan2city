// OpenGL ES 3 backend of the MPT3D layer (MapLibre's android-sdk-opengl artifact).
#include "layer.hpp"

#include <GLES3/gl3.h>

#include <cstring>
#include <string>
#include <unordered_map>

namespace mpt {
namespace {

// ---------------------------------------------------------------------------------------------
// Shaders. Positions are u16 normalised to the layer box (u_mvp includes offset and scale);
// normals are unit vectors in the tileset frame; colours and textures are sRGB.

const char* kVertex = R"(#version 300 es
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec2 a_uv;
layout(location = 3) in vec4 a_color;
layout(location = 4) in float a_class;
uniform mat4 u_mvp;
uniform int u_mode;          // 0 mesh, 1 points
uniform int u_point_colors;  // points: 0 rgb attribute, 1 classification
uniform float u_point_size;
uniform vec3 u_class_colors[20];
out vec3 v_normal;
out vec2 v_uv;
out vec4 v_color;
vec3 to_linear(vec3 c) { return pow(c, vec3(2.2)); }
void main() {
  gl_Position = u_mvp * vec4(a_pos, 1.0);
  v_normal = a_normal;
  v_uv = a_uv;
  v_color = vec4(to_linear(a_color.rgb), a_color.a);
  if (u_mode == 1) {
    gl_PointSize = u_point_size;
    if (u_point_colors == 1) v_color = vec4(to_linear(u_class_colors[int(clamp(a_class, 0.0, 19.0))]), 1.0);
  }
}
)";

const char* kFragment = R"(#version 300 es
precision highp float;
in vec3 v_normal;
in vec2 v_uv;
in vec4 v_color;
uniform int u_mode;
uniform vec4 u_base_color;   // linear
uniform vec3 u_emissive;
uniform int u_has_texture;
uniform sampler2D u_texture; // SRGB8_ALPHA8: sampled in linear
uniform float u_alpha_cutoff;
uniform vec3 u_light_dir;    // towards the light, tileset frame
out vec4 frag;
void main() {
  vec4 c = v_color;
  if (u_mode == 0) {
    c *= u_base_color;
    if (u_has_texture == 1) c *= texture(u_texture, v_uv);
    if (c.a < u_alpha_cutoff) discard;
    vec3 n = normalize(v_normal);
    float light = 0.45 + 0.55 * abs(dot(n, u_light_dir)); // abs: double-sided
    c.rgb = c.rgb * light + u_emissive;
  }
  frag = vec4(pow(c.rgb, vec3(1.0 / 2.2)), c.a);
}
)";

GLuint compile(GLenum type, const char* src) {
    GLuint s = glCreateShader(type);
    glShaderSource(s, 1, &src, nullptr);
    glCompileShader(s);
    GLint ok = 0;
    glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
    if (!ok) {
        char log[1024];
        glGetShaderInfoLog(s, sizeof log, nullptr, log);
        LOGW("shader: %s", log);
    }
    return s;
}

struct GlLayer {
    uint32_t kind = 0;
    GLuint vao = 0;
    std::vector<GLuint> buffers;
    GLuint ibo = 0;
    GLenum indexType = GL_UNSIGNED_SHORT;
    uint32_t vertexCount = 0, indexCount = 0;
    double offset[3] = {}, scale[3] = {1, 1, 1};
    bool hasClass = false, hasColor = false;
    std::vector<MptGroup> groups;
    std::vector<MptMaterial> materials;
    std::vector<GLuint> textures;
};

struct GlTile final : GpuTile {
    std::vector<GlLayer> layers;
};

GLenum wrapMode(uint32_t w) { return w == 33071 ? GL_CLAMP_TO_EDGE : w == 33648 ? GL_MIRRORED_REPEAT : GL_REPEAT; }

GLuint uploadBuffer(GLenum target, const void* data, size_t bytes) {
    GLuint b = 0;
    glGenBuffers(1, &b);
    glBindBuffer(target, b);
    glBufferData(target, GLsizeiptr(bytes), data, GL_STATIC_DRAW);
    return b;
}

class GlRenderer final : public Renderer {
public:
    explicit GlRenderer(const Options& o) : opt_(o) {}

    void initialize(const mln::style::CustomLayerInitParameters&) override {
        GLuint vs = compile(GL_VERTEX_SHADER, kVertex), fs = compile(GL_FRAGMENT_SHADER, kFragment);
        program_ = glCreateProgram();
        glAttachShader(program_, vs);
        glAttachShader(program_, fs);
        glLinkProgram(program_);
        glDeleteShader(vs);
        glDeleteShader(fs);
        for (const char* name : {"u_mvp", "u_mode", "u_point_colors", "u_point_size", "u_class_colors", "u_base_color", "u_emissive", "u_has_texture", "u_texture", "u_alpha_cutoff", "u_light_dir"})
            loc_[name] = glGetUniformLocation(program_, name);
    }

    std::unique_ptr<GpuTile> upload(const Arrival& a) override {
        auto g = std::make_unique<GlTile>();
        uint32_t n = mpt_tile_layer_count(a.tile);
        for (uint32_t li = 0; li < n; li++) {
            MptLayerInfo info{};
            if (!mpt_tile_layer(a.tile, li, &info)) continue;
            GlLayer l;
            l.kind = info.kind;
            l.vertexCount = info.vertex_count;
            std::memcpy(l.offset, info.offset, sizeof l.offset);
            std::memcpy(l.scale, info.scale, sizeof l.scale);
            glGenVertexArrays(1, &l.vao);
            glBindVertexArray(l.vao);
            auto attr = [&](GLuint loc, const void* data, size_t bytes, GLint size, GLenum type, GLboolean norm) {
                l.buffers.push_back(uploadBuffer(GL_ARRAY_BUFFER, data, bytes));
                glEnableVertexAttribArray(loc);
                glVertexAttribPointer(loc, size, type, norm, 0, nullptr);
            };
            const size_t vc = info.vertex_count;
            attr(0, info.positions, vc * 6, 3, GL_UNSIGNED_SHORT, GL_TRUE);
            if (info.normals) attr(1, info.normals, vc * 6, 3, GL_SHORT, GL_TRUE);
            else glVertexAttrib3f(1, 0.f, 1.f, 0.f);
            if (info.uvs) attr(2, info.uvs, vc * 8, 2, GL_FLOAT, GL_FALSE);
            else glVertexAttrib2f(2, 0.f, 0.f);
            if (info.colors) {
                attr(3, info.colors, vc * info.color_components, GLint(info.color_components), GL_UNSIGNED_BYTE, GL_TRUE);
                l.hasColor = true;
            } else {
                glVertexAttrib4f(3, 1.f, 1.f, 1.f, 1.f);
            }
            if (info.classification) {
                attr(4, info.classification, vc, 1, GL_UNSIGNED_BYTE, GL_FALSE);
                l.hasClass = true;
            } else {
                glVertexAttrib1f(4, 1.f);
            }
            if (info.kind == MPT_LAYER_MESH && info.index_count) {
                l.indexCount = info.index_count;
                l.indexType = info.index_size == 4 ? GL_UNSIGNED_INT : GL_UNSIGNED_SHORT;
                l.ibo = uploadBuffer(GL_ELEMENT_ARRAY_BUFFER, info.indices, size_t(info.index_count) * info.index_size);
            }
            glBindVertexArray(0);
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
                    GLuint t = 0;
                    if (!img.rgba.empty()) {
                        glGenTextures(1, &t);
                        glBindTexture(GL_TEXTURE_2D, t);
                        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
                        glTexImage2D(GL_TEXTURE_2D, 0, GL_SRGB8_ALPHA8, img.width, img.height, 0, GL_RGBA, GL_UNSIGNED_BYTE, img.rgba.data());
                        glGenerateMipmap(GL_TEXTURE_2D);
                        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR);
                        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
                        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GLint(wrapMode(img.wrap[0])));
                        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GLint(wrapMode(img.wrap[1])));
                    }
                    l.textures.push_back(t);
                }
            }
            g->layers.push_back(std::move(l));
        }
        return g;
    }

    void destroy(std::unique_ptr<GpuTile> t) override {
        if (!t) return;
        for (GlLayer& l : static_cast<GlTile&>(*t).layers) {
            glDeleteVertexArrays(1, &l.vao);
            glDeleteBuffers(GLsizei(l.buffers.size()), l.buffers.data());
            if (l.ibo) glDeleteBuffers(1, &l.ibo);
            for (GLuint tex : l.textures)
                if (tex) glDeleteTextures(1, &tex);
        }
    }

    void draw(const mln::style::CustomLayerRenderParameters&, const float mvp[16], const std::vector<const GpuTile*>& tiles) override {
        if (!program_) return;
        glUseProgram(program_);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LEQUAL);
        glDepthMask(GL_TRUE);
        glDisable(GL_CULL_FACE);  // the map's y-south frame flips winding; draw double-sided
        glDisable(GL_BLEND);
        glUniform1f(loc_["u_point_size"], float(opt_.pointSize));
        glUniform3fv(loc_["u_class_colors"], 20, &kClassColors[0][0]);
        glUniform3f(loc_["u_light_dir"], 0.38f, 0.83f, 0.41f);
        glUniform1i(loc_["u_texture"], 0);
        glActiveTexture(GL_TEXTURE0);
        for (const GpuTile* t : tiles) drawTile(static_cast<const GlTile&>(*t), mvp);
        glBindVertexArray(0);
    }

    void contextLost() override { program_ = 0; }

    void deinitialize() override {
        if (program_) glDeleteProgram(program_);
        program_ = 0;
    }

private:
    void drawTile(const GlTile& g, const float mvp[16]) {
        float m[16];
        for (const GlLayer& l : g.layers) {
            layerMatrix(mvp, l.offset, l.scale, m);
            glUniformMatrix4fv(loc_["u_mvp"], 1, GL_FALSE, m);
            glBindVertexArray(l.vao);
            if (l.kind == MPT_LAYER_POINTS) {
                glUniform1i(loc_["u_mode"], 1);
                glUniform1i(loc_["u_point_colors"], (opt_.classColors || !l.hasColor) && l.hasClass ? 1 : 0);
                glDrawArrays(GL_POINTS, 0, GLsizei(l.vertexCount));
                continue;
            }
            glUniform1i(loc_["u_mode"], 0);
            std::vector<MptGroup> groups = l.groups;
            if (groups.empty()) groups.push_back({0, l.indexCount, 0xFFFFFFFFu});
            for (const MptGroup& gr : groups) {
                MptMaterial mat = defaultMaterial();
                if (gr.material < l.materials.size()) mat = l.materials[gr.material];
                glUniform4fv(loc_["u_base_color"], 1, mat.base_color);
                glUniform3fv(loc_["u_emissive"], 1, mat.emissive);
                glUniform1f(loc_["u_alpha_cutoff"], mat.alpha_mode == 1 ? mat.alpha_cutoff : -1.0f);
                GLuint tex = mat.base_color_texture >= 0 && size_t(mat.base_color_texture) < l.textures.size() ? l.textures[size_t(mat.base_color_texture)] : 0;
                glUniform1i(loc_["u_has_texture"], tex ? 1 : 0);
                glBindTexture(GL_TEXTURE_2D, tex);
                if (mat.alpha_mode == 2) {
                    glEnable(GL_BLEND);
                    glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
                    glDepthMask(GL_FALSE);
                }
                const size_t stride = l.indexType == GL_UNSIGNED_INT ? 4 : 2;
                glDrawElements(GL_TRIANGLES, GLsizei(gr.count), l.indexType, reinterpret_cast<const void*>(size_t(gr.start) * stride));
                if (mat.alpha_mode == 2) {
                    glDisable(GL_BLEND);
                    glDepthMask(GL_TRUE);
                }
            }
        }
    }

    Options opt_;
    GLuint program_ = 0;
    std::unordered_map<std::string, GLint> loc_;
};

} // namespace

std::unique_ptr<Renderer> makeRenderer(const Options& o) { return std::make_unique<GlRenderer>(o); }

} // namespace mpt
