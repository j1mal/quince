#version 450

// 1.20.1's `rendertype_eyes` over `custom_geometry.vert`: light that is added,
// whatever the texture's alpha, and that fog takes away.

layout(set = 1, binding = 0) uniform texture2D custom_tex;
layout(set = 1, binding = 1) uniform sampler custom_tex_sampler;

layout(location = 0) in vec2 v_uv;
layout(location = 1) in vec4 v_color;
layout(location = 2) in float v_fog;

layout(location = 0) out vec4 out_color;

void main() {
    vec4 color = texture(sampler2D(custom_tex, custom_tex_sampler), v_uv) * v_color;
    out_color = color * (1.0 - clamp(v_fog, 0.0, 1.0));
}
