// Mělká voda u hráče na GPU: střídavá mřížka podle Stelling & Duinmeijer (2003) – advekce zachovávající
// hybnost (protiproudově), hloubka na stěně z protiproudé strany, explicitní tlak. Zvládá vlny-bory,
// náběh na pláž a vysychání bez zvláštních případů. (Postup převzat ze Swash, Zicore, licence MIT.)
// Stav S: x = hloubka h, y = rychlost stěnou +x, z = rychlost stěnou +z, w = dno (terén + balvany + písek)
// Pomocný stav A: x = pěna, y = mokrost písku, z = zvířený písek, w = předchozí hladina

struct WU {
  win: vec4f,   // xy = absolutní buňka levého dolního rohu okna, z = buňka (m), w = M
  shift: vec4f, // xy = posun okna v buňkách od minulého snímku, z = 1 = nový start, w = dt kroku
  sea: vec4f,   // x = čas vizuálu, y = amplituda vln, z = hladina moře, w = dt snímku
  sand: vec4f,  // xy = střed okna písku (buňky), z = buňka písku, w = N písku
};

@group(0) @binding(0) var<uniform> U: WU;
@group(0) @binding(1) var S0: texture_2d<f32>;
@group(0) @binding(2) var S1: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var A0: texture_2d<f32>;
@group(0) @binding(4) var A1: texture_storage_2d<rgba32float, write>;
@group(0) @binding(5) var bedT: texture_2d<f32>;      // x = dno bez písku (terén + balvany), y = jen terén
@group(0) @binding(6) var sandS: texture_2d<f32>;     // stav simulace písku (toroidní)
@group(0) @binding(7) var surfOut: texture_storage_2d<rgba32float, write>; // pro scénu (toroidní)
@group(0) @binding(8) var bedOut: texture_storage_2d<r32float, write>;     // změna dna pro písek (toroidní)

const G: f32 = 9.81;
const DRY: f32 = 0.0004;
const MANNING: f32 = 0.021;
const CALM: f32 = 0.01;
const WAVE_COURANT: f32 = 0.66;

fn pcg(v: u32) -> u32 {
  let s = v * 747796405u + 2891336453u;
  let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
  return (w >> 22u) ^ w;
}
fn hash12(p: vec2f) -> f32 {
  let b = bitcast<vec2u>(p + vec2f(0.0));
  return f32(pcg(pcg(b.x) ^ b.y) >> 8u) / 16777216.0;
}
fn noise2(p: vec2f) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash12(i), hash12(i + vec2f(1.0, 0.0)), u.x), mix(hash12(i + vec2f(0.0, 1.0)), hash12(i + vec2f(1.0, 1.0)), u.x), u.y);
}

fn mm() -> i32 { return i32(U.win.w); }
fn ld(t: texture_2d<f32>, i: vec2i) -> vec4f {
  return textureLoad(t, clamp(i, vec2i(0), vec2i(mm() - 1)), 0);
}
fn absXZ(i: vec2i) -> vec2f { return (U.win.xy + vec2f(i) + 0.5) * U.win.z; }
fn wrapi(c: i32, n: i32) -> i32 { return ((c % n) + n) % n; }
fn torIdx(i: vec2i) -> vec2i {
  let a = vec2i(U.win.xy) + i;
  return vec2i(wrapi(a.x, mm()), wrapi(a.y, mm()));
}

fn sandAt(xz: vec2f) -> f32 {
  if (U.sand.w < 1.0) { return 0.0; }
  let c = floor(xz / U.sand.z);
  if (any(abs(c - U.sand.xy) > vec2f(U.sand.w * 0.5 - 3.0))) { return 0.0; }
  let n = i32(U.sand.w);
  let ci = vec2i(c);
  return textureLoad(sandS, vec2i(wrapi(ci.x, n), wrapi(ci.y, n)), 0).r;
}

// moře za oknem: příboj ze stejné fáze jako vizuál (waterH ve scene.wgsl), rychlost podle lineární teorie
fn seaEta(xz: vec2f, bed: f32) -> f32 {
  let depth = -bed;
  let ph = depth * 1.05 + U.sea.x * 0.85 + noise2(xz * 0.045) * 7.0;
  let s = 0.5 + 0.5 * sin(ph);
  let env = exp(-max(depth, 0.0) * 0.45) * exp(-max(-depth, 0.0) * 2.4);
  // kolem střední hladiny (průměr s² = 0,375): jinak okraj neustále „pumpoval“ vodu a zvedal hladinu na pláži
  return U.sea.z + (0.12 + U.sea.y * 0.7) * env * (s * s - 0.375);
}

