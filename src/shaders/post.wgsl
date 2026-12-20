// Výstup „oka“: rozptyl v oku (glare), mezopické/skotopické vidění, expozice dle adaptace, tonemapping.
@group(0) @binding(0) var<uniform> g: G;
@group(0) @binding(1) var hist: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var<storage, read> eye: array<f32, 4>;

fn aces(x: vec3f) -> vec3f {
  let a = 2.51;
  let b = 0.03;
  let c = 2.43;
  let d = 0.59;
  let e = 0.14;
  return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3f(0.0), vec3f(1.0));
}

@fragment
fn fs(in: VSOut) -> @location(0) vec4f {
  let La = max(eye[0], 1e-5);
  let pupil = eye[1];
  var c = textureSampleLevel(hist, samp, in.uv, 0.0).rgb;

  // glare: rozptyl světla velmi jasných zdrojů v oku (zjednodušený kruhový kernel; F1: FFT model Ritschel 2009)
  var glare = vec3f(0.0);
  let aspect = g.cam_fwd.w;
  for (var i = 0; i < 16; i++) {
    let a = f32(i) * 2.39996;
    let r = 0.004 + 0.05 * sqrt(f32(i) / 16.0);
    let o = vec2f(cos(a) / aspect, sin(a)) * r;
    let s = textureSampleLevel(hist, samp, in.uv + o, 0.0).rgb;
    glare += max(s - vec3f(La * 40.0), vec3f(0.0)) / (1.0 + r * 120.0);
  }
  c += glare * 0.012 * (pupil / 4.0);

  // skotopické vidění (tyčinky): jas dle Larson et al., modrý posun a ztráta barev
  let X = dot(c, vec3f(0.4124, 0.3576, 0.1805));
  let Y = dot(c, vec3f(0.2126, 0.7152, 0.0722));
  let Z = dot(c, vec3f(0.0193, 0.1192, 0.9505));
  let Ys = max(0.36169 * Z + 1.18214 * Y - 0.80498 * X, 0.0);
  let photopic = smoothstep(-2.6, 0.3, log(La) / log(10.0));
  c = mix(vec3f(0.60, 0.74, 1.0) * Ys * 0.9, c, photopic);

  // expozice podle adaptačního stavu (klíč roste s jasem: noc zůstane tmavá jako ve skutečnosti)
  let key = 0.2 * (1.03 - 2.0 / (2.0 + log(La + 1.0) / log(10.0))) / 0.66;
  var x = c * (key / La);
  var o = aces(x);

  // jemná vinětace a zaměřovací bod
  let d = in.uv - 0.5;
  o *= 1.0 - dot(d, d) * 0.25;
  let pc = (in.uv - 0.5) * vec2f(aspect, 1.0);
  if (length(pc) < 0.0022) { o = mix(o, vec3f(0.95), 0.8); }
  return vec4f(o, 1.0);
}
