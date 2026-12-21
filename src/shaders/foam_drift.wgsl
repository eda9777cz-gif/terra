// Unášení pěny proudem: materiálové souřadnice dvou fází (A, B), které se střídavě nulují s půlperiodou
// posunutou o polovinu – vzor krajky se pohybuje s vodou, ale nikdy se neroztáhne do nekonečných nití.
// Postup převzat z projektu Swash (github.com/Zicore/swash: src/sim/surf.wgsl a src/shaders/foam.wgsl,
// foam_drift_relax, foam_drift_beside, foam_RAFT_FOLLOW; Zicore, licence MIT).
// Stav D: xy = posun fáze A (m), zw = posun fáze B; materiálová poloha = xz − posun.
// Výstupy pro scénu (toroidní): drift = D, flow = (rychlost x, rychlost z, rychlost stoupání hladiny, hladina).

struct DU {
  win: vec4f,   // xy = absolutní buňka levého dolního rohu okna, z = buňka (m), w = M
  shift: vec4f, // xy = posun okna v buňkách od minulého snímku, z = 1 = nový start, w = dt snímku
  reset: vec4f, // x = nulovat fázi A, y = nulovat fázi B
  pad: vec4f,
};

@group(0) @binding(0) var<uniform> U: DU;
@group(0) @binding(1) var S: texture_2d<f32>;      // stav vody po kroku: h, u, v, dno
@group(0) @binding(2) var Aprev: texture_2d<f32>;  // pomocný stav před krokem (w = hladina minulého snímku, už posunutá)
@group(0) @binding(3) var Acur: texture_2d<f32>;   // pomocný stav po kroku (w = hladina teď)
@group(0) @binding(4) var D0: texture_2d<f32>;
@group(0) @binding(5) var D1: texture_storage_2d<rgba32float, write>;
@group(0) @binding(6) var driftOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(7) var flowOut: texture_storage_2d<rgba32float, write>;

const DRY: f32 = 0.0004;
// Pěna je vor, ne inkoust: vzor sleduje vodu vyhlazenou přes pár decimetrů a jen z 80 %.
const RAFT_FOLLOW: f32 = 0.8;

fn mm() -> i32 { return i32(U.win.w); }
fn ld(t: texture_2d<f32>, i: vec2i) -> vec4f { return textureLoad(t, clamp(i, vec2i(0), vec2i(mm() - 1)), 0); }
fn wrapi(c: i32, n: i32) -> i32 { return ((c % n) + n) % n; }
fn torIdx(i: vec2i) -> vec2i {
  let a = vec2i(U.win.xy) + i;
  return vec2i(wrapi(a.x, mm()), wrapi(a.y, mm()));
}
fn cellVel(i: vec2i) -> vec2f {
  let C = ld(S, i);
  let W = ld(S, i + vec2i(-1, 0));
  let N = ld(S, i + vec2i(0, -1));
  return vec2f(0.5 * (C.y + W.y), 0.5 * (C.z + N.z));
}
// posun z minulého snímku v poloze p (buňky okna, už po posunu okna), bilineárně
fn driftAt(p: vec2f) -> vec4f {
  let s = p + U.shift.xy;
  let b = floor(s);
  let f = s - b;
  let i = vec2i(b);
  return mix(mix(ld(D0, i), ld(D0, i + vec2i(1, 0)), f.x), mix(ld(D0, i + vec2i(0, 1)), ld(D0, i + vec2i(1, 1)), f.x), f.y);
}

// Poměr protažení vzoru (delší ku kratší ose) z Jacobiho matice.
fn strainRatio(jac: mat2x2f) -> f32 {
  let det = jac[0].x * jac[1].y - jac[1].x * jac[0].y;
  let sum = dot(jac[0], jac[0]) + dot(jac[1], jac[1]);
  let root = sqrt(max(sum * sum - 4.0 * det * det, 0.0));
  let big = sqrt(max(0.5 * (sum + root), 1e-4));
  return big / max(sqrt(max(0.5 * (sum - root), 0.0)), 0.05 * big);
}