fn face_depth(a: vec4f, b: vec4f, vel: f32) -> f32 {
  let bed = max(a.w, b.w);
  let za = a.x + a.w;
  let zb = b.x + b.w;
  let up = select(select(max(za, zb), zb, vel < 0.0), za, vel > 0.0);
  return max(up - bed, 0.0);
}
fn face_gravity(a: vec4f, b: vec4f, k: f32) -> f32 {
  let h = max(max(a.x + a.w, b.x + b.w) - max(a.w, b.w), 1e-4);
  return min(G, WAVE_COURANT * WAVE_COURANT / (k * k * h));
}
fn deep_share(h: f32) -> f32 { return smoothstep(0.6, 1.5, h); }
fn finite(x: f32) -> bool { return (bitcast<u32>(x) & 0x7f800000u) != 0x7f800000u; }

// ---------------------------------------------------------------- 1× za snímek: posun okna, dno, okraj
@compute @workgroup_size(8, 8)
fn prepare(@builtin(global_invocation_id) gid: vec3u) {
  let i = vec2i(gid.xy);
  if (any(i >= vec2i(mm()))) { return; }
  let src = i + vec2i(U.shift.xy);
  let xz = absXZ(i);
  let b0 = textureLoad(bedT, i, 0).x;
  let bed = b0 + sandAt(xz);
  var s: vec4f;
  var a: vec4f;
  if (U.shift.z > 0.5 || any(src < vec2i(0)) || any(src >= vec2i(mm()))) {
    s = vec4f(max(U.sea.z - bed, 0.0), 0.0, 0.0, bed);
    a = vec4f(0.0, select(0.0, 1.0, bed < U.sea.z), 0.0, max(U.sea.z, bed));
  } else {
    s = textureLoad(S0, src, 0);
    a = textureLoad(A0, src, 0);
    // změna dna (písek): hladinu nech, hloubku přepočti
    if (s.x > DRY) { s.x = max(s.x + s.w - bed, 0.0); }
    s.w = bed;
  }
  // vsakování do písku nad hladinou (~0,2 mm/s, mokrý písek méně)
  // vsakování: písek nad hladinou podzemní vody pije rychle (~1 mm/s hrubý korálový písek),
  // blízko hladiny pomalu; tenký film (< 1 mm) zmizí v zrnech hned
  if (b0 > U.sea.z) {
    let inf = mix(2.0e-4, 1.2e-3, smoothstep(0.1, 0.8, b0 - U.sea.z));
    s.x = max(s.x - inf * U.sea.w, 0.0);
    if (s.x < 0.001) { s.x = max(s.x - 0.002 * U.sea.w, 0.0); }
  }
  if (!(finite(s.x) && finite(s.y) && finite(s.z))) { s = vec4f(max(U.sea.z - s.w, 0.0), 0.0, 0.0, s.w); }
  textureStore(S1, i, s);
  textureStore(A1, i, a);
}

