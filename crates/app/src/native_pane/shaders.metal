// The native pane's two passes, after Ghostty's Metal renderer (`ghostty:src/renderer/shaders/
// shaders.metal`, `cell_bg` and `cell_text`): every cell's background from one buffer in a single
// full-screen triangle, then each glyph, sprite box and cursor box as an instanced quad at whole
// device pixels. Colors are sRGB-encoded bytes and blend as they are, as Ghostty's default
// `alpha-blending = native` does on macOS.

#include <metal_stdlib>
using namespace metal;

struct Uniforms {
    float2 viewport;   // the drawable, px
    float2 cell;       // one cell, px
    uint2 grid;        // columns, and the rows of cells the frame has
    float2 origin;     // where the first of them starts, px (a smooth scroll moves it)
    float4 background; // the terminal's default background
};

struct BgOut {
    float4 position [[position]];
};

vertex BgOut bg_vertex(uint vid [[vertex_id]]) {
    float2 p = float2((vid << 1) & 2, vid & 2);
    BgOut out;
    out.position = float4(p * 2.0 - 1.0, 0.0, 1.0);
    return out;
}

fragment float4 bg_fragment(BgOut in [[stage_in]],
                            constant Uniforms &u [[buffer(0)]],
                            constant uchar4 *cells [[buffer(1)]]) {
    float2 p = (in.position.xy - u.origin) / u.cell;
    if (p.y < 0.0) {
        return u.background;
    }
    uint2 at = uint2(p);
    if (at.x >= u.grid.x || at.y >= u.grid.y) {
        return u.background;
    }
    uchar4 c = cells[at.y * u.grid.x + at.x];
    return c.a == 0 ? u.background : float4(c) / 255.0;
}

// One quad: a glyph from the mask atlas (mode 0) or the color atlas (mode 1), or a solid box
// (mode 2).
struct Quad {
    float2 position; // top left, px from the grid's top left
    float2 size;     // px
    float2 atlas;    // top left in its atlas, px
    uchar4 color;
    uint mode;
};

struct QuadOut {
    float4 position [[position]];
    float2 uv;
    float4 color;
    uint mode [[flat]];
};

vertex QuadOut quad_vertex(uint vid [[vertex_id]],
                           uint iid [[instance_id]],
                           constant Uniforms &u [[buffer(0)]],
                           constant Quad *quads [[buffer(1)]]) {
    Quad q = quads[iid];
    float2 corner = float2(vid & 1, vid >> 1);
    float2 px = q.position + corner * q.size;
    QuadOut out;
    out.position = float4(px / u.viewport * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    out.uv = q.atlas + corner * q.size;
    out.color = float4(q.color) / 255.0;
    out.mode = q.mode;
    return out;
}

fragment float4 quad_fragment(QuadOut in [[stage_in]],
                              texture2d<float> mask [[texture(0)]],
                              texture2d<float> color [[texture(1)]]) {
    constexpr sampler s(coord::pixel, filter::nearest, address::clamp_to_edge);
    if (in.mode == 1) {
        float4 c = color.sample(s, in.uv);
        return float4(c.rgb, c.a * in.color.a);
    }
    if (in.mode == 2) {
        return in.color;
    }
    return float4(in.color.rgb, in.color.a * mask.sample(s, in.uv).r);
}
