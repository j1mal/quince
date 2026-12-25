#version 450

// `RenderType.armorEntityGlint` over `entity.vert`: the glint sliding over
// worn armour. The tint holds the offset.

#include "armor_glint.glsl"

layout(set = 1, binding = 0) uniform texture2D glint_tex;
layout(set = 1, binding = 1) uniform sampler glint_sampler;

layout(location = 0) in vec2 v_tex_coords;
layout(location = 1) in vec4 v_tint;
layout(location = 2) in float v_fog;

layout(location = 0) out vec4 out_color;

void main() {
    vec2 uv = armor_glint_uv(v_tex_coords, v_tint.xy);
    out_color = armor_glint(texture(sampler2D(glint_tex, glint_sampler), uv).rgb, 1.0 - v_fog);
}
