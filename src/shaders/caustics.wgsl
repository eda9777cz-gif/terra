// Kaustiky promítnutím hladiny na dno. Mřížka nad vodou se láme podél slunce a aditivně se rasterizuje;
// jas = poměr plochy hladiny k osvětlené ploše dna, takže se energie zachová a překřížené listy se sčítají.
// Mapa leží v rovině y = 0, zkosené podél středního lomeného paprsku: bod P na dně čte P.xz − shear·P.y.
// Převzato z projektu Swash (github.com/Zicore/swash, src/render/Caustics.ts; Zicore, licence MIT).

struct CU {
  sun: vec4f,    // xyz = směr ke slunci, w = čas
  win: vec4f,    // xy = absolutní buňka levého dolního rohu okna simulace, z = buňka (m), w = M
  map: vec4f,    // xy = střed mapy (m), z = rozměr mapy (m), w = texelů mapy
  shear: vec4f,  // xy = zkosení, z = mřížka (vrcholů na hranu), w = síla vlnek
};

@group(0) @binding(0) var<uniform> P: CU;
@group(0) @binding(1) var surfT: texture_2d<f32>;  // toroidní: x = hloubka
@group(0) @binding(2) var flowT: texture_2d<f32>;  // toroidní: w = hladina

fn mm() -> i32 { return i32(P.win.w); }
fn wrapi(c: i32, n: i32) -> i32 { return ((c % n) + n) % n; }
fn tor(c: vec2i) -> vec2i { return vec2i(wrapi(c.x, mm()), wrapi(c.y, mm())); }
// bilineárně v absolutních souřadnicích (m): (hladina, hloubka)
fn simAt(xz: vec2f) -> vec2f {
  let g = xz / P.win.z - 0.5;
  let b = floor(g);
  let f = g - b;
  let c = vec2i(b);
  var o = vec2f(0.0);
  for (var k = 0; k < 4; k++) {
    let q = c + vec2i(k & 1, k >> 1);
    let w = select(1.0 - f.x, f.x, (k & 1) == 1) * select(1.0 - f.y, f.y, (k >> 1) == 1);
    o += vec2f(textureLoad(flowT, tor(q), 0).w, textureLoad(surfT, tor(q), 0).x) * w;
  }
  return o;
}

// drobné vlnky větru (sklon), které simulace s buňkou 10 cm nerozliší: několik postupných vln
fn ripple(xz: vec2f, t: f32) -> vec2f {
  var s = vec2f(0.0);
  let dirs = array<vec2f, 4>(vec2f(0.8, 0.6), vec2f(0.95, -0.31), vec2f(0.45, 0.89), vec2f(-0.6, 0.8));
  let lens = array<f32, 4>(0.9, 0.55, 0.37, 0.26);
  for (var k = 0; k < 4; k++) {
    let kw = 6.2831853 / lens[k];
    let om = sqrt(9.81 * kw + 0.074 / 1025.0 * kw * kw * kw);
    let a = 0.012 * lens[k] / 0.9;
    let ph = dot(dirs[k], xz) * kw - om * t + f32(k) * 1.7;
    s += dirs[k] * (a * kw * cos(ph));
  }
  return s * P.shear.w;
}

struct V { @builtin(position) pos: vec4f, @location(0) src: vec2f, @location(1) keep: f32 }

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> V {
  let grid = u32(P.shear.z);
  let cell = vec2u((vi / 6u) % grid, (vi / 6u) / grid);
  var corner = array<vec2u, 6>(vec2u(0, 0), vec2u(0, 1), vec2u(1, 0), vec2u(1, 0), vec2u(0, 1), vec2u(1, 1));
  let gq = vec2f(cell + corner[vi % 6u]) / f32(grid) - 0.5;
  let xz = P.map.xy + gq * P.map.z;
  let e = P.win.z;
  let s = simAt(xz);
  let sx = (simAt(xz + vec2f(e, 0.0)).x - simAt(xz - vec2f(e, 0.0)).x) / (2.0 * e);
  let sz = (simAt(xz + vec2f(0.0, e)).x - simAt(xz - vec2f(0.0, e)).x) / (2.0 * e);
  let slope = clamp(vec2f(sx, sz), vec2f(-1.0), vec2f(1.0)) + ripple(xz, P.sun.w) * smoothstep(0.02, 0.2, s.y);
  let n = normalize(vec3f(-slope.x, 1.0, -slope.y));
  let t = refract(-P.sun.xyz, n, 1.0 / 1.333);
  // dvě iterace pevného bodu najdou dno pod lomeným paprskem
  var depth = max(s.y, 0.0);
  var hit = xz;
  for (var i = 0; i < 2; i++) {
    hit = xz + t.xz / max(-t.y, 0.2) * depth;
    let q = simAt(hit);
    depth = max(s.x - (q.x - q.y), 0.0);
  }
  hit = xz + t.xz / max(-t.y, 0.2) * depth;
  let c = hit - P.shear.xy * (s.x - depth);
  let q = (c - P.map.xy) / P.map.z * 2.0;
  return V(vec4f(q.x, -q.y, 0.5, 1.0), xz, smoothstep(0.0, 0.004, s.y));
}

@fragment
fn fs(v: V) -> @location(0) vec4f {
  let a = dpdx(v.src);
  let b = dpdy(v.src);
  let texel = P.map.z / P.map.w;
  let gain = abs(a.x * b.y - a.y * b.x) / (texel * texel);
  return vec4f(min(gain, 24.0), 0.0, 0.0, 1.0);
}
