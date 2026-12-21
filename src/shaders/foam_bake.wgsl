// Pečená krajka pěny (spouští se jednou při startu, vše dlaždicové). Převzato z projektu Swash
// (github.com/Zicore/swash, src/render/foam/foamBake.wgsl, Zicore, licence MIT), jen vrstva „lace“:
//   seed -> relax (n×)   disky různých velikostí se poskládají jako bubliny na vodě
//   raster_lace          síť otvorů, mezi nimiž přežívá hustá pěna
//   histogram -> cumulate  libovolné pole -> pořadí, takže „práh“ znamená „podíl plochy“
//   rank_lace            totéž pro krajku, zostřené ve směru náběhu
//   finish_lace          G (gaussovské pořadí), gradient G na metr, G²
//   mip                  průměr 2×2

struct FoamBake {
  grid: u32, size: u32, salt: u32, tile: f32,
  rMin: f32, rMax: f32, rPow: f32, keep: f32,
  contact: f32, attract: f32, reach: f32, roam: f32,
  cluster: f32, clusterFreq: f32, smoothing: f32, solidOnly: f32,
};

@group(0) @binding(0) var<uniform> P: FoamBake;
@group(0) @binding(1) var<storage, read> discsIn: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> discsOut: array<vec4f>;
@group(0) @binding(3) var raw: texture_2d<f32>;
@group(0) @binding(4) var rawOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(5) var<storage, read_write> bins: array<atomic<u32>>;
@group(0) @binding(6) var<storage, read_write> cdfOut: array<f32>;
@group(0) @binding(7) var<storage, read> cdf: array<f32>;
@group(0) @binding(8) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(9) var mipSrc: texture_2d<f32>;

const foam_BINS: u32 = 4096u;
/** How far thick foam runs ahead of thin foam, metres per unit of G. */
const foam_SKEW: f32 = 0.020;

// ------------------------------------------------------------------ random

fn foam_pcg(v: vec3u) -> vec3u {
  var x = v * 1664525u + 1013904223u;
  x.x += x.y * x.z; x.y += x.z * x.x; x.z += x.x * x.y;
  x ^= x >> vec3u(16u);
  x.x += x.y * x.z; x.y += x.z * x.x; x.z += x.x * x.y;
  return x;
}

fn foam_rand3(c: vec2u, key: u32) -> vec3f {
  return vec3f(foam_pcg(vec3u(c, key + P.salt * 7919u)) >> vec3u(8u)) / 16777216.0;
}

/** Gradient noise with an integer period, about -1..1. */
fn foam_noise(p: vec2f, period: u32, key: u32) -> f32 {
  let c = floor(p);
  let f = p - c;
  let w = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
  var s = 0.0;
  for (var k = 0u; k < 4u; k++) {
    let o = vec2u(k & 1u, k >> 1u);
    let cell = vec2u((vec2i(c) + vec2i(o) + vec2i(i32(period) * 64)) % vec2i(i32(period)));
    let a = foam_rand3(cell, key).x * 6.2831853;
    let g = dot(vec2f(cos(a), sin(a)), f - vec2f(o));
    let u = mix(1.0 - w, w, vec2f(o));
    s += g * u.x * u.y;
  }
  return s * 1.55;
}

// ------------------------------------------------------------------ packing
// One disc per grid cell: xy = centre in cells, z = radius in cells (0 = empty), w = random.

fn foam_index(c: vec2i) -> u32 {
  let g = i32(P.grid);
  let w = ((c % vec2i(g)) + vec2i(g)) % vec2i(g);
  return u32(w.y * g + w.x);
}

/** Shift that brings a disc fetched through the wrapped index next to the unwrapped cell c. */
fn foam_shift(c: vec2i) -> vec2f {
  let g = f32(P.grid);
  return floor(vec2f(c) / g) * g;
}

