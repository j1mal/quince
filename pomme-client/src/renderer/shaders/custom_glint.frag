#version 450

// `RenderType.armorEntityGlint` over `custom_geometry.vert`: the glint on
// recorded armour, whose corners have the texture coordinates of `armor_glint_uv`.

#include "armor_glint.glsl"

layout(set = 1, binding = 0) uniform texture2D glint_tex;
layout(set = 1, binding = 1) uniform sampler glint_sampler;

layout(location = 0) in vec2 v_uv;
layout(location = 2) in float v_fog;

layout(location = 0) out vec4 out_color;

void main() {
    vec3 color = texture(sampler2D(glint_tex, glint_sampler), v_uv).rgb;
    out_color = armor_glint(color, 1.0 - v_fog);
}
