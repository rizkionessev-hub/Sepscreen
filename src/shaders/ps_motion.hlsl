// satu piksel = satu blok 8x8. Cari gerak v (prev -> cur, piksel tekstur kecil) yang paling cocok:
// prev(q - v/2) vs cur(q + v/2) pada 16 titik contoh di blok. Keluaran: (vx, vy, keyakinan) terkode 8-bit.
Texture2D sp : register(t0);
Texture2D sc : register(t1);
static const int R = 10;
float4 main(VOut i) : SV_Target {
    float2 ssize = pb.xy;
    float2 org = floor(i.pos.xy) * 8.0;
    float best = 1e9;
    float bsad = 0.0;
    float zsad = 0.0;
    float2 bv = float2(0.0, 0.0);
    [loop] for (int dy = -R; dy <= R; dy++) {
        [loop] for (int dx = -R; dx <= R; dx++) {
            float2 v = float2((float)dx, (float)dy);
            float sad = 0.0;
            [loop] for (int j = 0; j < 4; j++) {
                [loop] for (int k = 0; k < 4; k++) {
                    float2 q = org + float2(1.5 + 2.0 * (float)k, 1.5 + 2.0 * (float)j);
                    sad += abs(sp.SampleLevel(smp, (q - v * 0.5) / ssize, 0).r - sc.SampleLevel(smp, (q + v * 0.5) / ssize, 0).r);
                }
            }
            if (dx == 0 && dy == 0) { zsad = sad; }
            float cost = sad + 0.004 * length(v);
            if (cost < best) { best = cost; bv = v; bsad = sad; }
        }
    }
    if (bsad > zsad * 0.97) { bv = float2(0.0, 0.0); bsad = zsad; }
    float conf = clamp(1.0 - (bsad / 16.0) / 0.10, 0.0, 1.0);
    return float4((bv + (float)R) / (2.0 * (float)R), conf, 1.0);
}
