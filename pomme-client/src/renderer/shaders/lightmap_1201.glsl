// 1.20.1's `LightTexture.updateLightTexture`, which packs are made for. The
// same constants carry its inputs, see `world/old_light.rs`.

vec3 brighten_1201(vec3 color, float gamma) {
    vec3 inverted = 1.0 - color;
    vec3 bright = 1.0 - inverted * inverted * inverted * inverted;
    return mix(mix(color, bright, gamma), vec3(0.75), 0.04);
}

vec3 lightmap_1201(float block_level, float sky_level) {
    float dimension_light = ambient_color.r;
    bool constant = ambient_color.g > 0.0;
    float sky = mix(dimension_light, 1.0, get_brightness(sky_level)) * sky_light_color.w;
    float block = mix(dimension_light, 1.0, get_brightness(block_level)) * block_light_tint.w;

    vec3 color = vec3(
        block,
        block * ((block * 0.6 + 0.4) * 0.6 + 0.4),
        block * (block * block * 0.6 + 0.4)
    );
    if (constant) {
        color = clamp(mix(color, vec3(0.99, 1.12, 1.0), 0.25), 0.0, 1.0);
    } else {
        color = mix(color + sky_light_color.rgb * sky, vec3(0.75), 0.04);
        color = mix(color, color * vec3(0.7, 0.6, 0.6), boss_overlay_world_darkening_factor);
    }
    float strongest = max(max(color.r, color.g), color.b);
    if (night_vision_color.w > 0.0 && strongest < 1.0) {
        color = mix(color, color / strongest, night_vision_color.w);
    }
    if (!constant) {
        color = clamp(color - vec3(darkness_scale), 0.0, 1.0);
    }
    return clamp(brighten_1201(color, ambient_color.w), 0.0, 1.0);
}
