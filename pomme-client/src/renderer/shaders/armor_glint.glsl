// `RenderStateShard.setupGlintTexturing(0.16)`: scaled, turned by 10 degrees,
// then moved.
vec2 armor_glint_uv(vec2 uv, vec2 offset) {
    uv *= 0.16;
    float s = sin(radians(10.0));
    float c = cos(radians(10.0));
    return vec2(c * uv.x - s * uv.y, s * uv.x + c * uv.y) + offset;
}

// Vanilla's glint shaders at the default strength, under
// `GLINT_TRANSPARENCY`: the source times itself, added to what is there.
vec4 armor_glint(vec3 color, float fade) {
    color *= 0.75 * fade;
    return vec4(color * color, 1.0);
}
