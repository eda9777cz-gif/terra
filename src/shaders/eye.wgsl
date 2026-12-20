// Adaptace oka: průměrný log-jas (vážený ke středu pohledu) -> časová adaptace -> velikost zornice.
// eye[0] = adaptační jas (cd/m²), eye[1] = průměr zornice (mm), eye[2] = průměrné vybělení
// pigmentu čípků (Rushton-Henry), eye[3] = přivření víček při oslnění 0..1.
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
    let reset = la <= 0.0 || fract(g.misc.z * 0.5) > 0.25;
    if (reset) { la = tgt; }
    // nervová adaptace: na světlo rychle (~0,3 s), do tmy pomaleji; pod ~3 cd/m² nastupuje pomalá
    // fáze čípků (desítky s) a pod ~0,03 cd/m² tyčinek (minuty, zkráceno na desítky s kvůli hratelnosti)
    var tau = 0.3;
    if (tgt < la) {
      tau = 1.5 + 25.0 * smoothstep(3.0, 0.03, tgt) + 60.0 * smoothstep(0.03, 0.001, tgt);
    }
    let k = 1.0 - exp(-g.misc.x / tau);
    la = exp(mix(log(la), log(tgt), k));
    eye[0] = la;
    // zornice: Moon & Spencer (1944), 2..8 mm; svěrač reaguje ~0,5 s, rozšíření pomaleji (~3 s)
    let target_pupil = 4.9 - 3.0 * tanh(0.4 * log(la) / log(10.0));
    var pupil = eye[1];
    if (reset || pupil <= 0.0) { pupil = target_pupil; }
    let tp = select(3.0, 0.5, target_pupil < pupil);
    pupil += (target_pupil - pupil) * (1.0 - exp(-g.misc.x / tp));
    eye[1] = pupil;
    // průměrné vybělení (globální citlivost), stejný model jako mapa sítnice
    let I = tgt * 3.14159 * pupil * pupil * 0.25 / 20000.0;
    let pss = I / (1.0 + I);
    var p = eye[2];
    if (reset) { p = pss; }
    p = pss + (p - pss) * exp(-(1.0 + I) / 45.0 * g.misc.x);
    eye[2] = p;
    // přivření víček: oslnění sluncem v zorném poli vůči adaptaci
    let fwd = g.cam_fwd.xyz;
    let L = g.sun_dir.xyz;
    let cosA = dot(fwd, L);
    var sq = 0.0;
    if (cosA > 0.5 && L.y > 0.0) {
      let theta = max(degrees(acos(clamp(cosA, -1.0, 1.0))), 1.0);
      let E = luminance(g.sun_e.rgb) * (1.0 - 0.85 * g.sky_amb.w) * cosA;
      let veil = 10.0 * E / (theta * theta);
      sq = smoothstep(2.0, 40.0, veil / max(la, 1e-3));
    }
    var s0 = eye[3];
    if (reset) { s0 = sq; }
    eye[3] = s0 + (sq - s0) * (1.0 - exp(-g.misc.x / 0.25));
  }
}
