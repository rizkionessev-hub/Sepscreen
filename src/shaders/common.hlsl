// Dipakai bersama semua shader (digabung di sisi Rust sebelum dikompilasi)
SamplerState smp : register(s0);
cbuffer P : register(b0) {
    float4 pa; // (t, aa, px.x, px.y)
    float4 pb; // (ssize.x, ssize.y, texel.x, texel.y)
};
struct VOut {
    float4 pos : SV_Position;
    float2 uv : TEXCOORD0;
};