// ---------------------------------------------------------------- hybnost
@compute @workgroup_size(8, 8)
fn momentum(@builtin(global_invocation_id) gid: vec3u) {
  let i = vec2i(gid.xy);
  if (any(i >= vec2i(mm()))) { return; }
  let C = ld(S0, i);
  let E = ld(S0, i + vec2i(1, 0));
  let W = ld(S0, i + vec2i(-1, 0));
  let S = ld(S0, i + vec2i(0, 1));
  let N = ld(S0, i + vec2i(0, -1));
  if (C.x + E.x + S.x < DRY) {
    textureStore(S1, i, vec4f(C.x, 0.0, 0.0, C.w));
    return;
  }
  let EE = ld(S0, i + vec2i(2, 0));
  let SS = ld(S0, i + vec2i(0, 2));
  let SE = ld(S0, i + vec2i(1, 1));
  let NE = ld(S0, i + vec2i(1, -1));
  let SW = ld(S0, i + vec2i(-1, 1));
  let dt = U.shift.w;
  let dx = U.win.z;
  let k = dt / dx;
  let headC = C.x + C.w;
  let qxW = face_depth(W, C, W.y) * W.y;
  let hE = face_depth(C, E, C.y);
  let qxC = hE * C.y;
  let qxE = face_depth(E, EE, E.y) * E.y;
  let qzN = face_depth(N, C, N.z) * N.z;
  let hS = face_depth(C, S, C.z);
  let qzC = hS * C.z;
  let qzS = face_depth(S, SS, S.z) * S.z;
  let qzE = face_depth(E, SE, E.z) * E.z;
  let qzNE = face_depth(NE, E, NE.z) * NE.z;
  let qxS = face_depth(S, SE, S.y) * S.y;
  let qxSW = face_depth(SW, S, SW.y) * SW.y;
  // umělá viskozita jen na sbíhavém toku (krátké vlny v mělké vodě by běžely moc rychle a chvěly se)
  let calm = min(CALM, 0.07 * dx * dx / dt) * dt / (dx * dx);
  let outC = qxC - qxW + qzC - qzN;
  let outE = qxE - qxC + qzE - qzNE;
  let outS = qxS - qxSW + qzS - qzC;
  var u = 0.0;
  if (hE > DRY) {
    let hm = max(0.5 * (C.x + E.x), 0.5 * hE);
    let a = 0.5 * (qxW + qxC);
    let b = 0.5 * (qxC + qxE);
    let c = 0.5 * (qzN + qzNE);
    let d = 0.5 * (qzC + qzE);
    let adv = max(a, 0.0) * (C.y - W.y) + min(b, 0.0) * (E.y - C.y) + max(c, 0.0) * (C.y - N.y) + min(d, 0.0) * (S.y - C.y);
    let headE = E.x + E.w;
    u = C.y - k * adv / max(hm, 0.004) - face_gravity(C, E, k) * k * (headE - headC) + calm * smoothstep(0.015, 0.12, min(C.x, E.x)) * (outE - outC) / max(hm, 0.004);
    let vm = 0.25 * (C.z + E.z + N.z + NE.z);
    let speed = sqrt(u * u + vm * vm);
    let hf = max(hm, 0.002);
    u /= 1.0 + dt * (G * MANNING * MANNING * speed / pow(hf, 4.0 / 3.0) + 3.0e-6 / (hf * hf));
    let cap = min(mix(0.45, 0.3, deep_share(hf)) / k, 3.2 * sqrt(G * (hf + 0.02)));
    u = clamp(u, -cap, cap);
  }
  var v = 0.0;
  if (hS > DRY) {
    let hm = max(0.5 * (C.x + S.x), 0.5 * hS);
    let a = 0.5 * (qzN + qzC);
    let b = 0.5 * (qzC + qzS);
    let c = 0.5 * (qxW + qxSW);
    let d = 0.5 * (qxC + qxS);
    let adv = max(a, 0.0) * (C.z - N.z) + min(b, 0.0) * (S.z - C.z) + max(c, 0.0) * (C.z - W.z) + min(d, 0.0) * (E.z - C.z);
    let headS = S.x + S.w;
    v = C.z - k * adv / max(hm, 0.004) - face_gravity(C, S, k) * k * (headS - headC) + calm * smoothstep(0.015, 0.12, min(C.x, S.x)) * (outS - outC) / max(hm, 0.004);
    let um = 0.25 * (C.y + S.y + W.y + SW.y);
    let speed = sqrt(v * v + um * um);
    let hf = max(hm, 0.002);
    v /= 1.0 + dt * (G * MANNING * MANNING * speed / pow(hf, 4.0 / 3.0) + 3.0e-6 / (hf * hf));
    let cap = min(mix(0.45, 0.3, deep_share(hf)) / k, 3.2 * sqrt(G * (hf + 0.02)));
    v = clamp(v, -cap, cap);
  }
  if (i.x >= mm() - 1) { u = 0.0; }
  if (i.y >= mm() - 1) { v = 0.0; }
  textureStore(S1, i, vec4f(C.x, u, v, C.w));
}

// ---------------------------------------------------------------- spojitost a okrajové vlnění
@compute @workgroup_size(8, 8)
fn continuity(@builtin(global_invocation_id) gid: vec3u) {
  let i = vec2i(gid.xy);
  if (any(i >= vec2i(mm()))) { return; }
  let C = ld(S0, i);
  let E = ld(S0, i + vec2i(1, 0));
  let S = ld(S0, i + vec2i(0, 1));
  var W = ld(S0, i + vec2i(-1, 0));
  var N = ld(S0, i + vec2i(0, -1));
  if (i.x == 0) { W.y = 0.0; }
  if (i.y == 0) { N.z = 0.0; }
  let dt = U.shift.w;
  let out = face_depth(C, E, C.y) * C.y - face_depth(W, C, W.y) * W.y + face_depth(C, S, C.z) * C.z - face_depth(N, C, N.z) * N.z;
  var s = C;
  s.x = max(C.x - dt / U.win.z * out, 0.0);
  // relaxační pásmo: okraj okna a hlubší voda sledují příboj na volném moři (a pohlcují odražené vlny)
  let rim = 8.0;
  let e = f32(min(min(i.x, i.y), min(mm() - 1 - i.x, mm() - 1 - i.y)));
  let qr = clamp(1.0 - e / rim, 0.0, 1.0);
  let qd = clamp((-C.w - 0.6) / 0.35, 0.0, 1.0) * 0.35;
  let q = max(qr, qd);
  if (q > 0.0) {
    let f = (1.0 - exp(-dt * 14.0 * q * q)) * smoothstep(0.1, 0.6, U.sea.z - C.w);
    let xz = absXZ(i);
    let eta = seaEta(xz, C.w);
    // rychlost: postup ke břehu (proti spádu dna), u = η·c/h
    let gx = ld(bedT, i + vec2i(1, 0)).x - ld(bedT, i - vec2i(1, 0)).x;
    let gz = ld(bedT, i + vec2i(0, 1)).x - ld(bedT, i - vec2i(0, 1)).x;
    let dir = normalize(vec2f(gx, gz) + vec2f(1e-5));
    let hh = max(eta - C.w, 0.05);
    // lineární teorie u = η·√(g/h), omezeno (v mělčině by vycházely nesmyslné rychlosti)
    var vel = dir * (eta - U.sea.z) * sqrt(G / max(hh, 0.4));
    let vl = length(vel);
    let vmax = 0.5 * sqrt(G * hh);
    if (vl > vmax) { vel *= vmax / vl; }
    s.x = mix(s.x, max(eta - s.w, 0.0), f);
    s.y = mix(s.y, vel.x, f);
    s.z = mix(s.z, vel.y, f);
  }
  textureStore(S1, i, s);
}

