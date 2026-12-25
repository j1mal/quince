// The enchantment glint's texture coordinates (vanilla
// `TextureTransform.setupGlintTexturing` with an item's scale of 8, turned by
// 10 degrees), and whether the copy shines at all: glint.rs's flag, and its
// offset after the copy's tints.
vec3 item_glint(vec2 uv) {
    if ((outline_color & 0x1000000u) == 0u) {
        return vec3(0.0);
    }
    uint at = item_tint_slice.x + item_tint_slice.y;
    vec2 offset = vec2(uintBitsToFloat(item_tints[at]), uintBitsToFloat(item_tints[at + 1u]));
    const float c = 0.98480775;
    const float s = 0.17364818;
    vec2 scaled = uv * 8.0;
    return vec3(vec2(c * scaled.x - s * scaled.y, s * scaled.x + c * scaled.y) + offset, 1.0);
}
