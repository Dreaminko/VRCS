#version 450

layout(set = 0, binding = 0) uniform sampler2D src_tex;

layout(push_constant) uniform CompositeParams {
    ivec2 src_offset;
    float opacity;
} pc;

layout(location = 0) out vec4 out_color;

vec3 srgb_to_linear(vec3 c) {
    bvec3 cutoff = lessThanEqual(c, vec3(0.04045));
    vec3 low = c / 12.92;
    vec3 high = pow((c + 0.055) / 1.055, vec3(2.4));
    return mix(high, low, cutoff);
}

void main() {
    ivec2 coord = ivec2(gl_FragCoord.xy) + pc.src_offset;
    vec4 s = texelFetch(src_tex, coord, 0) * pc.opacity;
    out_color = vec4(srgb_to_linear(s.rgb), s.a);
}
