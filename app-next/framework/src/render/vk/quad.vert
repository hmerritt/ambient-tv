#version 450
layout(push_constant) uniform Params {
    vec4 rect;
    vec4 uv;
    vec4 tint;
    vec4 opacity;
    vec4 crop;
} p;
layout(location=0) out vec2 coord;
layout(location=1) out vec4 color;
void main() {
    vec2 q = vec2(gl_VertexIndex >> 1, gl_VertexIndex & 1);
    gl_Position = vec4(p.rect.xy + q * p.rect.zw, 0.0, 1.0);
    vec2 samplePos = p.uv.xy + q * p.uv.zw;
    if (p.opacity.z == 1.0) samplePos = vec2(samplePos.y, 1.0 - samplePos.x);
    if (p.opacity.z == 2.0) samplePos = 1.0 - samplePos;
    if (p.opacity.z == 3.0) samplePos = vec2(1.0 - samplePos.y, samplePos.x);
    coord = p.crop.xy + samplePos * p.crop.zw;
    color = vec4(p.tint.rgb, 1.0) * mix(p.opacity.x, p.opacity.y, q.y);
}
