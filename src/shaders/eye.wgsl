// Adaptace oka: průměrný log-jas (vážený ke středu pohledu) -> časová adaptace -> velikost zornice.
// eye[0] = adaptační jas (cd/m²), eye[1] = průměr zornice (mm).
@group(0) @binding(0) var<uniform> g: G;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var<storage, read_write> eye: array<f32, 4>;

var<workgroup> accS: array<f32, 256>;
var<workgroup> accW: array<f32, 256>;

@compute @workgroup_size(16, 16)
fn main(@builtin(local_invocation_index) li: u32, @builtin(local_invocation_id) lid: vec3u) {
  let dims = vec2f(textureDimensions(src));
  var s = 0.0;
  var w = 0.0;
  for (var j = 0u; j < 4u; j++) {
    for (var i = 0u; i < 4u; i++) {
      let uv = (vec2f(f32(lid.x * 4u + i), f32(lid.y * 4u + j)) + 0.5) / 64.0;
      let c = textureLoad(src, vec2i(uv * dims), 0).rgb;
      let L = max(luminance(c), 1e-6);
      let d = uv - 0.5;
      let wt = exp(-dot(d, d) * 6.0);
      s += wt * log(L);
      w += wt;
    }
  }
  accS[li] = s;
  accW[li] = w;
  workgroupBarrier();
  var stride = 128u;
  loop {
    if (li < stride) {
      accS[li] += accS[li + stride];
      accW[li] += accW[li + stride];
    }
    workgroupBarrier();
    if (stride == 1u) { break; }
    stride = stride / 2u;
  }
  if (li == 0u) {
    let tgt = exp(accS[0] / accW[0]);
    var la = eye[0];
    if (la <= 0.0 || fract(g.misc.z * 0.5) > 0.25) { la = tgt; }
    // na světlo se oko adaptuje rychle (~0.4 s), do tmy pomalu (F0: zkrácená pigmentová fáze)
    var tau = 0.4;
    if (tgt < la) { tau = 2.5 + 6.0 * smoothstep(1.0, 0.001, tgt); }
    let k = 1.0 - exp(-g.misc.x / tau);
    la = exp(mix(log(la), log(tgt), k));
    eye[0] = la;
    // zornice: Moon & Spencer (1944), 2..8 mm
    eye[1] = 4.9 - 3.0 * tanh(0.4 * log(la) / log(10.0));
  }
}
