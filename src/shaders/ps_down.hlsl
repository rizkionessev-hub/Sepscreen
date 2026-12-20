// luma diperkecil 4x (rata-rata kotak 4x4 lewat 4 sampel bilinear)
Texture2D ty : register(t0);
float4 main(VOut i) : SV_Target {
    float2 texel = pb.zw;
    float s = ty.SampleLevel(smp, i.uv + float2(-1.0, -1.0) * texel, 0).r
            + ty.SampleLevel(smp, i.uv + float2(1.0, -1.0) * texel, 0).r
            + ty.SampleLevel(smp, i.uv + float2(-1.0, 1.0) * texel, 0).r
            + ty.SampleLevel(smp, i.uv + float2(1.0, 1.0) * texel, 0).r;
    return float4(s * 0.25, s * 0.25, s * 0.25, 1.0);
}