// ---------------------------------------------------------------- pěna, mokrost, sediment, výstupy
@compute @workgroup_size(8, 8)
fn finish(@builtin(global_invocation_id) gid: vec3u) {
  let i = vec2i(gid.xy);
  if (any(i >= vec2i(mm()))) { return; }
  let C = ld(S0, i);
  let Wl = ld(S0, i + vec2i(-1, 0));
  let Nl = ld(S0, i + vec2i(0, -1));
  let dt = U.sea.w;
  let dx = U.win.z;
  let vel = vec2f(0.5 * (C.y + Wl.y), 0.5 * (C.z + Nl.z));
  let sp = length(vel);
  // advekce pomocného stavu (semi-lagrangeovsky)
  let bp = vec2f(i) - vel * dt / dx;
  let b0 = floor(bp);
  let f = bp - b0;
  let i0 = vec2i(b0);
  let av = mix(mix(ld(A0, i0), ld(A0, i0 + vec2i(1, 0)), f.x), mix(ld(A0, i0 + vec2i(0, 1)), ld(A0, i0 + vec2i(1, 1)), f.x), f.y);
  let own = ld(A0, i);
  var foam = av.x;
  var sed = av.z;
  let h = C.x;
  let eta = C.x + C.w;
  let rise = (eta - own.w) / max(dt, 1e-4);
  // pěna: čelo vlny strhává vzduch, turbulentní proud, tenká rychlá vrstva dobíhající vody
  var src = 0.0;
  if (h > 0.005) {
    // láme se jen vlna v mělčině (výška vlny ~ 0,8 hloubky); na hlubší vodě hřebeny pěnu nedělají
    src = max(rise - 0.25, 0.0) * 5.0 * smoothstep(0.5, 0.1, h) + max(sp - 1.2, 0.0) * 0.8;
    if (h < 0.04 && h > 0.006 && sp > 0.5) { src += (sp - 0.5) * 2.0; }
  }
  // bubliny v tenké vrstvě rychle praskají (zbude jen čára na čele a krajka), v hlubší vodě vydrží
  let decay = mix(1.0, 1.0 / 4.0, smoothstep(0.004, 0.08, h));
  foam = clamp((foam + src * dt) * (1.0 - dt * decay), 0.0, 1.0);
  let wet = select(max(own.y - dt / 150.0, 0.0), 1.0, h > 0.002);
  // sediment: unášecí kapacita ~ (u − u_práh)² (Shields), eroze/usazení mění dno písku
  let cap = select(0.0, 0.0015 * pow(max(sp - 0.25, 0.0), 2.0) * min(h / 0.05, 1.0), h > 0.003);
  var dz = 0.0;
  if (cap > sed) {
    let er = min((cap - sed) * 0.6 * dt, 0.002);
    dz -= er;
    sed += er;
  } else if (sed > 0.0) {
    let dp = (sed - cap) * select(4.0, 1.5, h > 0.003) * dt;
    dz += dp;
    sed -= dp;
  }
  textureStore(A1, i, vec4f(foam, wet, sed, eta));
  // výstup pro scénu: hloubka (nad balvanem hladina nejméně na úrovni moře), pěna, mokrost, zákal
  let bt = textureLoad(bedT, i, 0);
  var r = h;
  if (bt.x - bt.y > 0.05) {
    // v půdorysu balvanu: voda nad jeho vrcholem jako hladina, jinak značka −1 = „hladinu tu urči
    // mimo simulaci“ (dřív tu vznikala šikmá lesklá plocha přes okraj balvanu)
    r = select(-1.0, h + C.w - bt.y - sandAt(absXZ(i)), h > 0.025);
  }
  let ti = torIdx(i);
  textureStore(surfOut, ti, vec4f(r, foam, wet, min(sed * 400.0, 1.0)));
  textureStore(bedOut, ti, vec4f(dz, 0.0, 0.0, 0.0));
}
