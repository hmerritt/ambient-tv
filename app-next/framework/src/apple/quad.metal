#include <metal_stdlib>
using namespace metal;

struct Quad { float4 bounds, crop, tint, fade; };
struct Vertex { float4 position [[position]]; float2 uv; float4 color; };

vertex Vertex scene_vertex(uint index [[vertex_id]], constant Quad &q [[buffer(0)]]) {
    float2 p = float2(index & 1, index >> 1);
    float2 xy = q.bounds.xy + p * q.bounds.zw;
    Vertex v;
    v.position = float4(xy * float2(2,-2) + float2(-1,1), 0, 1);
    v.uv = q.crop.xy + p * q.crop.zw;
    v.color = q.tint * mix(q.fade.x, q.fade.y, p.y);
    return v;
}

fragment float4 scene_fragment(Vertex v [[stage_in]], texture2d<float> image [[texture(0)]]) {
    constexpr sampler linearSampler(filter::linear, address::clamp_to_edge);
    return image.sample(linearSampler, v.uv) * v.color;
}
