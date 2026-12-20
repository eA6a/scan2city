// OpenGL ES 3 backend of the LoD2 layer. Same shading as the web layer (src/map/lod2/lod2Layer.ts):
// colours from the per-tile table by feature index and surface, sky + sun lighting, premultiplied.
#include "lod2_layer.hpp"

#include <GLES3/gl3.h>

#include <cmath>

namespace mpt {
namespace {

const char* kVs = R"(#version 300 es
layout(location=0) in vec3 aPos;
layout(location=1) in vec3 aNrm;
layout(location=2) in float aSurface;
layout(location=3) in uint aFeature;
uniform mat4 uMatrix;
uniform highp sampler2D uTable;
out vec4 vColor;
out vec3 vNrm;
void main() {
  int f = int(aFeature);
  int s = int(aSurface + 0.5);
  vColor = texelFetch(uTable, ivec2(f % 256, (f / 256) * 2 + s), 0);
  vNrm = aNrm;
  gl_Position = uMatrix * vec4(aPos, 1.0);
})";

const char* kFs = R"(#version 300 es
precision highp float;
in vec4 vColor;
in vec3 vNrm;
uniform vec3 uSun;
out vec4 frag;
void main() {
  if (vColor.a < 0.004) discard;
  vec3 n = normalize(vNrm);
  float lambert = max(dot(n, uSun), 0.0);
  float sky = 0.5 + 0.5 * n.z;
  vec3 c = vColor.rgb * (0.38 + 0.22 * sky + 0.55 * lambert);
  frag = vec4(c * vColor.a, vColor.a);
})";

GLuint compile(GLenum type, const char* src) {
    GLuint s = glCreateShader(type);
    glShaderSource(s, 1, &src, nullptr);
    glCompileShader(s);
    GLint ok = 0;
    glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
    if (!ok) {
        char log[1024];
        glGetShaderInfoLog(s, sizeof log, nullptr, log);
        LOGW("lod2 shader: %s", log);
        glDeleteShader(s);
        return 0;
    }
    return s;
}

struct GlLod2Tile final : Lod2GpuTile {
    GLuint vao = 0, vbo = 0, ibo = 0, table = 0;
    GLsizei indexCount = 0;
};

class GlLod2Renderer final : public Lod2Renderer {
public:
    bool initialize() override {
        GLuint vs = compile(GL_VERTEX_SHADER, kVs), fs = compile(GL_FRAGMENT_SHADER, kFs);
        if (!vs || !fs) return false;
        program_ = glCreateProgram();
        glAttachShader(program_, vs);
        glAttachShader(program_, fs);
        glLinkProgram(program_);
        glDeleteShader(vs);
        glDeleteShader(fs);
        GLint ok = 0;
        glGetProgramiv(program_, GL_LINK_STATUS, &ok);
        if (!ok) {
            LOGW("lod2 program failed to link");
            return false;
        }
        uMatrix_ = glGetUniformLocation(program_, "uMatrix");
        uTable_ = glGetUniformLocation(program_, "uTable");
        uSun_ = glGetUniformLocation(program_, "uSun");
        return true;
    }

    std::unique_ptr<Lod2GpuTile> upload(const MptLod2Mesh& m) override {
        if (m.index_count == 0) return nullptr;
        auto t = std::make_unique<GlLod2Tile>();
        glGenVertexArrays(1, &t->vao);
        glBindVertexArray(t->vao);
        glGenBuffers(1, &t->vbo);
        glBindBuffer(GL_ARRAY_BUFFER, t->vbo);
        glBufferData(GL_ARRAY_BUFFER, GLsizeiptr(m.vertex_count) * MPT_LOD2_VERTEX_STRIDE, m.vertices, GL_STATIC_DRAW);
        glGenBuffers(1, &t->ibo);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, t->ibo);
        glBufferData(GL_ELEMENT_ARRAY_BUFFER, GLsizeiptr(m.index_count) * 4, m.indices, GL_STATIC_DRAW);
        const GLsizei st = MPT_LOD2_VERTEX_STRIDE;
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 3, GL_FLOAT, GL_FALSE, st, reinterpret_cast<void*>(0));
        glEnableVertexAttribArray(1);
        glVertexAttribPointer(1, 3, GL_BYTE, GL_TRUE, st, reinterpret_cast<void*>(12));
        glEnableVertexAttribArray(2);
        glVertexAttribPointer(2, 1, GL_UNSIGNED_BYTE, GL_FALSE, st, reinterpret_cast<void*>(15));
        glEnableVertexAttribArray(3);
        glVertexAttribIPointer(3, 1, GL_UNSIGNED_INT, st, reinterpret_cast<void*>(16));
        glBindVertexArray(0);
        t->indexCount = GLsizei(m.index_count);
        return t;
    }

    void setTable(Lod2GpuTile& g, const uint8_t* rgba, uint32_t width, uint32_t rows) override {
        auto& t = static_cast<GlLod2Tile&>(g);
        if (!t.table) {
            glGenTextures(1, &t.table);
            glBindTexture(GL_TEXTURE_2D, t.table);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
        } else {
            glBindTexture(GL_TEXTURE_2D, t.table);
        }
        glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, GLsizei(width), GLsizei(rows), 0, GL_RGBA, GL_UNSIGNED_BYTE, rgba);
    }

    void destroy(std::unique_ptr<Lod2GpuTile> g) override {
        if (!g) return;
        auto& t = static_cast<GlLod2Tile&>(*g);
        glDeleteVertexArrays(1, &t.vao);
        GLuint b[2] = {t.vbo, t.ibo};
        glDeleteBuffers(2, b);
        if (t.table) glDeleteTextures(1, &t.table);
    }

    void draw(const mln::style::CustomLayerRenderParameters& p, const std::vector<Lod2Draw>& draws) override {
        if (!program_ || draws.empty()) return;
        glUseProgram(program_);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LEQUAL);
        glDepthMask(GL_TRUE);
        glDisable(GL_CULL_FACE);  // the y-flipped tile frame reverses winding
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
        // sun fixed in the map frame, from the north-west, 50° up (same as the web layer)
        (void)p;
        double az = 315.0 * M_PI / 180.0, el = 50.0 * M_PI / 180.0;
        glUniform3f(uSun_, float(std::sin(az) * std::cos(el)), float(std::cos(az) * std::cos(el)), float(std::sin(el)));
        glUniform1i(uTable_, 0);
        glActiveTexture(GL_TEXTURE0);
        for (const Lod2Draw& d : draws) {
            auto* t = static_cast<const GlLod2Tile*>(d.tile);
            if (!t->table) continue;
            glUniformMatrix4fv(uMatrix_, 1, GL_FALSE, d.mvp);
            glBindTexture(GL_TEXTURE_2D, t->table);
            glBindVertexArray(t->vao);
            glDrawElements(GL_TRIANGLES, t->indexCount, GL_UNSIGNED_INT, nullptr);
        }
        glBindVertexArray(0);
        glDisable(GL_BLEND);
    }

    void contextLost() override { program_ = 0; }

    void deinitialize() override {
        if (program_) glDeleteProgram(program_);
        program_ = 0;
    }

private:
    GLuint program_ = 0;
    GLint uMatrix_ = -1, uTable_ = -1, uSun_ = -1;
};

} // namespace

std::unique_ptr<Lod2Renderer> makeLod2Renderer() { return std::make_unique<GlLod2Renderer>(); }

} // namespace mpt