@compute @workgroup_size(8, 8) fn seed(@builtin(global_invocation_id) id: vec3u) {
  if (any(id.xy >= vec2u(P.grid))) { return; }
  let a = foam_rand3(id.xy, 11u);
  let b = foam_rand3(id.xy, 23u);
  // Clustered survival: neighbours in a lucky area tend to live together.
  let cl = 0.5 + 0.5 * foam_noise((vec2f(id.xy) + 0.5) * P.clusterFreq / f32(P.grid), u32(P.clusterFreq), 5u);
  let alive = b.x < P.keep * mix(1.0, 2.0 * cl * cl * 1.6, P.cluster);
  let r = P.rMin + (P.rMax - P.rMin) * pow(a.z, P.rPow);
  discsOut[id.y * P.grid + id.x] = vec4f(vec2f(id.xy) + 0.5 + (a.xy - 0.5) * 0.95, select(0.0, r, alive), b.y);
}

@compute @workgroup_size(8, 8) fn relax(@builtin(global_invocation_id) id: vec3u) {
  if (any(id.xy >= vec2u(P.grid))) { return; }
  let i = id.y * P.grid + id.x;
  let me = discsIn[i];
  if (me.z <= 0.0) { discsOut[i] = me; return; }
  var push = vec2f(0.0);
  for (var y = -3; y <= 3; y++) {
    for (var x = -3; x <= 3; x++) {
      if (x == 0 && y == 0) { continue; }
      let c = vec2i(id.xy) + vec2i(x, y);
      let o = discsIn[foam_index(c)];
      if (o.z <= 0.0) { continue; }
      let d = me.xy - (o.xy + foam_shift(c));
      let l = max(length(d), 1e-4);
      let touch = (me.z + o.z) * P.contact;
      let share = o.z * o.z / (me.z * me.z + o.z * o.z);
      if (l < touch) {
        push += d / l * (touch - l) * share;
      } else if (l < touch + P.reach) {
        push -= d / l * P.attract * min(l - touch, 0.15) * share;
      }
    }
  }
  let home = vec2f(id.xy) + 0.5;
  let p = me.xy + clamp(push * 0.55, vec2f(-0.25), vec2f(0.25));
  discsOut[i] = vec4f(home + clamp(p - home, vec2f(-P.roam), vec2f(P.roam)), me.zw);
}

/** Removes the last overlaps: of two discs that still touch too much, the smaller one gives way. */
@compute @workgroup_size(8, 8) fn separate(@builtin(global_invocation_id) id: vec3u) {
  if (any(id.xy >= vec2u(P.grid))) { return; }
  let i = id.y * P.grid + id.x;
  var me = discsIn[i];
  if (me.z > 0.0) {
    for (var y = -3; y <= 3; y++) {
      for (var x = -3; x <= 3; x++) {
        let c = vec2i(id.xy) + vec2i(x, y);
        let k = foam_index(c);
        let o = discsIn[k];
        if (o.z <= 0.0 || k == i || o.z < discsIn[i].z || (o.z == discsIn[i].z && k < i)) { continue; }
        me.z = min(me.z, length(me.xy - o.xy - foam_shift(c)) * 0.985 - o.z);
      }
    }
    if (me.z < P.rMin * 0.7) { me.z = 0.0; }
  }
  discsOut[i] = me;
}

// ------------------------------------------------------------------ lace
// Foam on moving water opens round holes of very different size. What is left between them
// is the lace. The raw field is the smooth distance to the nearest holes: largest in the
// knots where three holes meet (they survive longest), lowest in the middle of big holes.

