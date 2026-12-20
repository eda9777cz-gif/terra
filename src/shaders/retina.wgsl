// Sítnice: lokální vybělení fotopigmentu čípků (L, M, S ~ r, g, b) podle Rushtona a Henryho (1968):
//   dp/dt = (I / I0)·(1 − p) / τ − p / τ,   I = jas (cd/m²) × plocha zornice (mm²) [trolandy]
// Mapa je v souřadnicích obrazu = sítnice (paobraz se pohybuje s pohledem).
@group(0) @binding(0) var<uniform> g: G;
@group(0) @binding(1) var hdr: texture_2d<f32>;
@group(0) @binding(2) var prev: texture_2d<f32>;
@group(0) @binding(3) var<storage, read> eye: array<f32, 4>;

const I0: f32 = 20000.0;  // poloviční vybělení čípků ~10^4,3 td
const TAU: f32 = 45.0;    // regenerace pigmentu pro viditelný paobraz (s)

@fragment
fn fs(in: VSOut) -> @location(0) vec4f {
  let dims = vec2f(textureDimensions(hdr));
  let rdims = vec2f(textureDimensions(prev));
  // maximum přes stopu texelu sítnice (sluneční disk má jen pár pixelů)
  var m = vec3f(0.0);
  for (var j = 0; j < 4; j++) {
    for (var i = 0; i < 4; i++) {
      let uv = in.uv + (vec2f(f32(i), f32(j)) - 1.5) / (rdims * 4.0);
      m = max(m, textureLoad(hdr, vec2i(clamp(uv, vec2f(0.0), vec2f(0.999)) * dims), 0).rgb);
    }
  }
  let d = eye[1];
  let area = PI * d * d * 0.25;
  let I = m * area / I0;
  let p0 = textureLoad(prev, vec2i(in.pos.xy), 0).rgb;
  // přesné řešení lineární rovnice na kroku dt (stabilní i při velkém I)
  let pss = I / (1.0 + I);
  let k = (1.0 + I) / TAU;
  var p = pss + (p0 - pss) * exp(-k * g.misc.x);
  if (fract(g.misc.z * 0.5) > 0.25) { p = pss; }
  // alfa: ustálené vybělení pro aktuální obraz (jas) – paobraz je jen rozdíl stavu proti němu
  let il = luminance(m) * area / I0;
  return vec4f(clamp(p, vec3f(0.0), vec3f(0.999)), il / (1.0 + il));
}
