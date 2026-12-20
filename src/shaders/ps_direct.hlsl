// YUV (I420) -> RGB, BT.601 rentang terbatas. aa = supersampling (spiral emas) di dalam satu piksel layar
Texture2D ty : register(t0);
Texture2D tu : register(t1);
Texture2D tv : register(t2);
float3 rgb(float2 c) {
    float y = (ty.SampleLevel(smp, c, 0).r - 0.0625) * 1.1643836;
    float u = tu.SampleLevel(smp, c, 0).r - 0.5;
    float v = tv.SampleLevel(smp, c, 0).r - 0.5;
    return float3(y + 1.5960268 * v, y - 0.3917623 * u - 0.8129676 * v, y + 2.0172321 * u);
}
float4 main(VOut i) : SV_Target {
    int aa = (int)pa.y;
    float2 px = pa.zw;
    if (aa <= 1) {
        return float4(rgb(i.uv), 1.0);
    }
    float3 sum = float3(0.0, 0.0, 0.0);
    [loop] for (int k = 0; k < aa; k++) {
        float r = sqrt((float(k) + 0.5) / float(aa)) * 0.7;
        float ang = float(k) * 2.3999632;
        sum += rgb(i.uv + float2(cos(ang), sin(ang)) * r * px);
    }
    return float4(sum / float(aa), 1.0);
}
