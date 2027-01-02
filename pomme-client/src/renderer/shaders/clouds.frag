#version 450

layout(push_constant) uniform Push {
    vec4 tint;
    vec4 offset;
    vec4 fade; // start, end, the fog's share of the colour, 1 if it eases
} pc;

layout(location = 0) in vec4 v_color;
layout(location = 1) in float v_dist;
layout(location = 2) flat in vec3 v_fog;

layout(location = 0) out vec4 out_color;


void main() {
    // Fade cloud alpha to zero by the fade's end, so the
    // field melts into the sky (vanilla `1 - linear_fog_value(dist, 0, FogCloudsEnd)`).
    float fog = clamp((v_dist - pc.fade.x) / (pc.fade.y - pc.fade.x), 0.0, 1.0);
    if (pc.fade.w > 0.5) fog = fog * fog * (3.0 - 2.0 * fog);
    float a = pc.tint.a * (1.0 - fog);
    if (a < 0.01) discard;
    out_color = vec4(mix(v_color.rgb * pc.tint.rgb, v_fog, pc.fade.z), a);
}
