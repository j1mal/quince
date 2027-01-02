#version 450

// Solid (opaque) terrain pass. Unlike chunk.frag this has no `discard`, so the
// driver keeps early-Z. Only fully opaque sprites are routed here.
layout(early_fragment_tests) in;

#include "fog.glsl"
#include "atlas_sprite.glsl"
#include "camera_ubo.glsl"
#include "lightmap.glsl"
#include "moving_lights.glsl"

layout(location = 0) in vec2 v_sprite_uv;
layout(location = 1) in vec3 v_color;
layout(location = 3) in float v_visibility;
layout(location = 4) in vec3 v_fog_color;
layout(location = 5) in float v_fog;
layout(location = 6) flat in uint v_sprite;
layout(location = 8) in vec3 v_tint;
layout(location = 9) in vec2 v_light;
layout(location = 10) in vec3 v_at;
layout(location = 11) flat in uint v_moving;

layout(location = 0) out vec4 out_color;

void main() {
    vec4 color = sample_atlas_sprite(v_sprite_uv, v_sprite);
    vec3 normal = cross(dFdx(v_at), dFdy(v_at));
    vec3 light_color = v_moving == 0u
        ? v_color
        : add_moving_lights(v_color, v_tint, v_light, v_at, normal, v_moving);
    vec3 shaded =
        shade_chunk_surface(color.rgb, light_color, v_visibility, v_fog_color, v_fog);
    out_color = vec4(shaded, 1.0);
}
