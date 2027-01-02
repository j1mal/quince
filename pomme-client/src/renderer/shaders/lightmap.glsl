// Vanilla `include/sample_lightmap.glsl`: `uv` is (block, sky) light in
// 0..240, between texel centres so the bilinear sampler blends smooth light.
// Set 2 unless the includer picks another.
#ifndef LIGHTMAP_SET
#define LIGHTMAP_SET 2
#endif
layout(set = LIGHTMAP_SET, binding = 0) uniform texture2D lightmap_texture;
layout(set = LIGHTMAP_SET, binding = 1) uniform sampler lightmap_sampler;

vec4 sample_lightmap(vec2 uv) {
    return textureLod(
        sampler2D(lightmap_texture, lightmap_sampler),
        clamp(uv / 256.0 + 0.5 / 16.0, vec2(0.5 / 16.0), vec2(15.5 / 16.0)),
        0.0
    );
}

// A light lane (`LightLevels::lane`): block + sky * 256, each 0..240. A
// negative lane is one of vanilla's EMISSIVE layers, which skip the lightmap;
// one at or above `NO_CARDINAL_LIGHTING` (the Rust const's value) skips the
// per-face shading.
const float NO_CARDINAL_LIGHTING = 65536.0;

vec4 light_lane_color(float lane) {
    if (lane < 0.0) return vec4(1.0);
    lane = mod(lane, NO_CARDINAL_LIGHTING);
    return sample_lightmap(vec2(mod(lane, 256.0), floor(lane / 256.0)));
}

// `lane` with its block and sky light at least `least`'s, each 0..1: a quad's
// own light, which Forge's items keep by layer.
float least_light(float lane, vec2 least) {
    if (lane < 0.0) return lane;
    float own = mod(lane, NO_CARDINAL_LIGHTING);
    vec2 light = max(vec2(mod(own, 256.0), floor(own / 256.0)), round(least * 15.0) * 16.0);
    return lane - own + light.x + light.y * 256.0;
}

// Vanilla `terrain.vsh`'s `Color * sample_lightmap(Sampler2, UV2)` for a
// packed terrain vertex: block light in `light_tint.r`, sky light in the top
// byte of `uv`.
vec2 terrain_vertex_light(vec4 light_tint, uint uv) {
    return vec2(round(light_tint.r * 255.0), float(uv >> 24));
}

vec3 terrain_vertex_color(vec4 light_tint, uint uv) {
    return light_tint.gba * sample_lightmap(terrain_vertex_light(light_tint, uv)).rgb;
}