@compute @workgroup_size(8, 8) fn raster_lace(@builtin(global_invocation_id) id: vec3u) {
  let g = f32(P.grid);
  let uv = (vec2f(id.xy) + 0.5) / f32(P.size);
  var p = uv * g;
  // Turbulence bends the outlines. Frequencies are whole numbers per tile to stay tileable.
  let f0 = round(g * 0.42); let f1 = round(g * 0.95); let f2 = round(g * 2.3);
  p += vec2f(foam_noise(uv * f0, u32(f0), 41u), foam_noise(uv * f0, u32(f0), 43u)) * 0.46;
  p += vec2f(foam_noise(uv * f1, u32(f1), 47u), foam_noise(uv * f1, u32(f1), 53u)) * 0.24;
  p += vec2f(foam_noise(uv * f2, u32(f2), 59u), foam_noise(uv * f2, u32(f2), 61u)) * 0.07;
  let cell = vec2i(floor(p));
  let sharp = P.smoothing;
  var acc = 0.0;
  for (var y = -3; y <= 3; y++) {
    for (var x = -3; x <= 3; x++) {
      let c = cell + vec2i(x, y);
      let k = foam_index(c);
      let o = discsIn[k];
      if (o.z <= 0.0) { continue; }
      let shape = foam_rand3(vec2u(k, 97u), 83u);
      var d = p - o.xy - foam_shift(c);
      // Elongated along a random direction.
      let a = shape.x * 3.14159265;
      let e = vec2f(cos(a), sin(a));
      d += e * dot(d, e) * (1.0 / (1.0 + 0.6 * shape.y) - 1.0);
      // Each hole is a soft bowl. Relative distance makes big holes open earlier; a weak hole
      // stays shallow and keeps a veil of bubbles long after its neighbours are clear.
      let s = (length(d) - o.z) / (0.55 + 0.45 * o.z);
      acc += exp(-select(s, s * mix(0.22, 1.0, smoothstep(0.30, 0.62, shape.z)), s < 0.0) * sharp);
    }
  }
  var v = -log(max(acc, 1e-12)) / sharp;
  // Slow change of the mesh: some areas keep a veil, others tear open.
  let s0 = round(g * 0.16); let s1 = round(g * 0.34);
  v += foam_noise(uv * s0, u32(s0), 67u) * 0.13 + foam_noise(uv * s1, u32(s1), 71u) * 0.12;
  // Knots and weak links along the threads.
  let l0 = round(g * 1.25); let l1 = round(g * 2.4);
  v += foam_noise(uv * l0, u32(l0), 101u) * 0.13 + foam_noise(uv * l1, u32(l1), 103u) * 0.075;
  // Ragged edges.
  let r0 = round(g * 4.6); let r1 = round(g * 9.7);
  v += foam_noise(uv * r0, u32(r0), 73u) * 0.040 + foam_noise(uv * r1, u32(r1), 79u) * 0.016;
  textureStore(rawOut, id.xy, vec4f(0.0, 0.0, 0.0, 0.5 - v * 0.22));
}

// ------------------------------------------------------------------ ranking

@compute @workgroup_size(8, 8) fn histogram(@builtin(global_invocation_id) id: vec3u) {
  if (any(id.xy >= vec2u(P.size))) { return; }
  let t = textureLoad(raw, id.xy, 0);
  if (P.solidOnly > 0.5 && t.x <= 0.0) { return; }
  atomicAdd(&bins[u32(clamp(t.w, 0.0, 0.99999) * f32(foam_BINS))], 1u);
}

@compute @workgroup_size(1) fn cumulate() {
  var total = 0u;
  for (var i = 0u; i < foam_BINS; i++) { total += atomicLoad(&bins[i]); }
  var run = 0u;
  for (var i = 0u; i < foam_BINS; i++) {
    run += atomicLoad(&bins[i]);
    atomicStore(&bins[i], run);
  }
  // Average over neighbouring bins: counting noise in the curve would show up as contour lines in the relief.
  let w = 48;
  for (var i = 0; i <= i32(foam_BINS); i++) {
    var sum = 0.0;
    for (var k = -w; k <= w; k++) {
      let j = i + k - 1;
      sum += select(f32(atomicLoad(&bins[clamp(j, 0, i32(foam_BINS) - 1)])), 0.0, j < 0);
    }
    cdfOut[i] = sum / f32(2 * w + 1) / f32(max(total, 1u));
  }
}

