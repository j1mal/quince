// The light that things carry (`moving_lights.rs`), over terrain's own. Needs
// `camera_ubo.glsl` and `lightmap.glsl`.
const float MOVING_LIGHT_REACH = 7.75;

// The lights, as bits, that reach a quad with a corner at `at`: no quad is
// longer than a block's diagonal, and a face is lit half a block before it.
uint moving_lights_near(vec3 at) {
    uint near = 0u;
    for (int i = 0; i < moving_count.x; i++) {
        vec3 away = moving_lights[i].xyz - at;
        const float FAR = MOVING_LIGHT_REACH + 2.3;
        if (dot(away, away) < FAR * FAR) near |= 1u << i;
    }
    return near;
}

// `color`, which is `tint` under `light` (block and sky, 0..240), with the
// lights `near` it. `at` is relative to the anchor, `normal` the
// face's, of any length and to either side. The light is that of the block
// before the face, as the mod's is.
vec3 add_moving_lights(vec3 color, vec3 tint, vec2 light, vec3 at, vec3 normal, uint near) {
    float side = dot(normal, at - camera_pos.xyz) > 0.0 ? -0.5 : 0.5;
    vec3 before = at + normalize(normal) * side;
    float most = 0.0;
    while (near != 0u) {
        int i = findLSB(near);
        near &= near - 1u;
        float reach = 1.0 - distance(moving_lights[i].xyz, before) / MOVING_LIGHT_REACH;
        most = max(most, reach * moving_lights[i].w * 16.0);
    }
    if (most <= light.x) return color;
    vec3 more = sample_lightmap(vec2(most, light.y)).rgb - sample_lightmap(light).rgb;
    return color + tint * max(more, vec3(0.0));
}
