// segi empat layar penuh dari SV_VertexID (triangle strip, 4 titik); uv (0,0) = kiri atas
VOut main(uint id : SV_VertexID) {
    VOut o;
    float2 p = float2(id & 1, (id >> 1) & 1);
    o.uv = float2(p.x, 1.0 - p.y);
    o.pos = float4(p * 2.0 - 1.0, 0.0, 1.0);
    return o;
}