@compute @workgroup_size(8, 8)
fn drift(@builtin(global_invocation_id) gid: vec3u) {
  let i = vec2i(gid.xy);
  if (any(i >= vec2i(mm()))) { return; }
  let dt = U.shift.w;
  let dx = U.win.z;
  let C = ld(S, i);
  // vyhlazená rychlost (3×3, mokré buňky)
  var vs = vec2f(0.0);
  var ws = 0.0;
  for (var k = 0; k < 9; k++) {
    let o = vec2i(k % 3 - 1, k / 3 - 1);
    let h = ld(S, i + o).x;
    let w = select(0.0, select(1.0, 2.0, k == 4), h > DRY);
    vs += cellVel(i + o) * w;
    ws += w;
  }
  let vel = cellVel(i);
  let raft = select(vec2f(0.0), vs / max(ws, 1e-4), ws > 0.0) * RAFT_FOLLOW;
  var d: vec4f;
  let fresh = U.shift.z > 0.5;
  if (fresh) {
    d = vec4f(0.0);
  } else if (C.x > DRY) {
    let p = vec2f(i) - raft * dt / dx;
    let c = driftAt(p);
    // kde je vzor protažený víc než ~2:1, prokluzuje (relaxace k průměru okolí)
    let r = 1.5;
    let e = driftAt(p + vec2f(r, 0.0));
    let w = driftAt(p - vec2f(r, 0.0));
    let s = driftAt(p + vec2f(0.0, r));
    let n = driftAt(p - vec2f(0.0, r));
    let gx = (e - w) / (2.0 * r * dx);
    let gz = (s - n) / (2.0 * r * dx);
    let ra = strainRatio(mat2x2f(vec2f(1.0, 0.0) - gx.xy, vec2f(0.0, 1.0) - gz.xy));
    let rb = strainRatio(mat2x2f(vec2f(1.0, 0.0) - gx.zw, vec2f(0.0, 1.0) - gz.zw));
    let kk = 0.8 * smoothstep(vec2f(1.6), vec2f(3.0), vec2f(ra, rb)) * min(dt * 60.0, 1.0);
    d = c + vec4f(kk.xx, kk.yy) * (0.25 * (e + w + s + n) - c) + vec4f(raft, raft) * dt;
  } else {
    // suchá buňka: voda, která sem právě přitéká, si nese svůj vzor (jinak se okraj pěny slisuje do pruhů)
    var sum = vec4f(0.0);
    var wt = 0.0;
    for (var k = 0; k < 25; k++) {
      let o = vec2i(k % 5 - 2, k / 5 - 2);
      if (o.x == 0 && o.y == 0) { continue; }
      let q = ld(S, i + o);
      if (q.x <= DRY) { continue; }
      let r2 = f32(dot(o, o));
      let w = max(-dot(cellVel(i + o), vec2f(o)), 0.0) / (r2 * r2 + 1.0);
      sum += w * driftAt(vec2f(i + o));
      wt += w;
    }
    d = select(driftAt(vec2f(i)), sum / max(wt, 1e-6), wt > 0.005);
  }
  if (U.reset.x > 0.5) { d = vec4f(0.0, 0.0, d.zw); }
  if (U.reset.y > 0.5) { d = vec4f(d.xy, 0.0, 0.0); }
  // ochrana: posun víc než 4 m znamená chybu (nekonečno) – začni znovu
  if (!(all(abs(d) < vec4f(4.0)))) { d = vec4f(0.0); }
  textureStore(D1, i, d);
  let ti = torIdx(i);
  textureStore(driftOut, ti, d);
  let eta = C.x + C.w;
  let rise = select((ld(Acur, i).w - ld(Aprev, i).w) / max(dt, 1e-4), 0.0, fresh);
  textureStore(flowOut, ti, vec4f(vel, clamp(rise, -5.0, 5.0), eta));
}
