// The camera's `light_mode` (`camera_block.w`): 0 vanilla's in the world, 1 the
// nether, 2 an entity in a GUI box, 3 a pack's that is as on blocks
// (`entity_light.rs`), 4 a GUI entity that a mod draws mirrored, by which 1.20.1
// turns its normals around: it is lit from below.

// Vanilla `include/light.glsl` under `Lighting.Entry.LEVEL`: two world-space
// lights, the second flipped below the horizon in the nether. Mode 3's, with
// `mix_light`'s own half, give 0.6 to the east and west and 0.8 to the north
// and south.
vec2 level_light(vec3 normal, int light_mode) {
    if (light_mode == 3) {
        vec3 light = normalize(vec3(0.2, 0.7777778, -0.6));
        return vec2(dot(light, normal), dot(light * vec3(-1.0, 1.0, -1.0), normal));
    }
    vec3 light0 = normalize(vec3(0.2, 1.0, -0.7));
    vec3 light1 = normalize(vec3(-0.2, light_mode == 1 ? -1.0 : 1.0, 0.7));
    return vec2(dot(light0, normal), dot(light1, normal));
}

// `Lighting.Entry.ENTITY_IN_UI`: two GUI view-space lights (y down, z toward
// the viewer) for an entity drawn in a GUI box.
vec2 entity_in_ui_light(vec3 normal, int light_mode) {
    if (light_mode == 4) normal = -normal;
    vec3 light0 = normalize(vec3(0.2, -1.0, 1.0));
    vec3 light1 = normalize(vec3(-0.2, -1.0, 0.0));
    return vec2(dot(light0, normal), dot(light1, normal));
}

// `minecraft_mix_light_separate`'s factor.
float mix_light(vec2 light, int light_mode) {
    vec2 value = max(vec2(0.0), light);
    float power = light_mode == 3 ? 0.5 : 0.6;
    return min(1.0, (value.x + value.y) * power + (1.0 - power));
}

// `entity.vsh`'s PER_FACE_LIGHTING pair, the front face's factor then the
// back's. An entity in a GUI box is posed in its view space, which looks down
// -z.
vec2 face_diffuse(vec3 world_normal, int light_mode) {
    vec2 light = light_mode == 2 || light_mode == 4
        ? entity_in_ui_light(world_normal, light_mode)
        : level_light(world_normal, light_mode);
    return vec2(mix_light(light, light_mode), mix_light(-light, light_mode));
}

// The factor of the face seen from `rel` (camera to vertex), for a model-space
// `normal` that is its face's. Vanilla's EMISSIVE layers (a negative light
// lane, see `light_lane_color`) take none, nor do its NO_CARDINAL_LIGHTING ones.
float entity_diffuse(float lane, mat4 model, vec3 normal, vec3 rel, int light_mode) {
    if (lane < 0.0 || lane >= NO_CARDINAL_LIGHTING) return 1.0;
    vec3 world_normal = normalize(transpose(inverse(mat3(model))) * normal);
    vec2 faces = face_diffuse(world_normal, light_mode);
    bool front = light_mode == 2 || light_mode == 4 ? world_normal.z >= 0.0 : dot(world_normal, rel) <= 0.0;
    return front ? faces.x : faces.y;
}
