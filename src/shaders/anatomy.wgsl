// Vnitřní stavba rostlin – objemový materiál pro řezy (GPU verze `src/eco/anatomy.rs`).
// Samostatný modul: připojí se ke scene.wgsl, až bude kácení a štípání (F1).
// Parametry druhu se předávají jako pole vec4 (viz komentáře u struktur), jednotky m, mm, kg/m³.

// Dvouděložný kmen:
//  a = (bark_outer_mm, bark_inner_mm, sapwood_frac, ring_width_mm)
//  b = (ring_contrast, ring_irregularity, rays_per_mm, vessels_per_mm2)
//  c = (vessel_diam_um, knots_per_m, 0, 0)
//  bark, inner, sap, heart = barvy (rgb, w nevyužito)
struct Dicot {
  a: vec4f,
  b: vec4f,
  c: vec4f,
  bark: vec4f,
  inner: vec4f,
  sap: vec4f,
  heart: vec4f,
}

// Jednoděložný kmen (palma):
//  a = (bundles_core_per_cm2, bundles_periphery_per_cm2, bundle_diam_mm, cortex_mm)
//  b = (dermal_frac, density_core, density_periphery, 0)
struct Monocot {
  a: vec4f,
  b: vec4f,
  fiber: vec4f,
  paren: vec4f,
}

// Plod: až 6 vrstev, layer[i] = (tloušťka_mm, vláknitá 0/1, hustota, 0), color[i] = rgb
//  dims = (délka_m, průměr_m, cavity_frac, počet vrstev)
struct Fruit {
  dims: vec4f,
  layer: array<vec4f, 6>,
  color: array<vec4f, 6>,
  cavity: vec4f,
}

const TAU_A: f32 = 6.28318530718;

fn ahash(p: vec3f) -> f32 {
  var q = fract(p * vec3f(0.1031, 0.1030, 0.0973));
  q += dot(q, q.yxz + 33.33);
  return fract((q.x + q.y) * q.z);
}

fn anoise2(p: vec2f, s: f32) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  let a = ahash(vec3f(i, s));
  let b = ahash(vec3f(i + vec2f(1.0, 0.0), s));
  let c = ahash(vec3f(i + vec2f(0.0, 1.0), s));
  let d = ahash(vec3f(i + vec2f(1.0, 1.0), s));
  return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// periodický šum po obvodu
fn anoiseAng(a: f32, freq: f32, s: f32) -> f32 {
  let t = a / TAU_A * freq;
  let i = floor(t);
  let f = t - i;
  let u = f * f * (3.0 - 2.0 * f);
  let i0 = i - freq * floor(i / freq);
  let i1 = (i0 + 1.0) - freq * floor((i0 + 1.0) / freq);
  return mix(ahash(vec3f(i0, 0.0, s)), ahash(vec3f(i1, 0.0, s)), u);
}

// Výsledek: rgb = lineární barva, a = hustota (kg/m³) nebo -1 mimo kmen.
fn anatomyDicot(p: vec3f, radius: f32, P: Dicot, seed: f32) -> vec4f {
  let r = length(p.xz);
  if (r > radius) { return vec4f(0.0, 0.0, 0.0, -1.0); }
  let ang = atan2(p.z, p.x);
  let crack = anoiseAng(ang, 37.0, seed + 11.0) * 0.6 + anoiseAng(ang, 113.0, seed + 12.0) * 0.4;
  let bo = P.a.x * 0.001 * (0.35 + 0.9 * crack);
  let bi = P.a.y * 0.001;
  let rw = max(radius - P.a.x * 0.001 - bi, radius * 0.3);
  if (r > radius - bo) {
    return vec4f(P.bark.rgb * (0.75 + 0.35 * anoise2(vec2f(ang * 40.0, p.y * 60.0), seed + 13.0)), 450.0);
  }
  if (r > rw + 0.0006) { return vec4f(P.inner.rgb, 500.0); }
  if (r > rw) { return vec4f(0.75, 0.78, 0.55, 350.0); }
  if (r < 0.0025) { return vec4f(P.heart.rgb * 0.6, 300.0); }
  let irr = P.b.y;
  let wob = 1.0 + irr * 0.1 * (anoiseAng(ang, 5.0, seed + 21.0) - 0.5) + irr * 0.04 * (anoiseAng(ang, 17.0, seed + 22.0) - 0.5);
  let rr = r * wob * 1000.0;
  let ring = rr / P.a.w;
  let ri = floor(ring);
  let wv = 0.7 + 0.6 * ahash(vec3f(ri, 3.0, seed + 23.0)) * irr + (1.0 - irr) * 0.3;
  let phase = min((ring - ri) / max(wv, 0.3), 1.0);
  let late = smoothstep(0.72, 0.98, phase);
  let edge = rw * (1.0 - P.a.z) * (1.0 + 0.06 * (anoiseAng(ang, 7.0, seed + 31.0) - 0.5));
  var col = mix(P.heart.rgb, P.sap.rgb, smoothstep(edge - 0.004, edge + 0.004, r));
  col *= 1.0 - P.b.x * 0.45 * late;
  let rc = r * 1000.0 * ang * max(P.b.z, 0.1) * 0.25;
  if (fract(rc) < 0.18 && ahash(vec3f(floor(rc), floor(rr / 3.0), seed + 41.0)) > 0.35) { col *= 1.12; }
  if (P.b.w > 0.0) {
    let cell = 1.0 / sqrt(P.b.w);
    let uv = vec2f(r * 1000.0, ang * r * 1000.0) / cell;
    let iu = floor(uv);
    let j = vec2f(ahash(vec3f(iu, seed + 51.0)), ahash(vec3f(iu, seed + 52.0)));
    if (length((uv - iu - j) * cell) < P.c.x / 2000.0) { col *= 0.55; }
  }
  return vec4f(col, select(0.92, 1.0, r < edge));
}