fn foam_rank(v: f32) -> f32 {
  let x = clamp(v, 0.0, 0.99999) * f32(foam_BINS);
  let i = u32(x);
  return mix(cdf[i], cdf[i + 1u], x - f32(i));
}

/** Inverse normal distribution (Acklam style rational fit, enough for a texture). */
fn foam_probit(u: f32) -> f32 {
  let p = clamp(u, 0.0005, 0.9995);
  let q = min(p, 1.0 - p);
  let t = sqrt(-2.0 * log(q));
  let z = t - (2.515517 + 0.802853 * t + 0.010328 * t * t) / (1.0 + 1.432788 * t + 0.189269 * t * t + 0.001308 * t * t * t);
  return select(z, -z, p < 0.5);
}

fn foam_lace_rank(p: vec2f) -> f32 {
  let n = vec2i(i32(P.size));
  let c = vec2i(floor(p));
  let a = textureLoad(raw, (c + n) % n, 0).w;
  let b = textureLoad(raw, (c + vec2i(0, 1) + n) % n, 0).w;
  return foam_probit(foam_rank(mix(a, b, fract(p.y))));
}

/**
 * Gaussian rank of the lace field, steepened towards the beach (+z) the way a wave steepens: thick
 * foam is pushed ahead. Ridges get a crisp leading edge and fade into a veil behind it.
 */
@compute @workgroup_size(8, 8) fn rank_lace(@builtin(global_invocation_id) id: vec3u) {
  let p = vec2f(id.xy);
  let reach = foam_SKEW * f32(P.size) / P.tile;
  var G = foam_lace_rank(p);
  // Low G = thick foam = carried farther. Damped fixed point of G = field(y + reach * G).
  for (var k = 0; k < 6; k++) { G = mix(G, foam_lace_rank(vec2f(p.x, p.y + reach * clamp(G, -2.5, 2.5))), 0.7); }
  textureStore(rawOut, id.xy, vec4f(G));
}

fn foam_lace_at(c: vec2i) -> f32 {
  let n = vec2i(i32(P.size));
  return textureLoad(raw, (c + n) % n, 0).x;
}

/** dst = gaussian rank G (mean 0, deviation 1), gradient of G per metre, G squared. */
@compute @workgroup_size(8, 8) fn finish_lace(@builtin(global_invocation_id) id: vec3u) {
  let c = vec2i(id.xy);
  let k = f32(P.size) / P.tile;
  var mean = 0.0;
  for (var j = -1; j <= 1; j++) {
    for (var i = -1; i <= 1; i++) { mean += foam_lace_at(c + vec2i(i, j)) * f32((2 - abs(i)) * (2 - abs(j))) / 16.0; }
  }
  // The gradient comes from a wider window (gaussian, about 1.5 cm): mounds are smooth although their outline is ragged.
  var g = vec2f(0.0);
  let spread = 0.015 * k / 2.0;
  let step = max(1, i32(round(spread * 0.5)));
  var norm = 0.0;
  for (var j = -5; j <= 5; j++) {
    for (var i = -5; i <= 5; i++) {
      let d = vec2f(f32(i), f32(j)) * f32(step);
      let w = exp(-0.5 * dot(d, d) / (spread * spread));
      g += foam_lace_at(c + vec2i(i, j) * step) * d * w;
      norm += 0.5 * dot(d, d) * w;
    }
  }
  textureStore(dst, id.xy, vec4f(mean, g / norm * k, mean * mean));
}

@compute @workgroup_size(8, 8) fn mip(@builtin(global_invocation_id) id: vec3u) {
  let c = vec2i(id.xy) * 2;
  var s = vec4f(0.0);
  for (var k = 0; k < 4; k++) { s += textureLoad(mipSrc, c + vec2i(k & 1, k >> 1), 0); }
  textureStore(dst, id.xy, s * 0.25);
}

