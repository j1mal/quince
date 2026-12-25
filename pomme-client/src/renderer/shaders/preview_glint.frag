#version 450

// entity_glint.frag for the inventory's player.

#include "armor_glint.glsl"

layout(set = 1, binding = 0) uniform texture2D glint_tex;
layout(set = 1, binding = 1) uniform sampler glint_sampler;
layout(push_constant) uniform PreviewPush {
    vec4 tint;
    float alpha_cutoff;
} pc;

layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 out_color;

void main() {
    vec2 uv = armor_glint_uv(v_uv, pc.tint.xy);
    out_color = armor_glint(texture(sampler2D(glint_tex, glint_sampler), uv).rgb, 1.0);
}