fn anatomyMonocot(p: vec3f, radius: f32, heightFrac: f32, P: Monocot, seed: f32) -> vec4f {
  let r = length(p.xz);
  if (r > radius) { return vec4f(0.0, 0.0, 0.0, -1.0); }
  let cortex = P.a.w * 0.001;
  let ang = atan2(p.z, p.x);
  if (r > radius - cortex) {
    return vec4f(mix(P.fiber.rgb, P.paren.rgb, 0.25) * (0.8 + 0.3 * anoise2(vec2f(ang * 60.0, p.y * 30.0), seed + 61.0)), P.b.z);
  }
  let t = clamp(r / (radius - cortex), 0.0, 1.0);
  let base = 1.0 + 0.6 * (1.0 - heightFrac);
  let dermal = smoothstep(1.0 - P.b.x - 0.05, 1.0 - P.b.x + 0.05, t);
  let rho = (P.a.x + (P.a.y - P.a.x) * (t * t * 0.6 + dermal * 0.4)) * base;
  let dens = P.b.y + (P.b.z - P.b.y) * (t * t * 0.5 + dermal * 0.5) * (0.55 + 0.45 * base / 1.6);
  let cell = 10.0 / sqrt(P.a.y * 1.6) * 0.98;
  let pm = p.xz * 1000.0;
  let g = floor(pm / cell);
  let prob = min(rho * (cell / 10.0) * (cell / 10.0), 1.0);
  let br = P.a.z * 0.5 * (0.8 + 0.4 * t);
  var col = P.paren.rgb * (1.0 - 0.25 * t * t);
  for (var oz = -1; oz <= 1; oz++) {
    for (var ox = -1; ox <= 1; ox++) {
      let c = g + vec2f(f32(ox), f32(oz));
      if (ahash(vec3f(c, seed + 71.0)) > prob) { continue; }
      let pc = (c + vec2f(ahash(vec3f(c, seed + 72.0)), ahash(vec3f(c, seed + 73.0)))) * cell;
      let d = length(pm - pc);
      if (d < br) {
        let outward = dot(pm - pc, normalize(pc + vec2f(1e-3))) / br;
        if (d < br * 0.45 && outward < 0.2) { col = mix(P.fiber.rgb, P.paren.rgb, 0.55); }
        else { col = P.fiber.rgb * (0.85 + 0.3 * t); }
      }
    }
  }
  return vec4f(col, dens);
}

fn anatomyFruit(p: vec3f, F: Fruit, maturity: f32, seed: f32) -> vec4f {
  let a = F.dims.y * 0.5;
  let b = F.dims.x * 0.5;
  let q = p / vec3f(a, b, a);
  let len = length(q);
  if (len > 1.0) { return vec4f(0.0, 0.0, 0.0, -1.0); }
  let depth = (1.0 - len) * max(a * (1.0 - abs(q.y)) + b * abs(q.y), min(a, b) * 0.7);
  let n = i32(F.dims.w);
  var acc = 0.0;
  for (var i = 0; i < 6; i++) {
    if (i >= n) { break; }
    var th = F.layer[i].x * 0.001;
    if (i == n - 1 && F.dims.z > 0.0) { th *= 0.25 + 0.75 * maturity; }
    if (F.layer[i].y > 0.5 && p.y < 0.0) { th *= 1.0 + 0.6 * (-p.y / b); }
    acc += th;
    if (depth < acc) {
      var col = F.color[i].rgb;
      if (F.layer[i].y > 0.5) {
        col = mix(vec3f(0.83, 0.75, 0.52), col, maturity);
        col *= 0.7 + 0.55 * anoise2(vec2f((p.x + 0.7 * p.z) * 1500.0, p.y * 40.0), seed + 81.0 + f32(i));
      }
      if (F.layer[i].z > 1200.0 && p.y > b * 0.45) {
        for (var k = 0; k < 3; k++) {
          let pa = f32(k) * TAU_A / 3.0 + 0.3;
          if (length(p.xz - vec2f(cos(pa), sin(pa)) * a * 0.35) < 0.006) { return vec4f(0.08, 0.05, 0.03, 600.0); }
        }
      }
      return vec4f(col, F.layer[i].z);
    }
  }
  if (F.dims.z > 0.0) { return vec4f(F.cavity.rgb, 1020.0); }
  return vec4f(F.color[max(n - 1, 0)].rgb, F.layer[max(n - 1, 0)].z);
}
