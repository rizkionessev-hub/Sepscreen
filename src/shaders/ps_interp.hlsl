// frame di antara prev dan cur pada waktu t (0..1): geser kedua frame sepanjang gerak lalu campur
Texture2D py : register(t0);
Texture2D pu : register(t1);
Texture2D pv : register(t2);
Texture2D cy : register(t3);
Texture2D cu : register(t4);
Texture2D cv : register(t5);
Texture2D mot : register(t6);
static const int R = 10;
float3 conv(float y0, float u0, float v0) {
    float y = (y0 - 0.0625) * 1.1643836;
    float u = u0 - 0.5;
    float v = v0 - 0.5;
    return float3(y + 1.5960268 * v, y - 0.3917623 * u - 0.8129676 * v, y + 2.0172321 * u);
}
float3 prevc(float2 c) { return conv(py.SampleLevel(smp, c, 0).r, pu.SampleLevel(smp, c, 0).r, pv.SampleLevel(smp, c, 0).r); }
float3 curc(float2 c) { return conv(cy.SampleLevel(smp, c, 0).r, cu.SampleLevel(smp, c, 0).r, cv.SampleLevel(smp, c, 0).r); }
float3 shade(float2 c) {
    float t = pa.x;
    float2 ssize = pb.xy;
    float3 m = mot.SampleLevel(smp, c, 0).rgb;
    float2 v = ((m.xy * 2.0 - 1.0) * (float)R) * m.z / ssize;
    float3 a = prevc(c - t * v);
    float3 b = curc(c + (1.0 - t) * v);
    float3 mc = lerp(a, b, t);
    float3 nearest = (t < 0.5) ? prevc(c) : curc(c);
    float3 d = abs(a - b);
    float diff = max(d.r, max(d.g, d.b));
    return lerp(mc, nearest, smoothstep(0.12, 0.35, diff));
}
float4 main(VOut i) : SV_Target {
    int aa = (int)pa.y;
    float2 px = pa.zw;
    if (aa <= 1) {
        return float4(shade(i.uv), 1.0);
    }
    float3 sum = float3(0.0, 0.0, 0.0);
    [loop] for (int k = 0; k < aa; k++) {
        float r = sqrt((float(k) + 0.5) / float(aa)) * 0.7;
        float ang = float(k) * 2.3999632;
        sum += shade(i.uv + float2(cos(ang), sin(ang)) * r * px);
    }
    return float4(sum / float(aa), 1.0);
}
