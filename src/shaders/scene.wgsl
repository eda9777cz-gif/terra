// Průchod scény: trasování výškového terénu, vodní hladiny (odraz + lom), atmosféry a mraků.
// Výstup: HDR jas v cd/m² (rgb) a vzdálenost (a) pro časovou reprojekci.
// F0: softwarové trasování (heightfield march). F1 přidá TLAS/ray query pro objekty.

@group(0) @binding(0) var<uniform> g: G;
@group(0) @binding(1) var terrainTex: texture_2d<f32>;
@group(0) @binding(2) var skyLut: texture_2d<f32>;
@group(0) @binding(3) var skySamp: sampler;
@group(0) @binding(4) var oceanTex: texture_2d<f32>;
@group(0) @binding(5) var oceanSamp: sampler;
@group(0) @binding(6) var<storage, read> palms: array<vec4f>;
@group(0) @binding(7) var<storage, read> palmCells: array<u32>;
@group(0) @binding(8) var<storage, read> stones: array<vec4f, 64>;
// pokryv půdy ze systému rostlin: r = trávy, g = plazivky, b = opad pod korunami, a = vlhkost
@group(0) @binding(9) var groundTex: texture_2d<f32>;
// ostatní rostliny ze systému rostlin: 5× vec4 na instanci (viz render.rs) + mřížka buněk
@group(0) @binding(10) var<storage, read> plants: array<vec4f>;
@group(0) @binding(11) var<storage, read> plantCells: array<u32>;
// balvany (gen::Boulder): 3× vec4 na balvan + mřížka buněk
@group(0) @binding(12) var<storage, read> boulders: array<vec4f>;
@group(0) @binding(13) var<storage, read> boulderCells: array<u32>;
// druhá mapa pokryvu: r = kapradiny, g = byliny, b = barva květů plazivek
@group(0) @binding(14) var groundTex2: texture_2d<f32>;
// vegetace jako geometrie (src/veg.rs): barva a vzdálenost z rasterizace, stínová mapa ze slunce
struct ShadowU {
  vp0: mat4x4f,  // kaskáda 0: celý ostrov
  vp1: mat4x4f,  // kaskáda 1: okolí kamery (ostré stíny zblízka)
  p0: vec4f,     // x = texel (m), y = bias, z = zapnuto, w = palmy jako geometrie
  p1: vec4f,
};
@group(1) @binding(0) var vegTex: texture_2d<f32>;
@group(1) @binding(1) var shadowTex: texture_depth_2d_array;
@group(1) @binding(2) var shadowSamp: sampler_comparison;
@group(1) @binding(3) var<uniform> su: ShadowU;
// deformace písku kolem hráče (src/sand.rs): odchylka výšky v m, toroidní mřížka N × N
struct SandU {
  window: vec4f, // xy = buňka středu okna, z = velikost buňky (m), w = N
};
@group(1) @binding(4) var<uniform> sandU: SandU;
@group(1) @binding(5) var sandTex: texture_2d<f32>;

// simulace příboje u hráče (surf.rs): r = hloubka vody (m), g = pěna, b = mokrost písku, a = sediment
struct SurfU {
  window: vec4f, // xy = buňka středu okna, z = velikost buňky (m), w = M (0 = neaktivní)
  drift: vec4f,  // x = váha fáze B unášení pěny, y = čas hodin unášení
  caus: vec4f,   // xy = střed mapy kaustik (m), z = rozměr (m), w = zapnuto
  caus2: vec4f,  // xy = zkosení mapy kaustik podél lomeného slunce
};
@group(1) @binding(6) var surfTex: texture_2d<f32>;
@group(1) @binding(7) var<uniform> surfU: SurfU;
// unášení pěny (foam_drift.wgsl): xy = posun fáze A, zw = fáze B (toroidní)
@group(1) @binding(8) var driftTex: texture_2d<f32>;
// proud: xy = rychlost (m/s), z = rychlost stoupání hladiny (m/s), w = hladina (toroidní)
@group(1) @binding(9) var flowTex: texture_2d<f32>;
// pečená krajka pěny (foamgpu.rs): x = G, yz = gradient G na metr, w = G²
@group(1) @binding(10) var laceTex: texture_2d<f32>;
@group(1) @binding(11) var laceSamp: sampler;
// kaustiky promítnuté z hladiny na dno (caustics.wgsl)
@group(1) @binding(12) var causTex: texture_2d<f32>;

fn surfLoad(c: vec2i) -> vec4f {
  let n = i32(surfU.window.w);
  return textureLoad(surfTex, vec2i(((c.x % n) + n) % n, ((c.y % n) + n) % n), 0);
}
// x..w jako v textuře + váha okna v .. (vrací vec4 a váhu zvlášť přes surfW)
fn surfW(p: vec2f) -> f32 {
  if (surfU.window.w < 1.0) { return 0.0; }
  let d = abs(p / surfU.window.z - surfU.window.xy - 0.5);
  let half = surfU.window.w * 0.5;
  return 1.0 - smoothstep(half - 16.0, half - 7.0, max(d.x, d.y));
}
fn surfAt(p: vec2f) -> vec4f {
  let g2 = p / surfU.window.z - 0.5;
  let c = vec2i(floor(g2));
  let f = g2 - floor(g2);
  return mix(mix(surfLoad(c), surfLoad(c + vec2i(1, 0)), f.x), mix(surfLoad(c + vec2i(0, 1)), surfLoad(c + vec2i(1, 1)), f.x), f.y);
}

// bilineárně z toroidní textury okna simulace
fn torBil(t: texture_2d<f32>, p: vec2f) -> vec4f {
  let n = i32(surfU.window.w);
  let g2 = p / surfU.window.z - 0.5;
  let c = vec2i(floor(g2));
  let f = g2 - floor(g2);
  var o = vec4f(0.0);
  for (var k = 0; k < 4; k++) {
    let q = c + vec2i(k & 1, k >> 1);
    let w = select(1.0 - f.x, f.x, (k & 1) == 1) * select(1.0 - f.y, f.y, (k >> 1) == 1);
    o += textureLoad(t, vec2i(((q.x % n) + n) % n, ((q.y % n) + n) % n), 0) * w;
  }
  return o;
}

// ---------------------------------------------------------------- pěna (podle Swash, src/shaders/foam.wgsl, MIT)
// Jediné spojité pole T (místní tloušťka pěny) rozhoduje o všem: T ≤ 0 bez pěny, 0–0,5 jednotlivé bubliny
// a průsvitný závoj, 0,25–0,95 jemná bílá pěna, nad 0,6 souvislý bílý příkrov s kopečky. T je hustota
// ze simulace porovnaná s pečenou krajkou G, která se pohybuje s vodou (dvě fáze unášení).
const FOAM_LACE_TILE: f32 = 6.4;
const FOAM_RIDGE: f32 = 0.040;
const FOAM_LUMP: f32 = 0.0125;
const FOAM_CRUMB_SCALE: f32 = 4.5;
const FOAM_CRUMB: f32 = 0.46;
const FOAM_CRUMB_RELIEF: f32 = 0.22;

// pomalé ohnutí materiálových souřadnic, aby se dlaždice krajky nikdy nesrovnala sama se sebou
fn foam_warp(p: vec2f) -> vec2f {
  let a = sin(p.yx * vec2f(0.83, 0.71) + vec2f(1.3, 4.1));
  let b = sin(p.yx * vec2f(0.37, 0.43) + a * 0.8 + vec2f(2.7, 0.4));
  return vec2f(a.x * 0.13 + b.x * 0.34, a.y * 0.15 + b.y * 0.31);
}
// střední tloušťka, její rozptyl a jejich derivace podle hustoty: víc pěny zvětší průměr i rozdíly,
// takže i bohatý vor má mezi bílými kopečky tenká okna
fn foam_profile(D: f32, lacing: f32) -> vec4f {
  let d = max(D, 1e-4);
  let k = 1.0 / (1.0 + 0.22 * d);
  let amount = d * k;
  let mean = 1.25 * amount - 0.12 + 0.3 * log(d / (d + 0.15));
  let spread = 0.28 + 0.32 * amount * lacing;
  return vec4f(mean, spread, 1.25 * k * k + 0.045 / (d * (d + 0.15)), 0.32 * k * k * lacing);
}
fn foam_lump(D: f32) -> f32 { return FOAM_LUMP * smoothstep(0.35, 1.5, D); }
fn foam_relief(T: f32, G: f32, lump: f32) -> f32 {
  let t = max(T - 0.3, 0.0);
  return FOAM_RIDGE * t * t / (0.25 + t * (0.6 + t)) - lump * G;
}
fn foam_relief_slope(T: f32) -> f32 {
  let t = max(T - 0.3, 0.0);
  let q = 0.25 + t * (0.6 + t);
  return FOAM_RIDGE * t * (0.5 + 0.6 * t) / (q * q);
}
// difuzní odrazivost vrstvy podle dvouproudového zákona tau / (1 + tau)
fn foam_scatter(T: f32) -> f32 {
  let tau = 3.2 * max(T - 0.25, 0.0);
  return min(1.0, 1.2 * tau / (1.0 + tau));
}
// (nejsilnější stlačení, poměr os) z Jacobiho matice unášení
fn foam_strain(jac: mat2x2f) -> vec2f {
  let det = jac[0].x * jac[1].y - jac[1].x * jac[0].y;
  let sum = dot(jac[0], jac[0]) + dot(jac[1], jac[1]);
  let root = sqrt(max(sum * sum - 4.0 * det * det, 0.0));
  let big = sqrt(max(0.5 * (sum + root), 1e-4));
  return vec2f(big, big / max(sqrt(max(0.5 * (sum - root), 0.0)), 0.05 * big));
}
// váha fáze B v místě: skvrny se přepínají postupně, pláž nikdy nemění vzor najednou
fn foam_phase_weight(weightB: f32, xz: vec2f, ratioA: f32, ratioB: f32) -> f32 {
  let s = 0.5 * (sin(xz.x * 5.1 + 2.0 * sin(xz.y * 2.3)) + sin(xz.y * 4.3 + 2.0 * sin(xz.x * 1.9 + 1.7)));
  let n = 0.5 + 0.5 * s * (1.5 - 0.5 * s * s);
  let lean = log2(ratioB / ratioA);
  let start = 0.04 + 0.52 * mix(n, select(0.0, 1.0, lean > 0.0), 0.5 * smoothstep(0.5, 2.0, abs(lean)));
  return smoothstep(0.0, 1.0, clamp((weightB - start) / 0.4, 0.0, 1.0));
}
fn foam_lace_octave(big: f32) -> vec2f {
  let o = clamp(log2(big) - 0.65, 0.0, 4.0);
  return vec2f(floor(o), smoothstep(0.15, 0.85, fract(o)));
}
struct FoamLace { G: f32, coarse: f32, variance: f32, slope: vec2f };
// přidá jednu fázi unášení (váhy jako součty čtverců – každá směs má stejný rozptyl jako jedna fáze)
fn foam_lace_add(o: ptr<function, FoamLace>, pos: vec2f, jac: mat2x2f, big: f32, w: f32, px: f32) {
  let oct = foam_lace_octave(big);
  let split = 1.0 / sqrt(oct.y * oct.y + (1.0 - oct.y) * (1.0 - oct.y));
  let crumb = w * FOAM_CRUMB * split;
  let norm = w * sqrt(1.0 - FOAM_CRUMB * FOAM_CRUMB) * split;
  let p = pos + foam_warp(pos);
  let texels = f32(textureDimensions(laceTex).x);
  for (var k = 0; k < 2; k++) {
    let share = select(1.0 - oct.y, oct.y, k == 1);
    if (share <= 0.0) { continue; }
    let v = norm * share;
    let f = exp2(-oct.x - f32(k)) / FOAM_LACE_TILE;
    let t = textureSampleLevel(laceTex, laceSamp, p * f + f32(k) * 0.37 + oct.x * 0.37, log2(max(px * big * f * texels, 1e-3)));
    (*o).G += v * t.x;
    (*o).coarse += v * t.x;
    (*o).slope += v * (t.yz * jac) * f * FOAM_LACE_TILE;
    (*o).variance += v * v * max(t.w - t.x * t.x, 0.0);
    let u = crumb * share;
    let fc = f * FOAM_CRUMB_SCALE;
    let c = textureSampleLevel(laceTex, laceSamp, p * fc + 0.71 + (oct.x + f32(k)) * 0.29, log2(max(px * big * fc * texels, 1e-3)));
    (*o).G += u * c.x;
    (*o).slope += u * FOAM_CRUMB_RELIEF * (c.yz * jac) * fc * FOAM_LACE_TILE;
    (*o).variance += u * u * max(c.w - c.x * c.x, 0.0);
  }
}
// G bez drobků kousek směrem ke slunci (vlastní stín kopečků)
fn foam_lace_tap(pos: vec2f, offset: vec2f, big: f32, reach: f32) -> f32 {
  let oct = foam_lace_octave(big);
  let norm = sqrt((1.0 - FOAM_CRUMB * FOAM_CRUMB) / (oct.y * oct.y + (1.0 - oct.y) * (1.0 - oct.y)));
  let p = pos + foam_warp(pos) + offset;
  let texels = f32(textureDimensions(laceTex).x);
  var G = 0.0;
  for (var k = 0; k < 2; k++) {
    let v = norm * select(1.0 - oct.y, oct.y, k == 1);
    if (v <= 0.0) { continue; }
    let o = oct.x + f32(k);
    let f = exp2(-o) / FOAM_LACE_TILE;
    G += v * textureSampleLevel(laceTex, laceSamp, p * f + o * 0.37, log2(max(reach * big * f * texels, 1.0))).x;
  }
  return G;
}

struct FoamLook {
  white: f32,      // podíl pixelu: bílá jemná pěna
  film: f32,       //   průsvitné stěny bublin (závoj)
  slope: vec2f,    // sklon povrchu pěny (reliéf kopečků)
  occlusion: f32,  // podíl oblohy
  shadow: f32,     // vlastní stín kopečků
  T: f32,
};
// Pěna v bodě xz: density 0..2 (hustota z simulace), px = velikost pixelu na povrchu (m),
// useDrift = materiálové souřadnice ze simulace (jinak klidný vzor).
fn foamLook(xz: vec2f, density: f32, densSlope: vec2f, depth: f32, px: f32, useDrift: bool) -> FoamLook {
  var o: FoamLook;
  o.occlusion = 1.0;
  o.shadow = 1.0;
  if (density < 0.004) { return o; }
  var posA = xz;
  var posB = xz + vec2f(1.37, 2.71);
  var jacA = mat2x2f(1.0, 0.0, 0.0, 1.0);
  var jacB = jacA;
  var weightB = 0.0;
  if (useDrift) {
    let e = surfU.window.z;
    let d = torBil(driftTex, xz);
    let ddx = (torBil(driftTex, xz + vec2f(e, 0.0)) - torBil(driftTex, xz - vec2f(e, 0.0))) / (2.0 * e);
    let ddz = (torBil(driftTex, xz + vec2f(0.0, e)) - torBil(driftTex, xz - vec2f(0.0, e))) / (2.0 * e);
    posA = xz - d.xy;
    posB = xz - d.zw;
    jacA = mat2x2f(vec2f(1.0, 0.0) - ddx.xy, vec2f(0.0, 1.0) - ddz.xy);
    jacB = mat2x2f(vec2f(1.0, 0.0) - ddx.zw, vec2f(0.0, 1.0) - ddz.zw);
    weightB = surfU.drift.x;
  }
  let A = foam_strain(jacA);
  let B = foam_strain(jacB);
  var wB = foam_phase_weight(weightB, xz, A.y, B.y);
  let apart = length(posA - posB);
  if (apart < 0.0005 || !useDrift) { wB = 0.0; }
  let wA = 1.0 - wB;
  let corr = exp(-pow(apart / 0.112, 1.3));
  let nrm = 1.0 / sqrt(wA * wA + wB * wB + 2.0 * corr * wA * wB);
  let kA = wA * nrm * (1.0 - smoothstep(5.0, 13.0, A.x));
  let kB = wB * nrm * (1.0 - smoothstep(5.0, 13.0, B.x));
  var lace: FoamLace;
  lace.variance = max(1.0 - (kA * kA + kB * kB + 2.0 * corr * kA * kB), 0.0);
  if (kA > 0.0) { foam_lace_add(&lace, posA, jacA, A.x, kA, px); }
  if (kB > 0.0) { foam_lace_add(&lace, posB, jacB, B.x, kB, px); }
  let ratio = mix(A.y, B.y, wB);
  let calm = 1.0 / (1.0 + 0.4 * max(ratio - 2.0, 0.0));
  // poslední film stéká mezi shluky na písku
  let lacing = mix(1.12, 1.0, smoothstep(0.004, 0.05, depth));
  let pr = foam_profile(density, lacing);
  let T = pr.x - pr.y * lace.G;
  o.T = T;
  let spread = pr.y * sqrt(lace.variance);
  if (T + 3.0 * spread <= 0.0) { return o; }
  let lump = foam_lump(density);
  let gradT = (pr.z - pr.w * lace.G) * densSlope - pr.y * calm * lace.slope;
  o.slope = gradT * foam_relief_slope(T) - lump * calm * lace.slope;
  // průměr přes rozptyl tloušťky uvnitř pixelu (3 uzly Gauss-Hermite): náhrada tabulky odezvy ze Swash
  var white = 0.0;
  var film = 0.0;
  for (var k = 0; k < 3; k++) {
    let z = f32(k - 1) * 1.7320508;
    let w = select(0.6666667, 0.1666667, k != 1);
    let t = T + z * spread;
    let wh = foam_scatter(t);
    // jednotlivé bubliny a závoj: přibývají do T ≈ 0,5, pak je přikryje jemná pěna
    let bub = smoothstep(0.0, 0.5, t) * 0.55;
    white += w * wh;
    film += w * bub * (1.0 - wh);
  }
  o.white = white;
  o.film = film;
  // vlastní stín: stojí kopeček směrem ke slunci výš než sluneční paprsek?
  let L = g.sun_dir.xyz;
  let run = length(L.xz);
  if (T > 0.05 && run > 0.5 && L.y > 0.0) {
    let dir = L.xz / run;
    let rise = L.y / run;
    let here = foam_relief(pr.x - pr.y * lace.coarse, lace.coarse, lump);
    var block = 0.0;
    for (var k = 0; k < 2; k++) {
      let st = select(0.020, 0.055, k == 1);
      let reach = max(st * 0.45, px);
      var G = 0.0;
      if (kA > 0.0) { G += kA * foam_lace_tap(posA, jacA * dir * st, A.x, reach); }
      if (kB > 0.0) { G += kB * foam_lace_tap(posB, jacB * dir * st, B.x, reach); }
      let D = max(density + dot(densSlope, dir) * st, 0.0);
      let q = foam_profile(D, lacing);
      block = max(block, smoothstep(-0.10, 0.22, (foam_relief(q.x - q.y * G, G, foam_lump(D)) - here) * calm / st - rise));
    }
    o.shadow = 1.0 - 0.80 * block;
  }
  let solid = smoothstep(0.5, 1.0, T);
  o.occlusion = 1.0 - 0.28 * smoothstep(-1.2, 2.2, lace.G) * smoothstep(0.4, 1.0, T) - 0.12 * (1.0 - solid);
  return o;
}
// Jas pěny × pokrytí (premultiplied) a pokrytí v w. normal = hladina/písek pod pěnou.
fn foamShade(f: FoamLook, normal: vec3f, sunE: vec3f, skyE: vec3f) -> vec4f {
  let cov = clamp(f.white + f.film, 0.0, 1.0);
  if (cov <= 0.0) { return vec4f(0.0); }
  let L = g.sun_dir.xyz;
  let inv = 1.0 / PI;
  let se = sunE * f.shadow;
  // světlo putuje v jemné pěně milimetry, červené nejdál: měkký, lehce teplý přechod do stínu
  let n = normalize(normal - vec3f(f.slope.x, 0.0, f.slope.y));
  let nl = dot(n, L);
  let direct = 0.5 * (nl + sqrt(nl * nl + vec3f(0.024, 0.018, 0.013)));
  // albeda kalibrovaná tak, že plochá souvislá pěna je 1,3–1,7× jasnější než osvětlený suchý písek
  let white = vec3f(0.66, 0.655, 0.645) * inv * (se * direct + skyE * (f.occlusion * (0.5 + 0.5 * n.y)));
  // stěny bublin: film část světla propustí, přechod do stínu je mírný
  let nlf = max((nl + 0.15) / 1.15, 0.0);
  let filmC = vec3f(0.55, 0.545, 0.535) * inv * (se * nlf + skyE * (0.45 + 0.45 * n.y));
  return vec4f(white * f.white + filmC * f.film, cov);
}

fn sandAt(c: vec2i) -> f32 {
  let n = i32(sandU.window.w);
  return textureLoad(sandTex, vec2i(((c.x % n) + n) % n, ((c.y % n) + n) % n), 0).r;
}

// vlhkost písku ze simulace (0..1); mimo okno -1
fn sandMoist(p: vec2f) -> f32 {
  let cell = sandU.window.z;
  if (cell <= 0.0) { return -1.0; }
  let c = floor(p / cell);
  if (any(abs(c - sandU.window.xy) > vec2f(sandU.window.w * 0.5 - 3.0))) { return -1.0; }
  // bilineárně s ohnutím souřadnic: hranice mokrého písku sleduje buňky vody (10 cm) – bez ohnutí má schody
  let n = i32(sandU.window.w);
  let wq = p + (vec2f(noise2(p * 5.0), noise2(p * 5.0 + 17.0)) - 0.5) * 0.16 + (vec2f(noise2(p * 23.0 + 3.0), noise2(p * 23.0 + 9.0)) - 0.5) * 0.04;
  let g2 = wq / cell - 0.5;
  let ci = vec2i(floor(g2));
  let f = g2 - floor(g2);
  var m = 0.0;
  for (var k = 0; k < 4; k++) {
    let q = ci + vec2i(k & 1, k >> 1);
    let w = select(1.0 - f.x, f.x, (k & 1) == 1) * select(1.0 - f.y, f.y, (k >> 1) == 1);
    m += textureLoad(sandTex, vec2i(((q.x % n) + n) % n, ((q.y % n) + n) % n), 0).g * w;
  }
  return m;
}

fn sandH(p: vec2f) -> f32 {
  let cell = sandU.window.z;
  let g2 = p / cell - 0.5;
  let c = vec2i(floor(g2));
  let f = g2 - floor(g2);
  // hladká (smoothstep) interpolace mezi buňkami – bez zubatých hran otisku
  let u = f * f * (3.0 - 2.0 * f);
  return mix(mix(sandAt(c), sandAt(c + vec2i(1, 0)), u.x), mix(sandAt(c + vec2i(0, 1)), sandAt(c + vec2i(1, 1)), u.x), u.y);
}

// odchylka výšky písku a její gradient (centrální diference); mimo okno nula
fn sandDeform(p: vec2f) -> vec3f {
  let cell = sandU.window.z;
  if (cell <= 0.0) { return vec3f(0.0); }
  let c = floor(p / cell);
  let half = sandU.window.w * 0.5 - 3.0;
  if (any(abs(c - sandU.window.xy) > vec2f(half))) { return vec3f(0.0); }
  let h = sandH(p);
  if (h == 0.0 && sandH(p + vec2f(cell, 0.0)) == 0.0 && sandH(p + vec2f(0.0, cell)) == 0.0) { return vec3f(0.0); }
  let e = cell * 0.5;
  let dx = (sandH(p + vec2f(e, 0.0)) - sandH(p - vec2f(e, 0.0))) / (2.0 * e);
  let dz = (sandH(p + vec2f(0.0, e)) - sandH(p - vec2f(0.0, e))) / (2.0 * e);
  return vec3f(h, dx, dz);
}

fn shadowPcf(c: vec4f, layer: i32, bias: f32) -> f32 {
  let uv = c.xy * vec2f(0.5, -0.5) + 0.5;
  let ts = 1.0 / f32(textureDimensions(shadowTex).x);
  var s = 0.0;
  for (var y = -1; y <= 1; y++) {
    for (var x = -1; x <= 1; x++) {
      s += textureSampleCompareLevel(shadowTex, shadowSamp, uv + vec2f(f32(x), f32(y)) * ts, layer, c.z - bias);
    }
  }
  return s / 9.0;
}

// Měkké stíny s fyzikálním polostínem (PCSS, Fernando 2005): průměrná hloubka blokujících listů ->
// šířka polostínu = vzdálenost listu nad povrchem × úhlový průměr Slunce (0,53°, tan = 0,00925).
// Mezery v listí tak vrhají kulaté „sluneční prasátka“, blízko kmene jsou stíny ostré, od koruny měkké.
var<private> gPix: vec2f;
// pixel s pěnou unášenou proudem: TAA ho nesmí dlouho průměrovat (jinak se krajka rozmaže do pruhů)
var<private> gMove: f32;
// prokládaný gradientní šum (Jimenez 2014) posouvaný po snímcích – TAA ho zprůměruje
fn ign(k: f32) -> f32 {
  let p = gPix + vec2f(5.588238, 3.1416) * (g.world.w + k * 17.0);
  return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715))));
}
fn shadowPcss(c: vec4f, uv: vec2f, bias: f32) -> f32 {
  let dims = vec2f(textureDimensions(shadowTex));
  let texel = su.p1.x;            // m na texel
  let zr = c.z - bias;
  let rot = ign(3.0) * 6.2832;
  // hledání blokujících (do ~25 cm)
  var bsum = 0.0;
  var bn = 0.0;
  for (var i = 0; i < 8; i++) {
    let a = f32(i) * 2.39996 + rot;
    let r = sqrt((f32(i) + 0.5) / 8.0) * 7.0;
    let q = vec2i((uv + vec2f(cos(a), sin(a)) * r / dims) * dims);
    let d = textureLoad(shadowTex, clamp(q, vec2i(0), vec2i(dims) - 1), 1, 0);
    if (d < zr) { bsum += d; bn += 1.0; }
  }
  if (bn < 0.5) { return 1.0; }
  let dz = (zr - bsum / bn) * 699.0;                 // m mezi listem a povrchem
  let rad = clamp(dz * 0.00925 * 0.5 / texel, 0.8, 9.0); // poloměr polostínu v texelech
  var s = 0.0;
  for (var i = 0; i < 12; i++) {
    let a = f32(i) * 2.39996 + rot;
    let r = sqrt((f32(i) + 0.5) / 12.0) * rad;
    s += textureSampleCompareLevel(shadowTex, shadowSamp, uv + vec2f(cos(a), sin(a)) * r / dims, 1, zr);
  }
  return s / 12.0;
}

// stín od vegetace: blízká kaskáda (texel ~3,5 cm), jinak ostrovní (0,5 m); listí propouští část světla
fn vegShadow(p: vec3f) -> f32 {
  if (su.p0.z < 0.5) { return 1.0; }
  var lit = 1.0;
  let c1 = su.vp1 * vec4f(p, 1.0);
  let uv1 = c1.xy * vec2f(0.5, -0.5) + 0.5;
  if (su.p1.z > 0.5 && all(uv1 > vec2f(0.02)) && all(uv1 < vec2f(0.98)) && c1.z < 1.0) {
    lit = shadowPcss(c1, uv1, su.p1.y);
    // plynulý přechod ke vzdálené kaskádě u okraje
    let edge = smoothstep(0.85, 0.98, max(abs(uv1.x - 0.5), abs(uv1.y - 0.5)) * 2.0);
    if (edge > 0.0) {
      let c0 = su.vp0 * vec4f(p, 1.0);
      lit = mix(lit, shadowPcf(c0, 0, su.p0.y), edge);
    }
  } else {
    let c0 = su.vp0 * vec4f(p, 1.0);
    let uv0 = c0.xy * vec2f(0.5, -0.5) + 0.5;
    if (any(uv0 < vec2f(0.0)) || any(uv0 > vec2f(1.0)) || c0.z > 1.0) { return 1.0; }
    lit = shadowPcf(c0, 0, su.p0.y);
  }
  return mix(0.12, 1.0, lit);
}

const FAR: f32 = 60000.0;
const TERRAIN_TOP: f32 = 45.0;
const CLOUD_BASE: f32 = 1400.0;
const CLOUD_TOP: f32 = 3200.0;
const EARTH_R: f32 = 6360000.0;
const ATMO_R: f32 = 6420000.0;
const RAY_B: vec3f = vec3f(5.802e-6, 13.558e-6, 33.1e-6);
const MIE_S: f32 = 3.996e-6;
const MIE_E: f32 = 4.44e-6;
const OZONE: vec3f = vec3f(0.650e-6, 1.881e-6, 0.085e-6);
// voda: absorpce a rozptyl (1/m), čistá tropická voda
const W_ABS: vec3f = vec3f(0.42, 0.065, 0.028);
const W_SCA: vec3f = vec3f(0.006, 0.008, 0.012);

// ---------------------------------------------------------------- šum
// Celočíselný hash PCG (Jarzynski & Olano 2020) nad bity floatu: stabilní i pro velké souřadnice
// (dřívější fract(p * 0.1031) ztrácel přesnost a dělal blokové vzory daleko od středu světa).
fn pcg(v: u32) -> u32 {
  let s = v * 747796405u + 2891336453u;
  let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
  return (w >> 22u) ^ w;
}
fn hash12(p: vec2f) -> f32 {
  let b = bitcast<vec2u>(p + vec2f(0.0));
  return f32(pcg(pcg(b.x) ^ b.y) >> 8u) / 16777216.0;
}
fn hash13(q: vec3f) -> f32 {
  let b = bitcast<vec3u>(q + vec3f(0.0));
  return f32(pcg(pcg(pcg(b.x) ^ b.y) ^ b.z) >> 8u) / 16777216.0;
}
fn noise2(p: vec2f) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash12(i), hash12(i + vec2f(1.0, 0.0)), u.x),
             mix(hash12(i + vec2f(0.0, 1.0)), hash12(i + vec2f(1.0, 1.0)), u.x), u.y);
}
fn noise3(p: vec3f) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  let a = mix(hash13(i), hash13(i + vec3f(1.0, 0.0, 0.0)), u.x);
  let b = mix(hash13(i + vec3f(0.0, 1.0, 0.0)), hash13(i + vec3f(1.0, 1.0, 0.0)), u.x);
  let c = mix(hash13(i + vec3f(0.0, 0.0, 1.0)), hash13(i + vec3f(1.0, 0.0, 1.0)), u.x);
  let d = mix(hash13(i + vec3f(0.0, 1.0, 1.0)), hash13(i + vec3f(1.0, 1.0, 1.0)), u.x);
  return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}
fn fbm2(p0: vec2f, oct: i32) -> f32 {
  var p = p0;
  var s = 0.0;
  var a = 0.5;
  var n = 0.0;
  for (var i = 0; i < oct; i++) {
    s += noise2(p) * a;
    n += a;
    a *= 0.5;
    p = vec2f(p.x * 1.6 - p.y * 1.2, p.x * 1.2 + p.y * 1.6) + vec2f(3.1, -1.7);
  }
  return s / n;
}
fn fbm3(p0: vec3f, oct: i32) -> f32 {
  var p = p0;
  var s = 0.0;
  var a = 0.5;
  var n = 0.0;
  for (var i = 0; i < oct; i++) {
    s += noise3(p) * a;
    n += a;
    a *= 0.5;
    p = p * 2.03 + vec3f(1.7, -3.1, 2.3);
  }
  return s / n;
}

// ---------------------------------------------------------------- terén
fn hload(x: i32, z: i32) -> vec2f {
  let n = i32(g.world.y);
  return textureLoad(terrainTex, vec2i(clamp(x, 0, n - 1), clamp(z, 0, n - 1)), 0).rg;
}
fn terr(xz: vec2f) -> vec2f {
  let n = g.world.y;
  let gp = (xz / g.world.x + 0.5) * n - 0.5;
  if (gp.x < 0.0 || gp.y < 0.0 || gp.x > n - 1.0 || gp.y > n - 1.0) {
    return vec2f(-30.0, 0.0);
  }
  let i = vec2i(floor(gp));
  let f = gp - floor(gp);
  let a = hload(i.x, i.y);
  let b = hload(i.x + 1, i.y);
  let c = hload(i.x, i.y + 1);
  let d = hload(i.x + 1, i.y + 1);
  return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}
fn th(xz: vec2f) -> f32 {
  return terr(xz).x;
}
fn tnormal(xz: vec2f) -> vec3f {
  let e = g.world.x / g.world.y;
  let hx = th(xz + vec2f(e, 0.0)) - th(xz - vec2f(e, 0.0));
  let hz = th(xz + vec2f(0.0, e)) - th(xz - vec2f(0.0, e));
  return normalize(vec3f(-hx, 2.0 * e, -hz));
}

// Mikrogeometrie písku (skutečný reliéf zblízka): větrné čeřiny s asymetrickým profilem
// (pozvolná návětrná a strmá závětrná strana, vlnová délka ~10 cm, výška ~7 mm, rozvětvené
// fázovým šumem) a drobné nerovnosti zrn. Na skále a pod hlubší vodou se neuplatní.
fn microH(p: vec2f) -> f32 {
  // Větrné čeřiny (vlnová délka 7–14 cm, výška ~5 mm) jen ve skvrnách suchého písku nad dosahem vln,
  // klikaté a větvené (silné prohnutí fáze); jinde ušlapaný povrch: nepravidelné důlky a hrbolky.
  // Mokrý písek v dosahu vln je hladký, uhlazený stékající vodou.
  let hgt = terr(p).x;
  let dry = smoothstep(0.7, 1.4, hgt);
  let wd = vec2f(0.765, 0.644); // převládající pasát
  let along = dot(p, wd);
  let warp = noise2(p * 0.9) * 1.2 + noise2(p * 3.3) * 0.35 + noise2(p * 7.0) * 0.08;
  let wl = 0.1 * (0.75 + 0.5 * noise2(p * 0.5 + 3.0));
  let f = fract(along / wl + warp * 3.0);
  let prof = select(f / 0.72, (1.0 - f) / 0.28, f > 0.72);
  let field = smoothstep(0.42, 0.68, noise2(p * 0.28 + 11.0) * 0.75 + noise2(p * 1.1) * 0.25);
  let rip = (prof - 0.5) * 0.006 * field * dry;
  // ušlapaný a navátý povrch (stopy rozpadlé větrem, drobné kupky)
  let trod = (noise2(p * 7.0 + 2.0) - 0.5) * 0.006 * (0.3 + 0.7 * dry) * (1.0 - 0.6 * field);
  let bumps = (noise2(p * 18.0) - 0.5) * 0.0025 + (noise2(p * 55.0) - 0.5) * 0.001;
  return rip + trod + bumps * (0.4 + 0.6 * dry);
}
// výška terénu včetně mikrogeometrie (váha `w` podle vzdálenosti) a deformace písku (stopy, nory)
fn thd(xz: vec2f, w: f32) -> f32 {
  let t2 = terr(xz);
  var h = t2.x;
  if (w > 0.0) {
    // čeřiny jen na holém pohyblivém písku: ne na skále ani pod porostem (kořeny písek zpevní)
    let cov = textureSampleLevel(groundTex, skySamp, xz / g.world.x + 0.5, 0.0);
    let bare = (1.0 - smoothstep(0.2, 0.5, t2.y)) * (1.0 - smoothstep(0.15, 0.5, max(cov.r, cov.b)) * step(0.1, t2.x));
    h += w * microH(xz) * bare;
    h += sandDeform(xz).x;
  }
  return h;
}

fn traceTerrain(ro: vec3f, rd: vec3f, tmax: f32) -> f32 {
  var t = 0.0;
  if (ro.y > TERRAIN_TOP) {
    if (rd.y >= 0.0) { return -1.0; }
    t = (ro.y - TERRAIN_TOP) / -rd.y;
  }
  var lt = t;
  for (var i = 0; i < 220; i++) {
    if (t > tmax) { return -1.0; }
    let p = ro + rd * t;
    if (rd.y > 0.0 && p.y > TERRAIN_TOP) { return -1.0; }
    // zblízka (do ~12 m od kamery) skutečná mikrogeometrie a otisky v písku
    let cd = length(p - g.cam_pos.xyz);
    let w = 1.0 - smoothstep(7.0, 12.0, cd);
    let h = p.y - thd(p.xz, w);
    if (h < 0.0) {
      var a = lt;
      var b = t;
      for (var k = 0; k < 8; k++) {
        let m = (a + b) * 0.5;
        let pm = ro + rd * m;
        if (pm.y - thd(pm.xz, w) < 0.0) { b = m; } else { a = m; }
      }
      return b;
    }
    lt = t;
    t += max(h * 0.4, select(0.015 + t * 0.0015, 0.004 + t * 0.001, w > 0.0 && h < 0.05));
  }
  return -1.0;
}

fn terrainShadow(p: vec3f, L: vec3f) -> f32 {
  if (L.y < -0.01) { return 0.0; }
  var res = 1.0;
  var t = 0.25;
  for (var i = 0; i < 48; i++) {
    let q = p + L * t;
    if (q.y > TERRAIN_TOP) { break; }
    let h = q.y - th(q.xz);
    if (h < 0.0) { return 0.0; }
    res = min(res, 110.0 * h / t); // polostín ~ úhlový průměr Slunce 0,53° (k ≈ 1/tan 0,27° ≈ 215, zmírněno kvůli vzorkování)
    t += max(h * 0.5, 0.1 + t * 0.05);
    if (t > 500.0) { break; }
  }
  return clamp(res, 0.0, 1.0);
}


// ---------------------------------------------------------------- palmy (SDF, mřížka 32x32 buněk po 32 m)
const PG: i32 = 32;
const PCS: f32 = 32.0;
const PPC: u32 = 8u; // 1 + 7 indexů na buňku
// horní hranice vrstvy palem: terén do ~45 m + palma 13 m + koruna
const PALM_TOP: f32 = 64.0;

// x = vzdálenost, y = materiál (1 kmen, 2 list, 3 kokos)
fn palmSDF(q: vec3f, h: f32, lean: vec2f, seed: f32, flen: f32) -> vec2f {
  let ty = clamp(q.y / h, 0.0, 1.0);
  let c = vec3f(lean.x * ty * ty * h, ty * h, lean.y * ty * ty * h);
  let r = 0.21 * (1.0 - 0.38 * ty) + 0.012 * sin(q.y * 10.0) + 0.05 * smoothstep(0.12, 0.0, ty);
  var dt = length((q - c).xz) - r;
  dt = max(dt, -q.y);
  dt = max(dt, q.y - h) * 0.75;
  var res = vec2f(dt, 1.0);
  let top = vec3f(lean.x * h, h, lean.y * h);
  let p = q - top;
  // kokosy pod korunou
  let cn = length(p + vec3f(0.0, 0.35, 0.0)) - 0.42;
  if (cn < res.x) { res = vec2f(cn, 3.0); }
  // listy: polární opakování 10 listů
  let n = 10.0;
  let sector = 2.0 * PI / n;
  let a = atan2(p.z, p.x) + seed;
  let ia = round(a / sector);
  let ang = ia * sector - seed;
  let ca = cos(ang);
  let sa = sin(ang);
  let lx = p.x * ca + p.z * sa;
  let lz = -p.x * sa + p.z * ca;
  let hv = hash12(vec2f(ia, seed * 7.0));
  let fl = flen * (0.8 + 0.35 * hv);
  let droop = 0.1 + 0.1 * hv;
  let x = clamp(lx, 0.0, fl);
  let yc = 0.42 * x - droop * x * x - 0.42 * abs(lz);
  let w = 0.62 * sin(PI * x / fl) + 0.05;
  let dy = abs(p.y - yc) - 0.035;
  let dz = abs(lz) - w;
  let dx = max(lx - fl, -lx);
  let df = max(max(dy, dz), dx) * 0.5;
  if (df < res.x) { res = vec2f(df, 2.0); }
  return res;
}

fn palmLocal(i: u32, wp: vec3f) -> vec2f {
  let a = palms[i * 2u];
  let b = palms[i * 2u + 1u];
  return palmSDF(wp - a.xyz, a.w, b.xy, b.z, b.w);
}

fn palmBound(i: u32) -> vec4f {
  let a = palms[i * 2u];
  let b = palms[i * 2u + 1u];
  let c = a.xyz + vec3f(b.x * a.w * 0.5, a.w * 0.62, b.y * a.w * 0.5);
  return vec4f(c, a.w * 0.55 + b.w + 0.3);
}

fn sphereHit(ro: vec3f, rd: vec3f, s: vec4f) -> vec2f {
  let oc = ro - s.xyz;
  let b = dot(oc, rd);
  let c = dot(oc, oc) - s.w * s.w;
  let h = b * b - c;
  if (h < 0.0) { return vec2f(1e9, -1e9); }
  let sq = sqrt(h);
  return vec2f(-b - sq, -b + sq);
}

// x = t (nebo -1), y = materiál, z = index palmy
fn tracePalms(ro: vec3f, rd: vec3f, tmax: f32, shadow: bool) -> vec3f {
  var best = tmax;
  var mat = 0.0;
  var bi = 0.0;
  var t0 = 0.0;
  var t1 = tmax;
  if (abs(rd.y) > 1e-5) {
    let ta = (-1.0 - ro.y) / rd.y;
    let tb = (PALM_TOP - ro.y) / rd.y;
    t0 = max(t0, min(ta, tb));
    t1 = min(t1, max(ta, tb));
  } else if (ro.y < -1.0 || ro.y > PALM_TOP) {
    return vec3f(-1.0, 0.0, 0.0);
  }
  if (t0 >= t1) { return vec3f(-1.0, 0.0, 0.0); }
  let org = -g.world.x * 0.5;
  let p0 = ro + rd * t0;
  var cell = vec2i(floor((p0.xz - org) / PCS));
  let stp = vec2i(select(vec2i(-1), vec2i(1), rd.xz > vec2f(0.0)));
  let inv = 1.0 / max(abs(rd.xz), vec2f(1e-6));
  let nb = (vec2f(cell) + select(vec2f(0.0), vec2f(1.0), rd.xz > vec2f(0.0))) * PCS + org;
  var tn = t0 + abs(nb - p0.xz) * inv;
  let td = PCS * inv;
  var tc = t0;
  for (var it = 0; it < 40; it++) {
    if (tc > min(t1, best)) { break; }
    if (cell.x >= 0 && cell.y >= 0 && cell.x < PG && cell.y < PG) {
      let base = u32(cell.y * PG + cell.x) * PPC;
      let cnt = palmCells[base];
      for (var k = 0u; k < cnt; k++) {
        let pi = palmCells[base + 1u + k];
        let sh = sphereHit(ro, rd, palmBound(pi));
        var t = max(sh.x, t0);
        let te = min(sh.y, best);
        if (t >= te) { continue; }
        for (var s = 0; s < 72; s++) {
          let d = palmLocal(pi, ro + rd * t);
          if (d.x < 0.002 + t * 0.0008) {
            if (t < best) { best = t; mat = d.y; bi = f32(pi); }
            break;
          }
          t += d.x;
          if (t > te) { break; }
        }
        if (shadow && mat > 0.0) { return vec3f(best, mat, bi); }
      }
    } else if ((cell.x < 0 && stp.x < 0) || (cell.y < 0 && stp.y < 0) || (cell.x >= PG && stp.x > 0) || (cell.y >= PG && stp.y > 0)) {
      break;
    }
    if (best < min(tn.x, tn.y)) { break; }
    if (tn.x < tn.y) {
      tc = tn.x;
      tn.x += td.x;
      cell.x += stp.x;
    } else {
      tc = tn.y;
      tn.y += td.y;
      cell.y += stp.y;
    }
  }
  if (mat > 0.0) { return vec3f(best, mat, bi); }
  return vec3f(-1.0, 0.0, 0.0);
}

// stín od palem: listy propouštějí část světla
fn palmShadow(p: vec3f, L: vec3f) -> f32 {
  // palmy jako geometrie: stín dává stínová mapa vegetace
  if (su.p0.w > 0.5) { return 1.0; }
  let h = tracePalms(p, L, 120.0, true);
  if (h.x < 0.0) { return 1.0; }
  if (h.y > 1.5 && h.y < 2.5) { return 0.22; }
  return 0.0;
}

fn palmNormal(i: u32, p: vec3f) -> vec3f {
  let e = vec2f(0.004, -0.004);
  return normalize(e.xyy * palmLocal(i, p + e.xyy).x + e.yyx * palmLocal(i, p + e.yyx).x
                 + e.yxy * palmLocal(i, p + e.yxy).x + e.xxx * palmLocal(i, p + e.xxx).x);
}

// ---------------------------------------------------------------- volné kameny (max 32, hrubou silou)

// ---------------------------------------------------------------- stromy, keře, pandány, mangrovy (SDF podle formy)
// Instance: v0 = (pata xyz, výška), v1 = (náklon x, z, poloměr koruny, poloměr kmene),
// v2 = (barva listu rgb, propustnost), v3 = (barva kůry rgb, forma: 1 strom, 2 keř, 3 pandán, 4 mangrove),
// v4 = (seed, podíl výšky, kde začíná koruna, zploštění koruny, 0)
const QG: i32 = 64;
const QCS: f32 = 16.0;
const QPC: u32 = 25u; // 1 + 24 indexů na buňku
const PLANT_TOP: f32 = 70.0;

fn smin(a: f32, b: f32, k: f32) -> f32 {
  let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
  return mix(b, a, h) - k * h * (1.0 - h);
}
fn sdCapsule(p: vec3f, a: vec3f, b: vec3f, r: f32) -> f32 {
  let pa = p - a;
  let ba = b - a;
  let h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
  return length(pa - ba * h) - r;
}
fn sdEllipsoid(p: vec3f, r: vec3f) -> f32 {
  let k0 = length(p / r);
  let k1 = length(p / (r * r));
  return k0 * (k0 - 1.0) / max(k1, 1e-5);
}

// x = vzdálenost, y = materiál (1 kmen/kořeny, 2 koruna)
fn plantSDF(i: u32, wp: vec3f, detail: bool) -> vec2f {
  let v0 = plants[i * 5u];
  let v1 = plants[i * 5u + 1u];
  let v3 = plants[i * 5u + 3u];
  let v4 = plants[i * 5u + 4u];
  let q = wp - v0.xyz;
  let h = v0.w;
  let cr = v1.z;
  let tr = max(v1.w, h * 0.016);
  let form = v3.w;
  let seed = v4.x;
  let lean = v1.xy;
  let top = vec3f(lean.x * h, h, lean.y * h);
  var res = vec2f(1e9, 0.0);
  // kmen (kromě keřů): zakřivená osa jako u palem, aproximovaná dvěma kapslemi
  let cb = v4.y; // začátek koruny
  if (form != 2.0) {
    let ym = h * cb;
    let mid = vec3f(lean.x * h * 0.25 * cb, ym * 0.5, lean.y * h * 0.25 * cb);
    let up = vec3f(lean.x * h * cb * cb, ym, lean.y * h * cb * cb);
    var dt = min(sdCapsule(q, vec3f(0.0, -0.3, 0.0), mid, tr), sdCapsule(q, mid, up + (top - up) * 0.4, tr * 0.7));
    if (form == 3.0 || form == 4.0) {
      // opěrné (pandán) / chůdovité (mangrove) kořeny: 5 kapslí od kmene šikmo k zemi
      let rh = select(1.3, h * 0.3, form == 4.0);
      let rr = select(0.9, cr * 0.55, form == 4.0);
      for (var k = 0; k < 5; k++) {
        let a = f32(k) * 1.2566 + seed;
        let foot = vec3f(cos(a) * rr, -0.2, sin(a) * rr);
        dt = min(dt, sdCapsule(q, vec3f(lean.x * h * 0.05, rh, lean.y * h * 0.05), foot, tr * 0.35));
      }
    }
    res = vec2f(dt, 1.0);
  }
  // koruna: elipsoid + shluky (květákovitá silueta), u keře polokoule na zemi
  let fl = v4.z;
  var cc: vec3f;
  var rad: vec3f;
  if (form == 2.0) {
    cc = vec3f(0.0, h * 0.35, 0.0);
    rad = vec3f(cr, h * 0.75, cr);
  } else if (form == 3.0) {
    cc = top + vec3f(0.0, -0.3, 0.0);
    rad = vec3f(cr * 0.8, cr * 0.45, cr * 0.8);
  } else {
    let ch = h * (1.0 - cb);
    // výška koruny omezená jejím poloměrem (žádné sloupy), zploštění podle architektury
    let ry = max(min(ch * 0.5, cr * 0.75) * fl, 0.5);
    cc = top + vec3f(0.0, -ry * 0.8, 0.0);
    rad = vec3f(cr, ry, cr);
  }
  let pc = q - cc;
  // obal koruny slouží jen k rychlému odmítnutí; samotnou korunu tvoří shluky listoví s mezerami
  var dc = sdEllipsoid(pc, rad * 1.05);
  if (dc < 0.8) {
    let rm = max(rad.x, rad.y);
    let nk = select(10, 7, form == 2.0);
    var dk = 1e9;
    for (var k = 0; k < nk; k++) {
      let hk = vec3f(hash12(vec2f(seed * 17.0, f32(k))), hash12(vec2f(seed * 5.3, f32(k) + 9.0)), hash12(vec2f(seed * 2.1, f32(k) + 4.0)));
      // rovnoměrně v objemu elipsoidu, víc u horního a vnějšího okraje (listy rostou za světlem)
      let a = hk.x * 6.2832;
      let rr = sqrt(0.25 + 0.75 * hk.y);
      let yy = (hk.z * 1.6 - 0.6);
      let o = vec3f(cos(a) * rr * rad.x * 0.62, yy * rad.y * 0.55, sin(a) * rr * rad.z * 0.62);
      let r = rm * (0.26 + 0.14 * hk.y);
      dk = smin(dk, sdEllipsoid(pc - o, vec3f(r, r * 0.75, r)), rm * 0.08);
    }
    dc = dk;
    // hlavní větve od kmene do koruny (u stromů a mangrovů)
    if (form == 1.0 || form == 4.0) {
      let fork = vec3f(lean.x * h * cb * cb, h * cb, lean.y * h * cb * cb) - cc;
      var db = 1e9;
      for (var k = 0; k < 4; k++) {
        let a = f32(k) * 1.5708 + seed * 2.0;
        let tip = vec3f(cos(a) * rad.x * 0.6, rad.y * 0.1, sin(a) * rad.z * 0.6);
        db = min(db, sdCapsule(pc, fork, tip, tr * 0.45));
      }
      if (db < res.x) { res = vec2f(db, 1.0); }
    }
    // nepravidelný okraj listoví jen blízko povrchu
    if (detail && dc < 0.7) {
      dc += (noise3(wp * 1.9 + seed) - 0.5) * 0.7 + (noise3(wp * 5.3) - 0.5) * 0.25;
    }
  }
  if (form == 2.0) { dc = max(dc, -q.y - 0.05); }
  if (dc < res.x) { res = vec2f(dc, 2.0); }
  return res;
}

fn plantBound(i: u32) -> vec4f {
  let v0 = plants[i * 5u];
  let v1 = plants[i * 5u + 1u];
  let c = v0.xyz + vec3f(v1.x * v0.w * 0.6, v0.w * 0.55, v1.y * v0.w * 0.6);
  return vec4f(c, max(v0.w * 0.6, v1.z) + v1.z * 0.4 + 0.6);
}

// x = t (nebo -1), y = materiál, z = index
fn tracePlants(ro: vec3f, rd: vec3f, tmax: f32, shadow: bool) -> vec3f {
  // dočasné SDF tvary stromů a keřů – jen ladicí náhled rozmístění (klávesa V), výchozí vypnuto
  if (g.misc.z < 1.5) { return vec3f(-1.0, 0.0, 0.0); }
  var best = tmax;
  var mat = 0.0;
  var bi = 0.0;
  var t0 = 0.0;
  var t1 = tmax;
  if (abs(rd.y) > 1e-5) {
    let ta = (-1.5 - ro.y) / rd.y;
    let tb = (PLANT_TOP - ro.y) / rd.y;
    t0 = max(t0, min(ta, tb));
    t1 = min(t1, max(ta, tb));
  } else if (ro.y < -1.5 || ro.y > PLANT_TOP) {
    return vec3f(-1.0, 0.0, 0.0);
  }
  if (t0 >= t1) { return vec3f(-1.0, 0.0, 0.0); }
  let org = -g.world.x * 0.5;
  let p0 = ro + rd * t0;
  var cell = vec2i(floor((p0.xz - org) / QCS));
  let stp = vec2i(select(vec2i(-1), vec2i(1), rd.xz > vec2f(0.0)));
  let inv = 1.0 / max(abs(rd.xz), vec2f(1e-6));
  let nb = (vec2f(cell) + select(vec2f(0.0), vec2f(1.0), rd.xz > vec2f(0.0))) * QCS + org;
  var tn = t0 + abs(nb - p0.xz) * inv;
  let td = QCS * inv;
  var tc = t0;
  for (var it = 0; it < 80; it++) {
    if (tc > min(t1, best)) { break; }
    if (cell.x >= 0 && cell.y >= 0 && cell.x < QG && cell.y < QG) {
      let base = u32(cell.y * QG + cell.x) * QPC;
      let cnt = plantCells[base];
      for (var k = 0u; k < cnt; k++) {
        let pi = plantCells[base + 1u + k];
        let sh = sphereHit(ro, rd, plantBound(pi));
        var t = max(sh.x, t0);
        let te = min(sh.y, best);
        if (t >= te) { continue; }
        for (var s = 0; s < 48; s++) {
          let d = plantSDF(pi, ro + rd * t, !shadow && t < 80.0);
          if (d.x < 0.004 + t * 0.001) {
            if (t < best) { best = t; mat = d.y; bi = f32(pi); }
            break;
          }
          t += d.x * 0.8;
          if (t > te) { break; }
        }
        if (shadow && mat > 0.0) { return vec3f(best, mat, bi); }
      }
    } else if ((cell.x < 0 && stp.x < 0) || (cell.y < 0 && stp.y < 0) || (cell.x >= QG && stp.x > 0) || (cell.y >= QG && stp.y > 0)) {
      break;
    }
    if (best < min(tn.x, tn.y)) { break; }
    if (tn.x < tn.y) {
      tc = tn.x;
      tn.x += td.x;
      cell.x += stp.x;
    } else {
      tc = tn.y;
      tn.y += td.y;
      cell.y += stp.y;
    }
  }
  if (mat > 0.0) { return vec3f(best, mat, bi); }
  return vec3f(-1.0, 0.0, 0.0);
}

// stín od rostlin: koruna propouští část světla (mezery v listoví + průsvit listů)
fn plantShadow(p: vec3f, L: vec3f) -> f32 {
  let h = tracePlants(p, L, 40.0, true);
  if (h.x < 0.0) { return 1.0; }
  if (h.y > 1.5) {
    let tr = plants[u32(h.z) * 5u + 2u].w;
    return 0.12 + 0.25 * tr;
  }
  return 0.0;
}

fn plantNormal(i: u32, p: vec3f) -> vec3f {
  let e = vec2f(0.01, -0.01);
  return normalize(e.xyy * plantSDF(i, p + e.xyy, true).x + e.yyx * plantSDF(i, p + e.yyx, true).x
                 + e.yxy * plantSDF(i, p + e.yxy, true).x + e.xxx * plantSDF(i, p + e.xxx, true).x);
}

fn shadePlant(p: vec3f, rd: vec3f, mat: f32, idx: u32) -> vec3f {
  var n = plantNormal(idx, p);
  let v0 = plants[idx * 5u];
  let v2 = plants[idx * 5u + 2u];
  let v3 = plants[idx * 5u + 3u];
  let leaf = mat > 1.5;
  let ang = atan2(p.z - v0.z, p.x - v0.x);
  var albedo = v3.rgb * (0.6 + 0.3 * noise2(vec2f(ang * 9.0, p.y * 1.5)) + 0.2 * noise2(vec2f(ang * 30.0, p.y * 8.0)));
  if (leaf) {
    // pestrost listoví: světlé mladé listy na povrchu, tmavší a žlutavější uvnitř
    let var1 = noise3(p * 1.7 + v0.x);
    albedo = v2.rgb * (0.7 + 0.6 * var1) * mix(vec3f(1.0), vec3f(1.25, 1.1, 0.7), 0.25 * noise3(p * 0.6));
  }
  let L = g.sun_dir.xyz;
  let ndl = dot(n, L);
  var sh = 0.0;
  if (g.sun_e.g > 0.0) {
    sh = terrainShadow(p + n * 0.05, L) * cloudShadow(p);
    if (sh > 0.01) { sh *= palmShadow(p + n * 0.1, L) * plantShadow(p + n * 0.12 + L * 0.2, L); }
  }
  // okluze uvnitř koruny: spodní a vnitřní listy dostanou méně oblohy
  var ao = 0.8;
  if (leaf) {
    let rel = clamp((p.y - v0.y) / max(v0.w, 0.5), 0.0, 1.0);
    ao = 0.35 + 0.65 * rel * (0.6 + 0.4 * max(n.y, 0.0));
  }
  var direct = max(ndl, 0.0);
  if (leaf) { direct += max(-ndl, 0.0) * v2.w * 1.2; } // difuzní průsvit listů proti slunci
  var col = albedo / PI * (g.sun_e.rgb * sh * direct + g.moon_e.rgb * max(ndl, 0.0) + g.sky_amb.rgb * (0.5 + 0.5 * n.y) * ao);
  if (leaf) {
    let hh = normalize(L - rd);
    col += g.sun_e.rgb * sh * max(ndl, 0.0) * pow(max(dot(n, hh), 0.0), 24.0) * 0.03;
  }
  return col;
}

fn qrot(q: vec4f, v: vec3f) -> vec3f {
  let t = 2.0 * cross(q.xyz, v);
  return v + q.w * t + cross(q.xyz, t);
}

// ---------------------------------------------------------------- balvany (čedič)
// Tvar: rotovaný elipsoid oříznutý 6 lomovými rovinami (hranaté lomové plochy, mírně zaoblené
// hrany), zblízka fraktální nerovnosti, pukliny a póry jako skutečná geometrie (ne textura).
const BG: i32 = 64;
const BCS: f32 = 16.0;
const BPC: u32 = 9u;

fn bhash(seed: f32, k: f32) -> f32 {
  let v = sin(seed * 12.9898 + k * 78.233) * 43758.5453;
  return v - floor(v);
}
fn smax(a: f32, b: f32, k: f32) -> f32 {
  let h = clamp(0.5 - 0.5 * (b - a) / k, 0.0, 1.0);
  return mix(b, a, h) + k * h * (1.0 - h);
}
fn boulderLocal(i: u32, wp: vec3f) -> vec3f {
  let a = boulders[i * 3u];
  let e = boulders[i * 3u + 2u];
  var p = wp - a.xyz;
  // inverze rotace: yaw kolem Y, pak tilt kolem X
  let cy = cos(e.x);
  let sy = sin(e.x);
  p = vec3f(cy * p.x - sy * p.z, p.y, sy * p.x + cy * p.z);
  let ct = cos(e.y);
  let st = sin(e.y);
  return vec3f(p.x, ct * p.y + st * p.z, -st * p.y + ct * p.z);
}
fn boulderSDF(i: u32, wp: vec3f, detail: bool) -> f32 {
  let a = boulders[i * 3u];
  let sc = boulders[i * 3u + 1u];
  let lp = boulderLocal(i, wp);
  let r = sc.xyz * a.w;
  let k0 = length(lp / r);
  let k1 = length(lp / (r * r));
  var d = k0 * (k0 - 1.0) / max(k1, 1e-5);
  // 9 lomových ploch blízko středu -> hranatý blok s ostřejšími hranami (jako odlomený čedič)
  for (var k = 0; k < 9; k++) {
    let fk = f32(k) * 3.0;
    let n = normalize(vec3f(bhash(sc.w, fk) * 2.0 - 1.0, bhash(sc.w, fk + 1.0) * 1.8 - 0.5, bhash(sc.w, fk + 2.0) * 2.0 - 1.0));
    let off = (0.48 + 0.24 * bhash(sc.w, f32(k) + 40.0)) * dot(abs(n), r);
    d = smax(d, dot(lp, n) - off, 0.03 * a.w);
  }
  if (detail && d < 0.25 * a.w) {
    let q = lp / a.w;
    // fraktální nerovnosti povrchu (zvětrávání)
    d += (fbm3(q * 3.0 + sc.w, 4) - 0.5) * 0.08 * a.w;
    // pukliny (sítě zlomů): úzké rýhy podél ploch hodnoty šumu ~0.5
    let c = abs(noise3(q * 1.6 + sc.w * 3.1) - 0.5);
    d += (1.0 - smoothstep(0.0, 0.025, c)) * 0.025 * a.w;
    // póry (vezikuly čediče) – drobné důlky
    let v = noise3(q * 70.0 + sc.w);
    d += smoothstep(0.8, 0.9, v) * 0.003 * a.w;
  }
  return d * 0.8;
}
fn boulderBound(i: u32) -> vec4f {
  let a = boulders[i * 3u];
  let sc = boulders[i * 3u + 1u];
  return vec4f(a.xyz, a.w * max(max(sc.x, sc.y), sc.z) * 1.15 + 0.2);
}
// x = t (nebo −1), y = index
fn traceBoulders(ro: vec3f, rd: vec3f, tmax: f32, shadow: bool) -> vec2f {
  var best = tmax;
  var bi = -1.0;
  var t0 = 0.0;
  var t1 = tmax;
  if (abs(rd.y) > 1e-5) {
    let ta = (-6.0 - ro.y) / rd.y;
    let tb = (12.0 - ro.y) / rd.y;
    t0 = max(t0, min(ta, tb));
    t1 = min(t1, max(ta, tb));
  } else if (ro.y < -6.0 || ro.y > 12.0) {
    return vec2f(-1.0, 0.0);
  }
  if (t0 >= t1) { return vec2f(-1.0, 0.0); }
  let org = -g.world.x * 0.5;
  let p0 = ro + rd * t0;
  var cell = vec2i(floor((p0.xz - org) / BCS));
  let stp = vec2i(select(vec2i(-1), vec2i(1), rd.xz > vec2f(0.0)));
  let inv = 1.0 / max(abs(rd.xz), vec2f(1e-6));
  let nb = (vec2f(cell) + select(vec2f(0.0), vec2f(1.0), rd.xz > vec2f(0.0))) * BCS + org;
  var tn = t0 + abs(nb - p0.xz) * inv;
  let td = BCS * inv;
  for (var it = 0; it < 64; it++) {
    if (cell.x >= 0 && cell.y >= 0 && cell.x < BG && cell.y < BG) {
      let base = u32(cell.y * BG + cell.x) * BPC;
      let cnt = boulderCells[base];
      for (var k = 0u; k < cnt; k++) {
        let bi2 = boulderCells[base + 1u + k];
        let sh = sphereHit(ro, rd, boulderBound(bi2));
        var t = max(sh.x, t0);
        let te = min(sh.y, best);
        if (t >= te) { continue; }
        for (var s = 0; s < 64; s++) {
          let d = boulderSDF(bi2, ro + rd * t, !shadow && t < 60.0);
          if (d < 0.0015 + t * 0.0006) {
            best = t;
            bi = f32(bi2);
            break;
          }
          t += d;
          if (t > te) { break; }
        }
        if (shadow && bi >= 0.0) { return vec2f(best, bi); }
      }
    } else if ((cell.x < 0 && stp.x < 0) || (cell.y < 0 && stp.y < 0) || (cell.x >= BG && stp.x > 0) || (cell.y >= BG && stp.y > 0)) {
      break;
    }
    if (best < min(tn.x, tn.y) || min(tn.x, tn.y) > t1) { break; }
    if (tn.x < tn.y) {
      tn.x += td.x;
      cell.x += stp.x;
    } else {
      tn.y += td.y;
      cell.y += stp.y;
    }
  }
  if (bi >= 0.0) { return vec2f(best, bi); }
  return vec2f(-1.0, 0.0);
}
fn boulderShadow(p: vec3f, L: vec3f) -> f32 {
  return select(1.0, 0.0, traceBoulders(p, L, 40.0, true).x > 0.0);
}
fn boulderNormal(i: u32, p: vec3f) -> vec3f {
  let e = vec2f(0.004, -0.004);
  return normalize(e.xyy * boulderSDF(i, p + e.xyy, true) + e.yyx * boulderSDF(i, p + e.yyx, true)
                 + e.yxy * boulderSDF(i, p + e.yxy, true) + e.xxx * boulderSDF(i, p + e.xxx, true));
}
fn shadeBoulder(p: vec3f, rd: vec3f, i: u32) -> vec3f {
  let n = boulderNormal(i, p);
  let a = boulders[i * 3u];
  let sc = boulders[i * 3u + 1u];
  let q = boulderLocal(i, p) / a.w;
  let wl = waterH(p.xz).x;
  let hw = p.y - wl; // výška nad hladinou
  // čedič: tmavě šedý, místy rezavé zvětrání (oxidace železa), zrnitost a póry
  var albedo = mix(vec3f(0.07, 0.068, 0.065), vec3f(0.13, 0.12, 0.11), fbm3(q * 4.0 + sc.w, 3));
  albedo = mix(albedo, vec3f(0.16, 0.10, 0.06), smoothstep(0.55, 0.75, fbm3(q * 1.5 + sc.w * 2.0, 3)) * 0.5);
  albedo *= 0.85 + 0.3 * noise3(q * 60.0);
  let pore = smoothstep(0.8, 0.9, noise3(q * 70.0 + sc.w));
  albedo *= 1.0 - 0.45 * pore;
  // přílivová zóna: řasy a sinice (zelenohnědé až černé), nahoře lišejníkové krusty (bělavé, oranžové)
  let tidal = 1.0 - smoothstep(0.2, 0.9, hw);
  let algae = tidal * smoothstep(0.35, 0.6, fbm3(q * 6.0 + 3.0, 3));
  albedo = mix(albedo, vec3f(0.035, 0.05, 0.02), algae * 0.85);
  let lichen = smoothstep(1.2, 2.0, hw) * smoothstep(0.62, 0.72, fbm3(q * 5.0 + 9.0, 3)) * max(n.y, 0.0);
  albedo = mix(albedo, select(vec3f(0.42, 0.42, 0.38), vec3f(0.5, 0.26, 0.06), bhash(floor(q.x * 3.0) + sc.w, floor(q.z * 3.0)) > 0.7), lichen * 0.7);
  // mokrý povrch v dosahu vln: tmavší a lesklý
  let wet = 1.0 - smoothstep(0.1, 1.2, hw);
  albedo *= mix(1.0, 0.55, wet);
  let L = g.sun_dir.xyz;
  let ndl = max(dot(n, L), 0.0);
  var sh = 0.0;
  if (g.sun_e.g > 0.0) {
    sh = terrainShadow(p + n * 0.05, L) * cloudShadow(p);
    if (sh > 0.01) { sh *= vegShadow(p + n * 0.1) * boulderShadow(p + n * 0.06, L); }
  }
  // okluze: spáry a pukliny, spodní strana u písku
  let ao = clamp(0.35 + 0.65 * (0.5 + 0.5 * n.y), 0.0, 1.0) * (1.0 - 0.5 * smoothstep(0.6, 0.0, p.y - th(p.xz)));
  // nepřímé světlo trasované z balvanu (odraz od písku, zakrytí oblohy terénem a korunami)
  var ambB = g.sky_amb.rgb * (0.5 + 0.5 * n.y) * ao;
  let cdB = length(p - g.cam_pos.xyz);
  if (cdB < 120.0) { ambB = mix(giIrradiance(p + n * 0.05, n, 2) * (0.5 + 0.5 * ao), ambB, smoothstep(80.0, 120.0, cdB)); }
  var col = albedo / PI * (g.sun_e.rgb * sh * ndl + g.moon_e.rgb * max(dot(n, g.moon_dir.xyz), 0.0) + ambB);
  // lesk (suchý drsný, mokrý vodní film)
  let rough = mix(0.75, 0.12, wet);
  let h = normalize(L - rd);
  let nh = max(dot(n, h), 0.0);
  let a2 = rough * rough * rough * rough;
  let dd = nh * nh * (a2 - 1.0) + 1.0;
  let F = 0.04 + 0.96 * pow(1.0 - max(dot(h, -rd), 0.0), 5.0);
  col += g.sun_e.rgb * sh * ndl * a2 / (PI * dd * dd) * F * 0.25;
  // mokrý povrch odráží oblohu
  col += sky(reflect(rd, n), false) * F * wet * 0.3;
  return col;
}

fn stoneSDF(i: u32, wp: vec3f) -> f32 {
  let a = stones[i * 2u];
  let q = stones[i * 2u + 1u];
  let lp = qrot(vec4f(-q.xyz, q.w), wp - a.xyz);
  let r = a.w;
  let rad = vec3f(1.15, 0.72, 0.95) * r;
  let k0 = length(lp / rad);
  let k1 = length(lp / (rad * rad));
  var d = k0 * (k0 - 1.0) / max(k1, 1e-5);
  // lomové plochy oblázku (otloukané hrany, ne dokonalý elipsoid)
  let sd = f32(i) * 7.1;
  for (var k = 0; k < 5; k++) {
    let fk = f32(k) * 3.0;
    let n = normalize(vec3f(bhash(sd, fk) * 2.0 - 1.0, bhash(sd, fk + 1.0) * 2.0 - 1.0, bhash(sd, fk + 2.0) * 2.0 - 1.0));
    d = smax(d, dot(lp, n) - (0.55 + 0.2 * bhash(sd, fk + 9.0)) * dot(abs(n), rad), 0.08 * r);
  }
  d += (noise3(lp / r * 2.5 + sd) - 0.5) * 0.1 * r + (noise3(lp / r * 9.0 + sd) - 0.5) * 0.025 * r;
  return d * 0.8;
}
fn traceStones(ro: vec3f, rd: vec3f, tmax: f32) -> vec2f {
  var best = tmax;
  var bi = -1.0;
  for (var i = 0u; i < 32u; i++) {
    let a = stones[i * 2u];
    if (a.w <= 0.0) { continue; }
    let sh = sphereHit(ro, rd, vec4f(a.xyz, a.w * 1.3));
    var t = max(sh.x, 0.0);
    let te = min(sh.y, best);
    if (t >= te) { continue; }
    for (var s = 0; s < 40; s++) {
      let d = stoneSDF(i, ro + rd * t);
      if (d < 0.0005 + t * 0.0004) {
        best = t;
        bi = f32(i);
        break;
      }
      t += d;
      if (t > te) { break; }
    }
  }
  if (bi >= 0.0) { return vec2f(best, bi); }
  return vec2f(-1.0, 0.0);
}
fn stoneShadow(p: vec3f, L: vec3f) -> f32 {
  var res = 1.0;
  for (var i = 0u; i < 32u; i++) {
    let a = stones[i * 2u];
    if (a.w <= 0.0) { continue; }
    let oc = a.xyz - p;
    let t = dot(oc, L);
    if (t <= 0.0 || t > 30.0) { continue; }
    let d = length(oc - L * t) - a.w * 0.85;
    res = min(res, clamp(d / (0.012 * t + 0.02), 0.0, 1.0));
  }
  return res;
}
fn shadeStone(p: vec3f, rd: vec3f, i: u32) -> vec3f {
  let e = vec2f(0.0015, -0.0015);
  let n = normalize(e.xyy * stoneSDF(i, p + e.xyy) + e.yyx * stoneSDF(i, p + e.yyx)
                  + e.yxy * stoneSDF(i, p + e.yxy) + e.xxx * stoneSDF(i, p + e.xxx));
  let a = stones[i * 2u];
  let q = stones[i * 2u + 1u];
  let lp = qrot(vec4f(-q.xyz, q.w), p - a.xyz) / a.w;
  // oblázky: čedič (tmavě šedý, póry) nebo korálový vápenec (světlý, děrovaný) podle kamene
  let coral = bhash(f32(i), 77.0) > 0.6;
  var albedo = select(mix(vec3f(0.08, 0.075, 0.07), vec3f(0.14, 0.13, 0.12), noise3(lp * 6.0 + f32(i))),
                      mix(vec3f(0.55, 0.52, 0.46), vec3f(0.68, 0.64, 0.56), noise3(lp * 5.0 + f32(i))), coral);
  let pits = smoothstep(0.72, 0.85, noise3(lp * select(30.0, 14.0, coral) + f32(i) * 3.0));
  albedo *= 1.0 - select(0.4, 0.55, coral) * pits;
  albedo *= 0.88 + 0.24 * noise3(lp * 40.0);
  let wet = smoothstep(0.25, -0.05, p.y);
  albedo *= mix(1.0, 0.55, wet);
  let L = g.sun_dir.xyz;
  let ndl = max(dot(n, L), 0.0);
  var sh = 0.0;
  if (ndl > 0.0 && g.sun_e.g > 0.0) {
    sh = terrainShadow(p + n * 0.02, L) * cloudShadow(p) * palmShadow(p + n * 0.02, L);
  }
  var col = albedo / PI * (g.sun_e.rgb * ndl * sh + g.moon_e.rgb * max(dot(n, g.moon_dir.xyz), 0.0) + g.sky_amb.rgb * (0.6 + 0.4 * n.y));
  let h = normalize(L - rd);
  col += g.sun_e.rgb * sh * ndl * pow(max(dot(n, h), 0.0), mix(20.0, 120.0, wet)) * mix(0.01, 0.06, wet);
  return col;
}

// ---------------------------------------------------------------- voda
// FFT oceán (Tessendorf, JONSWAP): textura (výška, dh/dx, dh/dz) z compute průchodu ocean.wgsl.
// Dvě oktávy z jedné dlaždice (druhá zmenšená a pootočená) skryjí opakování.
fn waves(xz: vec2f, t: f32) -> vec3f {
  let L = g.misc.w;
  let a = textureSampleLevel(oceanTex, oceanSamp, xz / L, 0.0).xyz;
  let r = mat2x2f(0.8, -0.6, 0.6, 0.8);
  let s2 = 0.29;
  let q = r * xz;
  let b = textureSampleLevel(oceanTex, oceanSamp, q / (L * s2) + vec2f(0.37, 0.61), 0.0).xyz;
  // b: výška škálovaná s2, sklony otočené zpět do světových os
  let bs = transpose(r) * b.yz;
  return vec3f(a.x + b.x * s2 * 0.6, a.y + bs.x * 0.6, a.z + bs.y * 0.6);
}

// x = výška hladiny, y,z = gradient, w = pěna 0..1
fn waterH(xz: vec2f) -> vec4f {
  let t = g.world.z;
  let depth = -th(xz);
  let damp = smoothstep(-0.3, 6.0, depth);
  let w = waves(xz, t) * damp;
  // příboj: vlna postupující ke břehu (fáze klesá s hloubkou), náběh po pláži
  let ph = depth * 1.05 + t * 0.85 + noise2(xz * 0.045) * 7.0;
  let s = 0.5 + 0.5 * sin(ph);
  let env = exp(-max(depth, 0.0) * 0.45) * exp(-max(-depth, 0.0) * 2.4);
  let swash = (0.12 + g.weather.z * 0.7) * env * s * s;
  let crest = exp(-max(depth, 0.0) * 1.3) * exp(-max(-depth, 0.0) * 2.4) * smoothstep(0.7, 1.0, s) * smoothstep(-0.5, 0.8, depth);
  var hgt = w.x + swash;
  // u hráče simulovaná mělká voda: v pásmu příboje nahradí analytický náběh vln
  let sw = surfW(xz);
  if (sw > 0.0) {
    let sm = surfAt(xz);
    let ground = -depth + sandH(xz);
    // tenká vrstva (< 2,5 cm) se kreslí jako film na písku (shadeTerrain), ne jako hladina
    let simH = select(ground - 0.05, ground + sm.x + w.x * 0.15, sm.x > 0.025);
    // balvan (značka < 0): ponech hladinu volného moře
    let inBand = sw * (1.0 - smoothstep(0.75, 0.95, depth)) * smoothstep(-0.5, -0.05, sm.x);
    hgt = mix(hgt, simH, inBand);
  }
  return vec4f(hgt, w.y, w.z, crest);
}

fn traceWater(ro: vec3f, rd: vec3f) -> f32 {
  let top = 1.4;
  let bot = -1.0;
  if (ro.y > top && rd.y >= 0.0) { return -1.0; }
  var t = 0.0;
  if (ro.y > top) { t = (ro.y - top) / -rd.y; }
  var t1 = 4000.0;
  if (rd.y < 0.0) { t1 = min(t1, (ro.y - bot) / -rd.y); }
  if (t > 900.0) {
    if (rd.y < 0.0) { return ro.y / -rd.y; }
    return -1.0;
  }
  var lt = t;
  for (var i = 0; i < 64; i++) {
    let p = ro + rd * t;
    let f = p.y - waterH(p.xz).x;
    if (f < 0.0) {
      var a = lt;
      var b = t;
      for (var k = 0; k < 6; k++) {
        let m = (a + b) * 0.5;
        let pm = ro + rd * m;
        if (pm.y - waterH(pm.xz).x < 0.0) { b = m; } else { a = m; }
      }
      return b;
    }
    if (t > t1) { break; }
    lt = t;
    t += max(f * 0.55, 0.04 + t * 0.012);
  }
  if (rd.y < 0.0) { return ro.y / -rd.y; }
  return -1.0;
}

// ---------------------------------------------------------------- atmosféra
fn sphereExit(o: vec3f, d: vec3f, r: f32) -> f32 {
  let b = dot(o, d);
  let c = dot(o, o) - r * r;
  let disc = b * b - c;
  if (disc < 0.0) { return 0.0; }
  return -b + sqrt(disc);
}
fn airMass(h: f32, cosl: f32, scale: f32) -> f32 {
  let c = max(cosl, -0.1);
  let am = 1.0 / (c + 0.15 * pow(max(93.885 - degrees(acos(c)), 0.1), -1.253));
  return am * scale * exp(-h / scale);
}
fn scatter(rd: vec3f, L: vec3f, E: vec3f) -> vec3f {
  if (dot(E, vec3f(1.0)) <= 0.0 && L.y < -0.3) { return vec3f(0.0); }
  let o = vec3f(0.0, EARTH_R + 2.0, 0.0);
  let d = normalize(vec3f(rd.x, max(rd.y, 0.0), rd.z));
  let len = min(sphereExit(o, d, ATMO_R), 220000.0);
  let steps = 14;
  let dt = len / f32(steps);
  let mu = dot(d, L);
  let phR = 3.0 / (16.0 * PI) * (1.0 + mu * mu);
  let gg = 0.8;
  let phM = 3.0 / (8.0 * PI) * ((1.0 - gg * gg) * (1.0 + mu * mu)) / ((2.0 + gg * gg) * pow(1.0 + gg * gg - 2.0 * gg * mu, 1.5));
  var od = vec3f(0.0);
  var sum = vec3f(0.0);
  for (var i = 0; i < steps; i++) {
    let p = o + d * ((f32(i) + 0.5) * dt);
    let h = max(length(p) - EARTH_R, 0.0);
    let rr = exp(-h / 8000.0);
    let rm = exp(-h / 1200.0);
    let ro3 = max(1.0 - abs(h - 25000.0) / 15000.0, 0.0);
    od += (RAY_B * rr + vec3f(MIE_E) * rm + OZONE * ro3) * dt;
    let cosl = dot(normalize(p), L);
    let odl = RAY_B * airMass(h, cosl, 8000.0) + vec3f(MIE_E) * airMass(h, cosl, 1200.0);
    let tl = exp(-odl) * smoothstep(-0.12, 0.02, cosl);
    sum += exp(-od) * tl * (RAY_B * rr * phR + vec3f(MIE_S * rm * phM)) * dt;
  }
  return sum * E * 2.0; // kompenzace mnohonásobného rozptylu (F1: LUT Hillaire 2020)
}
fn transmit(L: vec3f) -> vec3f {
  let odl = RAY_B * airMass(0.0, L.y, 8000.0) + vec3f(MIE_E) * airMass(0.0, L.y, 1200.0);
  return exp(-odl);
}

const SUN_E0: f32 = 128000.0;
const MOON_E0: f32 = 0.32;

// Sky-view LUT (256x128): azimut x elevace (sqrt mapování kvůli detailu u obzoru), přepočet 1x za snímek.
fn skyBaseCompute(rd: vec3f) -> vec3f {
  let cov = g.sky_amb.w;
  var c = scatter(rd, g.sun_dir.xyz, vec3f(SUN_E0)) + scatter(rd, g.moon_dir.xyz, vec3f(MOON_E0 * pow(g.moon_dir.w, 1.5)));
  // mraky ztlumí a zašednou oblohu (difuzní příspěvek mraků přidá samotný ray march)
  c = mix(c, vec3f(luminance(c)), cov * 0.5) * (1.0 - 0.25 * cov);
  // noční základ: airglow
  return c + vec3f(0.00025, 0.0003, 0.00045);
}
fn skyBase(rd: vec3f) -> vec3f {
  let az = atan2(rd.z, rd.x) / (2.0 * PI) + 0.5;
  let el = asin(clamp(rd.y, 0.0, 1.0)) / (0.5 * PI);
  return textureSampleLevel(skyLut, skySamp, vec2f(az, sqrt(el)), 0.0).rgb;
}
@fragment
fn fs_sky(in: VSOut) -> @location(0) vec4f {
  let az = (in.uv.x - 0.5) * 2.0 * PI;
  let el = in.uv.y * in.uv.y * 0.5 * PI;
  let rd = vec3f(cos(el) * cos(az), sin(el), cos(el) * sin(az));
  return vec4f(skyBaseCompute(rd), 1.0);
}

// obloha bez mraků; `disks` = kreslit sluneční a měsíční disk
fn sky(rd: vec3f, disks: bool) -> vec3f {
  let sunL = g.sun_dir.xyz;
  let moonL = g.moon_dir.xyz;
  let cov = g.sky_amb.w;
  var c = skyBase(rd);
  let hor = max(rd.y, 0.0);
  if (disks && rd.y > -0.01) {
    let tr = transmit(sunL);
    // slunce: úhlový poloměr 0.00465 rad, okrajové ztmavení
    let cs = dot(rd, sunL);
    let ang = acos(clamp(cs, -1.0, 1.0));
    if (ang < 0.00465 && sunL.y > -0.01) {
      let r = ang / 0.00465;
      let limb = 1.0 - 0.6 * (1.0 - sqrt(max(1.0 - r * r, 0.0)));
      c += min(tr * SUN_E0 / 6.8e-5 * limb, vec3f(60000.0)) * (1.0 - cov * 0.9);
    }
    // měsíc: koule osvětlená sluncem -> fáze vzniká geometricky
    let cm = dot(rd, moonL);
    let angm = acos(clamp(cm, -1.0, 1.0));
    if (angm < 0.0045 && moonL.y > -0.01) {
      let side = normalize(cross(moonL, vec3f(0.0, 1.0, 0.0)));
      let upm = cross(side, moonL);
      let q = vec2f(dot(rd - moonL * cm, side), dot(rd - moonL * cm, upm)) / sin(0.0045);
      let z = sqrt(max(1.0 - dot(q, q), 0.0));
      let nrm = normalize(side * q.x + upm * q.y - moonL * z);
      // směr k slunci od měsíce pro danou fázi
      let ph = g.moon_dir.w;
      let toSun = normalize(-moonL * (2.0 * ph - 1.0) + side * sqrt(max(1.0 - (2.0 * ph - 1.0) * (2.0 * ph - 1.0), 0.0)));
      let lit = max(dot(nrm, toSun), 0.0);
      let albedo = 0.09 + 0.06 * noise2(q * 6.0 + 3.0) + 0.04 * noise2(q * 17.0);
      c += transmit(moonL) * SUN_E0 * albedo * lit / PI * 1.0e-5 * 4.0 * (1.0 - cov * 0.9) + vec3f(0.0001);
    }
    // hvězdy
    let sp = rd * 420.0;
    let cell = floor(sp);
    let hs = hash13(cell);
    if (hs > 0.9965) {
      let ctr = cell + vec3f(hash13(cell + 1.7), hash13(cell + 3.1), hash13(cell + 5.9));
      let dd = length(sp - ctr);
      let mag = pow((hs - 0.9965) / 0.0035, 6.0);
      let temp = hash13(cell + 9.0);
      let tint = mix(vec3f(1.0, 0.8, 0.6), vec3f(0.7, 0.85, 1.0), temp);
      c += tint * 0.6 * mag * exp(-dd * dd * 9.0) * smoothstep(0.0, 0.15, hor) * (1.0 - cov);
    }
  }
  return c;
}

// ---------------------------------------------------------------- mraky
fn windOffset() -> vec3f {
  return vec3f(cos(g.weather.y), 0.0, sin(g.weather.y)) * g.world.z * g.weather.x * 2.0;
}
fn cloudDens(p: vec3f) -> f32 {
  let hf = (p.y - CLOUD_BASE) / (CLOUD_TOP - CLOUD_BASE);
  if (hf < 0.0 || hf > 1.0) { return 0.0; }
  let cov = g.sky_amb.w;
  let q = p + windOffset();
  let base = fbm3(q * 0.00032, 4);
  let grad = smoothstep(0.0, 0.1, hf) * smoothstep(1.0, 0.35, hf);
  var d = (base - (1.0 - cov * 0.62) + 0.02) * 2.2 * grad;
  if (d <= 0.0) { return 0.0; }
  d -= (fbm3(q * 0.0021 + vec3f(0.0, g.world.z * 0.02, 0.0), 2) - 0.45) * 0.4 * (1.0 - d);
  return clamp(d, 0.0, 1.0);
}
fn hg(mu: f32, k: f32) -> f32 {
  return (1.0 - k * k) / (4.0 * PI * pow(1.0 + k * k - 2.0 * k * mu, 1.5));
}
// rgb = rozptýlený jas mraků, a = propustnost
// Průsečík paprsku s vrstvou mraků pro libovolnou výšku kamery (pod, uvnitř i nad vrstvou),
// pochod končí nejpozději v `tmax` (zásah terénu nebo vody).
fn clouds(ro: vec3f, rd: vec3f, jit: f32, tmax: f32) -> vec4f {
  if (g.sky_amb.w < 0.01) { return vec4f(0.0, 0.0, 0.0, 1.0); }
  var t0 = 0.0;
  var t1 = 0.0;
  if (abs(rd.y) < 1e-4) {
    if (ro.y < CLOUD_BASE || ro.y > CLOUD_TOP) { return vec4f(0.0, 0.0, 0.0, 1.0); }
    t1 = 14000.0;
  } else {
    let ta = (CLOUD_BASE - ro.y) / rd.y;
    let tb = (CLOUD_TOP - ro.y) / rd.y;
    t0 = max(min(ta, tb), 0.0);
    t1 = max(ta, tb);
  }
  t1 = min(t1, min(tmax, t0 + 14000.0));
  if (t1 <= t0) { return vec4f(0.0, 0.0, 0.0, 1.0); }
  let steps = 40;
  let dt = (t1 - t0) / f32(steps);
  let L = g.sun_dir.xyz;
  let mu = dot(rd, L);
  let phase = mix(hg(mu, 0.75), hg(mu, -0.25), 0.35);
  let mphase = mix(hg(dot(rd, g.moon_dir.xyz), 0.75), hg(dot(rd, g.moon_dir.xyz), -0.25), 0.35);
  var T = 1.0;
  var S = vec3f(0.0);
  var t = t0 + dt * jit;
  for (var i = 0; i < steps; i++) {
    let p = ro + rd * t;
    let d = cloudDens(p);
    if (d > 0.002) {
      let sigma = d * 0.045;
      var od = 0.0;
      for (var k = 1; k <= 5; k++) {
        od += cloudDens(p + L * (f32(k) * 110.0)) * 0.045 * 110.0;
      }
      let tl = exp(-od) + 0.35 * exp(-od * 0.2); // aproximace mnohonásobného rozptylu
      let powder = 1.0 - exp(-od * 2.0 - 0.3);
      let hf = (p.y - CLOUD_BASE) / (CLOUD_TOP - CLOUD_BASE);
      let lsun = g.sun_e.rgb * phase * tl * powder * 1.6;
      let lmoon = g.moon_e.rgb * mphase * tl;
      let lamb = g.sky_amb.rgb / PI * (0.35 + 0.65 * hf);
      let a = 1.0 - exp(-sigma * dt);
      S += T * (lsun + lmoon + lamb) * a;
      T *= 1.0 - a;
      if (T < 0.02) { break; }
    }
    t += dt;
  }
  // kamera uvnitř vrstvy a paprsek téměř vodorovně: za koncem pochodu pokračuje mrak (bez světlého pruhu)
  if (ro.y > CLOUD_BASE && ro.y < CLOUD_TOP && t1 >= t0 + 13999.0) {
    S += T * (g.sky_amb.rgb / PI * 0.7 + g.sun_e.rgb * 0.02);
    T = 0.0;
  }
  let fade = exp(-t0 / 28000.0); // t0 >= 0, takže fade je v 0..1
  return vec4f(S * fade, mix(1.0, T, fade));
}
fn cloudShadow(p: vec3f) -> f32 {
  let L = g.sun_dir.xyz;
  if (L.y < 0.05 || g.sky_amb.w < 0.01) { return 1.0; }
  // optická tloušťka podél paprsku ke slunci přes celou vrstvu (4 vzorky s jitterem, TAA vyhladí)
  let t0 = (CLOUD_BASE - p.y) / L.y;
  let t1 = (CLOUD_TOP - p.y) / L.y;
  let dt = (t1 - t0) / 4.0;
  let j = hash12(p.xz * 0.37 + g.world.w * 0.618);
  var od = 0.0;
  for (var k = 0; k < 4; k++) {
    od += cloudDens(p + L * (t0 + (f32(k) + j) * dt)) * 0.045 * dt;
  }
  // část světla se do stínu dostane mnohonásobným rozptylem v mraku (měkčí, ne úplně černý stín)
  return exp(-od) * 0.85 + 0.15 * exp(-od * 0.15);
}

// ---------------------------------------------------------------- stínování
fn caustics(xz: vec2f) -> f32 {
  // dvě vrstvy sítě ohnisek (lom světla na vlnkách): hrubší pomalá a jemná rychlejší
  let t = g.world.z;
  var c = 0.0;
  for (var k = 0; k < 2; k++) {
    let sc = select(1.6, 3.4, k == 1);
    let sp = select(0.35, 0.6, k == 1);
    let a = noise2(xz * sc + vec2f(t * sp, t * sp * 0.6) + f32(k) * 7.0);
    let b = noise2(xz * sc * 1.37 - vec2f(t * sp * 0.7, -t * sp * 0.8) + 5.0 + f32(k) * 3.0);
    c += pow(clamp(1.0 - abs(a - b) * 2.4, 0.0, 1.0), 8.0) * select(0.6, 0.5, k == 1);
  }
  return 0.7 + 1.3 * c;
}

// ---------------------------------------------------------------- globální osvětlení
// Trasované difuzní osvětlení (1 odraz): paprsky rozložené podle kosinu nad normálou. Každý paprsek
// se trasuje výškovou mapou terénu; zásah = světlo odražené osvětleným terénem (písek, tráva),
// únik = skutečný jas oblohy v tom směru (sky-view LUT). Zakrytí korunami stromů se odhaduje ze stínové
// mapy (bod pod povrchem listí viděným od Slunce). Šum mezi pixely a snímky zprůměruje TAA.
fn giAlbedo(q: vec2f) -> vec3f {
  let gc = textureSampleLevel(groundTex, skySamp, q / g.world.x + 0.5, 0.0);
  let rk = terr(q).y;
  var a = mix(vec3f(0.50, 0.43, 0.32), vec3f(0.30, 0.29, 0.27), rk);
  a = mix(a, vec3f(0.10, 0.14, 0.05), clamp(gc.r + gc.g * 0.7, 0.0, 1.0) * 0.8);
  return a;
}
fn canopyAt(q: vec3f) -> f32 {
  if (su.p0.z < 0.5) { return 1.0; }
  let c0 = su.vp0 * vec4f(q, 1.0);
  let uv0 = c0.xy * vec2f(0.5, -0.5) + 0.5;
  if (any(uv0 < vec2f(0.0)) || any(uv0 > vec2f(1.0)) || c0.z > 1.0) { return 1.0; }
  return textureSampleCompareLevel(shadowTex, shadowSamp, uv0, 0, c0.z - 0.0006);
}
fn giIrradiance(p: vec3f, n: vec3f, nrays: i32) -> vec3f {
  let L = g.sun_dir.xyz;
  var tg = normalize(cross(n, select(vec3f(0.0, 0.0, 1.0), vec3f(1.0, 0.0, 0.0), abs(n.z) > 0.8)));
  let bt = cross(n, tg);
  var E = vec3f(0.0);
  let r0 = ign(0.0);
  let r1 = ign(1.0);
  let csP = cloudShadow(p);
  for (var k = 0; k < nrays; k++) {
    let u = fract(r0 + (f32(k) + 0.5) / f32(nrays));
    let phi = fract(r1 + f32(k) * 0.618034) * 6.2832;
    let sr = sqrt(u);
    let d = normalize(tg * (cos(phi) * sr) + bt * (sin(phi) * sr) + n * sqrt(max(1.0 - u, 0.0)));
    var t = 0.15;
    var hit = false;
    var trans = 1.0;
    for (var i = 0; i < 12; i++) {
      let q = p + d * t;
      if (q.y > TERRAIN_TOP) { break; }
      let h = q.y - th(q.xz);
      if (h < 0.0) { hit = true; break; }
      // koruny stromů: pod povrchem listí (viditelným od Slunce) a nad zemí
      if (h > 1.2 && (i & 3) == 1 && trans > 0.2) { trans *= mix(0.35, 1.0, canopyAt(q)); }
      t += max(h * 0.6, 0.25 + t * 0.3);
      if (t > 50.0) { break; }
    }
    if (hit) {
      let q = p + d * t;
      let nq = tnormal(q.xz);
      let lit = max(dot(nq, L), 0.0) * csP * vegShadow(q + nq * 0.1);
      E += giAlbedo(q.xz) / PI * (g.sun_e.rgb * lit + g.sky_amb.rgb * 0.7) * trans;
    } else {
      // listí propustí a rozptýlí část světla (zelený nádech)
      let sk = skyBase(vec3f(d.x, max(d.y, 0.0), d.z));
      E += mix(g.sun_e.rgb * vec3f(0.05, 0.08, 0.025) / PI, sk, trans);
    }
  }
  // kosinové vzorkování: E = π · průměr jasu
  return E * (PI / f32(nrays));
}

// ---------------------------------------------------------------- písek (podle Swash materials/sand.wgsl a shaders/sand.wgsl, MIT)
// Voda v pórech sníží kontrast lomu, světlo urazí mezi rozptyly delší cestu a víc se ho pohltí:
// albedo jednoho rozptylu w přejde na w^k (k = 1 suchý, 1,8 vlhký, 3,5 nasycený). Tmavé a modré kanály
// ztratí nejvíc, takže mokrý písek ztmavne a zoranžoví (Hapke).
fn sandMoistAlbedo(dry: vec3f, path: f32) -> vec3f {
  let gg = (1.0 - dry) / (1.0 + dry);
  let w = pow(max(1.0 - gg * gg, vec3f(1e-6)), vec3f(path));
  let h = sqrt(1.0 - w);
  return (1.0 - h) / (1.0 + h);
}
// okolní zakrytí s barevnými mezi-odrazy (Jimenez et al. 2016): důlky ve světlém písku nešednou, ale hřejí
fn sandMultibounce(v0: f32, albedo: vec3f) -> vec3f {
  let a = 2.0404 * albedo - 0.3324;
  let b = -4.7951 * albedo + 0.6417;
  let c = 2.7552 * albedo + 0.6903;
  let v = vec3f(v0);
  return max(v, ((v * a + b) * v + c) * v);
}
// difuzní odraz drsného zrnitého povrchu (Oren-Nayar s mnohonásobným rozptylem), vrací BRDF × cos
fn sandDiffuse(albedo: vec3f, sigma: f32, nl: f32, nv0: f32, lv: f32) -> vec3f {
  if (nl <= 0.0) { return vec3f(0.0); }
  let v = max(nv0, 1e-3);
  let s = lv - nl * v;
  let t = select(s, s / max(nl, v), s > 0.0);
  let a = 1.0 / (1.0 + 0.2877934 * sigma);
  let single = albedo / PI * a * (1.0 + sigma * t);
  let cv = 1.0 - v;
  let ev = a * (1.0 + sigma * cv * (0.0571085289 + cv * (0.491881867 + cv * (-0.332181442 + cv * 0.0714429953))));
  let cl = 1.0 - nl;
  let el = a * (1.0 + sigma * cl * (0.0571085289 + cl * (0.491881867 + cl * (-0.332181442 + cl * 0.0714429953))));
  let avg = a * (1.0 + 0.0724882 * sigma);
  let multi = albedo * albedo / PI * avg / (1.0 - albedo * (1.0 - avg)) * max(1e-6, 1.0 - ev) * max(1e-6, 1.0 - el) / max(1e-6, 1.0 - avg);
  return (single + multi) * nl;
}
// zakrytí oblohy reliéfem písku (bed_enclosure): (viditelnost oblohy, světlo od osvětlených stěn)
fn sandEnclosure(xz: vec2f, y: f32, radius: f32) -> vec2f {
  let L = g.sun_dir.xyz;
  let flat_ = max(length(L.xz), 1e-4);
  let toSun = L.xz / flat_;
  var open = 0.0;
  var bounce = 0.0;
  let jit = ign(9.0);
  for (var i = 0; i < 8; i++) {
    let a = (f32(i) + jit) * (6.2831853 / 8.0);
    let d = vec2f(cos(a), sin(a));
    let nr = radius * 0.30;
    let q0 = xz + d * nr;
    let q1 = xz + d * radius;
    let h0 = th(q0) + sandH(q0) - y;
    let h1 = th(q1) + sandH(q1) - y;
    let sl = max(max(h0 / nr, h1 / radius), 0.0);
    let blocked = sl * sl / (1.0 + sl * sl);
    open += 1.0 - blocked;
    let facing = max(-dot(d, toSun), 0.0);
    bounce += blocked * facing * (flat_ * min(sl, 1.5) / sqrt(1.0 + sl * sl) + L.y);
  }
  return vec2f(open / 8.0, bounce / 4.0);
}
// Odtékající zrcadlo na písku (Swash sand_filmAt, MIT): jak voda vsakuje, film se trhá na skvrny s ostrými
// okraji, které se zmenšují a mizí; voda vydrží nejdéle v prohlubních. Vzor se pomalu plazí (2 cm/s),
// aby každá vlna nenechala skvrny na stejném místě. Vrací (pokrytí, okraj, sklon x, sklon z).
fn sandFilmNoise(xz: vec2f) -> f32 {
  let m = mat2x2f(0.8, 0.6, -0.6, 0.8) * (1.0 / 1.67);
  let s = 0.02 * surfU.drift.y;
  let creep = vec2f(0.6, 0.8) * (s - 2004.0 * floor(s / 2004.0));
  let a = noise2((xz + creep) / 0.24);
  let b = noise2(m * (xz - creep) * 10.0 + 0.37);
  let t = 0.5 * (a + b);
  return select(1.0 - 2.0 * (1.0 - t) * (1.0 - t), 2.0 * t * t, t < 0.5);
}
fn sandFilm(xz: vec2f, gloss: f32, relief: f32, pixel: f32) -> vec4f {
  if (gloss < 0.003) { return vec4f(0.0); }
  let e = max(pixel, 0.006);
  let c = sandFilmNoise(xz);
  let grad = vec2f(sandFilmNoise(xz + vec2f(e, 0.0)) - c, sandFilmNoise(xz + vec2f(0.0, e)) - c) / e;
  let steep = max(length(grad), 0.25);
  let level = gloss * 1.10 - 0.05 - c - clamp(relief * 26.0, -0.30, 0.30);
  let d = level / steep;
  let soft = 0.0012 + 0.55 * pixel;
  let cov = smoothstep(-soft, soft, d);
  let inside = max(d, 0.0);
  let depth = 0.0011 * smoothstep(0.0, 0.5, gloss) + 0.0005;
  let width = 0.0048;
  let rim = exp(-inside / width);
  let slope = -grad / steep * (depth / width) * rim * cov * min(1.0, width / max(pixel, 1e-5));
  // okraj: nasáklý písek těsně vně skvrny je hladší (světlý obrys skvrn proti slunci)
  let margin = exp(min(d, 0.0) / max(0.0075, 0.6 * pixel)) * min(1.0, 0.0075 / max(pixel, 1e-5)) * smoothstep(0.0, 0.1, gloss);
  return vec4f(cov, margin, slope);
}

// zisk kaustik v bodě dna p pod hladinou level (mapa z caustics.wgsl, mimo ni procedurální síť)
fn causticGain(p: vec3f, depth: f32) -> f32 {
  let proc = caustics(p.xz);
  if (surfU.caus.w < 0.5) { return proc; }
  let q = (p.xz - surfU.caus2.xy * p.y - surfU.caus.xy) / surfU.caus.z;
  let e = max(abs(q.x), abs(q.y));
  let inside = 1.0 - smoothstep(0.40, 0.49, e);
  if (inside <= 0.0) { return proc; }
  let raw = textureSampleLevel(causTex, laceSamp, q + 0.5, 0.0).x;
  let gain = mix(1.0, raw, smoothstep(0.0, 0.08, depth) * mix(1.0, 0.35, smoothstep(2.0, 6.0, depth)));
  return mix(proc, gain, inside);
}

fn soilAmt0(p: vec3f) -> f32 { return smoothstep(3.0, 7.0, p.y); }
fn shadeTerrain(p: vec3f, rd: vec3f, waterLevel: f32) -> vec3f {
  let tr = terr(p.xz);
  let rock = tr.y;
  var n = tnormal(p.xz);
  var wet = max(smoothstep(0.9, 0.15, p.y - waterLevel), g.misc.y);
  // u hráče: skutečně zmáčený písek ze simulace příboje (osychá postupně), jinak odhad podle výšky
  let swT = surfW(p.xz) * (1.0 - smoothstep(0.75, 0.95, -th(p.xz)));
  var simT = vec4f(0.0);
  if (swT > 0.0) {
    simT = surfAt(p.xz);
    let simWet = max(max(simT.z, smoothstep(0.0, 0.002, simT.x)), g.misc.y);
    wet = mix(wet, select(simWet, 1.0, p.y < waterLevel - 0.05), swT);
  }
  // vlhkost ze simulace písku (vzlínání u břehu, příboj, déšť, osychání na slunci)
  let smo = sandMoist(p.xz);
  // vlhký písek je tmavší, lesklý (vodní film na zrnech) je jen nasycený písek
  var sat = wet;
  if (smo >= 0.0 && p.y > waterLevel - 0.05) {
    // okraj mokrého písku je nepravidelný (kapilární vzlínání se liší zrno od zrna)
    let edgeN = (noise2(p.xz * 9.0) - 0.5) * 0.16 + (noise2(p.xz * 37.0) - 0.5) * 0.08;
    wet = max(wet * 0.5, smoothstep(0.05, 0.6, smo + edgeN));
    sat = max(smoothstep(0.85, 1.0, smo), select(0.0, 1.0, simT.x > 0.002));
  }
  // jemný detail: vlnky v písku, zrnitost kamene
  let e = 0.08;
  let rip = vec2f(noise2(p.xz * vec2f(1.6, 0.7) + 2.0) - noise2(p.xz * vec2f(1.6, 0.7) + vec2f(2.0 + e, 2.0)),
                  noise2(p.xz * 3.1) - noise2(p.xz * 3.1 + vec2f(0.0, e)));
  // zblízka: normála ze skutečné mikrogeometrie (stejná funkce jako v ray marchi), dál vlnky
  let camdN = length(p - g.cam_pos.xyz);
  let wN = 1.0 - smoothstep(7.0, 12.0, camdN);
  n = normalize(n + vec3f(rip.x, 0.0, rip.y) * (0.6 * (1.0 - rock) + 0.25 * rock) * (1.0 - wN));
  if (wN > 0.0) {
    let em = 0.006;
    let gcm = textureSampleLevel(groundTex, skySamp, p.xz / g.world.x + 0.5, 0.0);
    let sm = (1.0 - smoothstep(0.2, 0.5, rock)) * (1.0 - smoothstep(0.15, 0.5, max(gcm.r, gcm.b)) * step(0.1, p.y));
    let mx = (microH(p.xz + vec2f(em, 0.0)) - microH(p.xz - vec2f(em, 0.0))) / (2.0 * em);
    let mz = (microH(p.xz + vec2f(0.0, em)) - microH(p.xz - vec2f(0.0, em))) / (2.0 * em);
    n = normalize(n + vec3f(-mx, 0.0, -mz) * wN * sm);
  }
  // stopy v písku: normála z gradientu deformace, uvnitř otisku stín stěn (okluze)
  let sd = sandDeform(p.xz);
  n = normalize(n + vec3f(-sd.y, 0.0, -sd.z));
  // hluboká úzká díra (nora kraba) je uvnitř téměř černá – světlo se do ní nedostane
  let printAO = (1.0 - clamp(-sd.x * 12.0, 0.0, 0.35)) * (1.0 - 0.88 * smoothstep(0.035, 0.065, -sd.x));

  let slope = 1.0 - n.y;
  let nz = fbm2(p.xz * 0.35, 3);
  var sandDry = mix(vec3f(0.46, 0.39, 0.29), vec3f(0.56, 0.48, 0.36), nz);
  // zblízka jednotlivá zrna (korálový a křemitý písek ~0,3–1,5 mm): barva podle minerálu
  // a úlomky lastur a korálů (~1–3 cm)
  let camd = length(p - g.cam_pos.xyz);
  var glint = 0.0;
  var gfn = n;
  if (camd < 8.0 && rock < 0.5) {
    let gw = 1.0 - smoothstep(3.0, 8.0, camd);
    let q = p.xz * 900.0; // ~1,1 mm zrna
    let gi = floor(q);
    let gh = hash12(gi);
    let gh2 = hash12(gi + 31.7);
    var gc3 = vec3f(1.0);
    if (gh < 0.08) { gc3 = vec3f(0.55, 0.5, 0.45); }        // tmavé minerály
    else if (gh < 0.2) { gc3 = vec3f(1.18, 1.1, 1.02); }    // bílé úlomky korálů
    else if (gh < 0.26) { gc3 = vec3f(1.12, 0.92, 0.88); }  // narůžovělé foraminifery a lastury
    else { gc3 = vec3f(0.9 + 0.2 * gh2); }
    // hrana zrna tmavší (stín mezi zrny)
    let fq = fract(q) - 0.5;
    let edge = smoothstep(0.32, 0.5, max(abs(fq.x), abs(fq.y)));
    sandDry *= mix(vec3f(1.0), gc3 * (1.0 - 0.25 * edge), gw);
    // odlesky z ploch krystalů (křemen, kalcit) – jen pár zrn natočených k slunci
    glint = gw * step(0.988, hash12(gi + 5.3)) * (1.0 - wet);
    gfn = normalize(n + (vec3f(hash12(gi + 1.1), hash12(gi + 2.2), hash12(gi + 3.3)) - 0.5) * 1.4);
    // úlomky lastur a korálů
    let sq = p.xz * 40.0;
    let si = floor(sq);
    let sh = hash12(si + 77.0);
    if (sh > 0.93) {
      let sf = fract(sq) - vec2f(0.5) + (vec2f(hash12(si), hash12(si + 3.1)) - 0.5) * 0.4;
      let shellR = 0.12 + 0.2 * hash12(si + 9.0);
      if (length(sf * vec2f(1.0, 1.6)) < shellR) {
        let tint = select(vec3f(1.25, 1.18, 1.08), vec3f(1.2, 0.95, 0.9), hash12(si + 2.0) > 0.6);
        sandDry = mix(sandDry, sandDry * tint, gw);
      }
    }
  }
  // čerstvě rozrytý písek ve stopě je vlhčí a tmavší (vlhkost zpod povrchu)
  let dug = clamp(-sd.x * 25.0, 0.0, 1.0) * (1.0 - wet);
  let moistK = mix(1.0, 1.8, smoothstep(0.0, 0.6, max(wet, dug * 0.5))) + 1.7 * sat * wet;
  let sand = sandMoistAlbedo(sandDry, moistK);
  // pokryv půdy podle rozmístěné vegetace (eco::Vegetation::ground_map)
  let gc = textureSampleLevel(groundTex, skySamp, p.xz / g.world.x + 0.5, 0.0);
  // pokryvnost = podíl plochy: skvrny vzniknou prahováním šumu tak, aby zabraly právě daný podíl
  // jemný šum okrajů (pole má buňku 4 m): trsy a mezery mezi nimi na decimetrové škále
  let fine = noise2(p.xz * 6.0) * 0.14 + noise2(p.xz * 23.0) * 0.07 - 0.1;
  let nG = fbm2(p.xz * 0.45, 4) + fine;
  // kanál r pod hladinou nese mořské trávy – trávník jen na souši
  var grassAmt = smoothstep(1.0 - gc.r - 0.06, 1.0 - gc.r + 0.06, nG * 1.15 - 0.05) * smoothstep(0.5, 0.2, slope) * smoothstep(0.05, 0.3, p.y - waterLevel);
  // řídký porost na písku: ostré jednotlivé trsy místo rozmazaných zelených skvrn z hrubé mapy
  let tuft = noise2(p.xz * 5.5 + 13.0) * 0.7 + noise2(p.xz * 14.0) * 0.3;
  grassAmt *= smoothstep(0.62 - gc.r * 0.6, 0.68 - gc.r * 0.6, tuft);
  // trávy atolů (Lepturus, Sporobolus) jsou šedozelené, místy suché
  // podrost trávníku: hustá spleť stébel (jemné protažené proužky v různých směrech) a suchá stébla
  let wq = p.xz + vec2f(noise2(p.xz * 3.0), noise2(p.xz * 3.0 + 9.0)) * 0.6;
  let st1 = noise2(vec2f(wq.x * 70.0 + wq.y * 20.0, wq.y * 9.0));
  let st2 = noise2(vec2f(wq.y * 64.0 - wq.x * 23.0, wq.x * 8.0) + 7.0);
  let thatch = 0.88 + 0.22 * (st1 * 0.5 + st2 * 0.5) + 0.08 * (noise2(p.xz * 14.0) - 0.5);
  let dryb = smoothstep(0.7, 0.9, noise2(p.xz * 6.0 + 3.0));
  var grass = mix(mix(vec3f(0.07, 0.12, 0.035), vec3f(0.15, 0.18, 0.07), fbm2(p.xz * 0.5, 2)), vec3f(0.24, 0.21, 0.11), dryb * 0.5) * thatch;
  // drn zblízka není souvislá barva: trsy (~20–30 cm) s tmavými mezerami, místy prosvítá písek a hlína,
  // stinné spáry mezi stébly, suché listy a stébla. Detail mizí do dálky (jinak by se mihotal).
  let gdet = 1.0 - smoothstep(25.0, 60.0, camdN);
  if (gdet > 0.0) {
    let cl = noise2(p.xz * 4.2 + 31.0) * 0.65 + noise2(p.xz * 9.5) * 0.35;
    let gap = smoothstep(0.4, 0.22, cl);
    let under = mix(sandDry * 0.55, vec3f(0.17, 0.13, 0.09), 0.5 + 0.5 * soilAmt0(p));
    var gd = mix(grass, under, gap * 0.75);
    gd *= 0.62 + 0.38 * smoothstep(0.2, 0.75, cl) * (0.75 + 0.5 * noise2(p.xz * 23.0));
    let lc = floor(p.xz * 12.0);
    let lh2 = hash12(lc + 17.0);
    // podlouhlý suchý lístek / úlomek stébla, náhodně natočený
    let fa = hash12(lc + 3.0) * 6.2832;
    let fl = fract(p.xz * 12.0) - 0.5;
    let rl = vec2f(fl.x * cos(fa) + fl.y * sin(fa), -fl.x * sin(fa) + fl.y * cos(fa)) * vec2f(1.0, 3.2);
    let leafDot = step(0.975, lh2) * smoothstep(0.32, 0.18, length(rl));
    gd = mix(gd, mix(vec3f(0.30, 0.20, 0.10), vec3f(0.42, 0.33, 0.15), hash12(lc)), leafDot * 0.8);
    grass = mix(grass, gd, gdet);
  }
  // plazivky (Ipomoea, Vigna) – trsy listů na písku
  let nC = fbm2(p.xz * 1.1 + 7.0, 3) + fine;
  let creepAmt = smoothstep(1.0 - gc.g - 0.05, 1.0 - gc.g + 0.05, nC * 1.15 - 0.05);
  let creep = mix(vec3f(0.05, 0.11, 0.025), vec3f(0.10, 0.16, 0.045), noise2(p.xz * 4.0));
  // opad listů pod korunami (hnědý, místy vlhký a tmavý)
  let nL = fbm2(p.xz * 0.9 + 3.0, 3) + fine * 0.6;
  let litterAmt = smoothstep(1.0 - gc.b - 0.1, 1.0 - gc.b + 0.1, nL * 1.1);
  let litter = mix(vec3f(0.20, 0.14, 0.08), vec3f(0.34, 0.25, 0.14), noise2(p.xz * 2.5)) * (1.0 - 0.3 * gc.a);
  // vnitrozemská hlína (nad hřbetem pláže)
  let soilAmt = smoothstep(3.0, 7.0, p.y) * (1.0 - wet);
  let soil = mix(vec3f(0.24, 0.18, 0.12), vec3f(0.31, 0.24, 0.16), nz) * (1.0 - 0.25 * smoothstep(0.5, 1.0, gc.a));
  let lich = smoothstep(0.58, 0.66, fbm2(p.xz * 2.6 + p.y * 1.3, 4));
  var rockCol = mix(vec3f(0.42, 0.39, 0.35), vec3f(0.12, 0.11, 0.10), lich * 0.85);
  rockCol *= mix(1.0, 0.55, wet);
  let steep = smoothstep(0.45, 0.7, slope) * smoothstep(1.5, 3.5, p.y);
  var albedo = mix(sand, soil, soilAmt);
  albedo = mix(albedo, litter, litterAmt);
  albedo = mix(albedo, creep, creepAmt);
  albedo = mix(albedo, grass, grassAmt * (1.0 - smoothstep(0.02, 0.05, -sd.x)));
  // stěny stop a nor zastíní okolní světlo (platí pro písek i porost)
  albedo *= printAO;
  albedo = mix(albedo, rockCol, max(rock, steep));
  let under = p.y < waterLevel - 0.05;
  if (under) {
    albedo *= vec3f(0.85, 0.95, 0.9);
    // louky mořských trav (Thalassia, Halodule, Syringodium) – kanál r pod hladinou
    let nS = fbm2(p.xz * 0.12 + 11.0, 4) + noise2(p.xz * 1.5) * 0.08 - 0.04;
    let sgAmt = smoothstep(1.0 - gc.r - 0.2, 1.0 - gc.r + 0.2, nS * 1.15 - 0.05) * 0.75;
    // listy s nárůsty řas a rozsivek: tmavě olivové až hnědozelené, jemně pruhované
    let blades = 0.92 + 0.12 * noise2(p.xz * vec2f(30.0, 8.0));
    let seagrass = mix(vec3f(0.09, 0.12, 0.06), vec3f(0.16, 0.16, 0.09), fbm2(p.xz * 1.3, 2)) * blades;
    albedo = mix(albedo, seagrass, sgAmt * smoothstep(-0.4, -1.3, p.y - waterLevel));
  }

  let L = g.sun_dir.xyz;
  let ndl = max(dot(n, L), 0.0);
  var shadow = 0.0;
  if (ndl > 0.0 && g.sun_e.g > 0.0) {
    shadow = terrainShadow(p + n * 0.05, L) * cloudShadow(p);
    if (shadow > 0.01) { shadow *= palmShadow(p + n * 0.05, L) * stoneShadow(p + n * 0.02, L); }
    if (shadow > 0.01) { shadow *= plantShadow(p + n * 0.05, L) * vegShadow(p + n * 0.1); }
    if (shadow > 0.01) { shadow *= boulderShadow(p + n * 0.05, L); }
  }
  // stíny drobného reliéfu písku (otisky, valy, krátery, čeřiny) – pochod ke slunci po skutečném povrchu
  // (podle bed_sunShadow ze Swash): bez nich stopy zblízka nemají hloubku
  if (shadow > 0.01 && camdN < 14.0 && sandMoist(p.xz) >= 0.0) {
    let across = length(L.xz);
    if (across > 0.02) {
      let dir = L.xz / across;
      let rise = L.y / across;
      let jt = ign(5.0);
      let base = p.y;
      var blk = 0.0;
      for (var k = 1; k <= 8; k++) {
        let d = 0.01 * (f32(k) + jt) * (f32(k) + jt);
        let q = p.xz + dir * d;
        let gq = th(q) + sandH(q);
        blk = max(blk, smoothstep(0.0, 0.004 + 0.02 * d, gq - base - d * rise));
      }
      shadow *= 1.0 - blk * (1.0 - smoothstep(9.0, 14.0, camdN));
    }
  }
  var sunE = g.sun_e.rgb * shadow;
  var moonE = g.moon_e.rgb * max(dot(n, g.moon_dir.xyz), 0.0);
  var ambE = g.sky_amb.rgb;
  // horizontální AO z výškové mapy (4 směry)
  var occ = 0.0;
  for (var k = 0; k < 4; k++) {
    let a = f32(k) * 1.5708 + 0.4;
    let o = vec2f(cos(a), sin(a));
    occ += max(th(p.xz + o * 1.5) - p.y, 0.0) / 1.5 + max(th(p.xz + o * 5.0) - p.y, 0.0) / 5.0;
  }
  let ao = clamp(1.0 - occ * 0.22, 0.25, 1.0);
  if (under) {
    let dpt = waterLevel - p.y;
    let att = exp(-(W_ABS + W_SCA) * dpt / max(L.y, 0.25));
    // kaustiky z hladiny promítnuté na dno; pěna nad bodem (kde do vody vstoupil lomený paprsek) stíní
    var foamAbove = 0.0;
    if (surfW(p.xz) > 0.0) {
      let entry = p.xz - surfU.caus2.xy * (p.y - waterLevel);
      foamAbove = smoothstep(0.17, 0.55, surfAt(entry).y) * surfW(entry);
    }
    sunE *= att * causticGain(p, dpt) * (1.0 - 0.8 * foamAbove);
    ambE *= 1.0 - 0.5 * foamAbove;
    moonE *= att;
    ambE *= exp(-(W_ABS + W_SCA) * dpt * 1.6);
  }
  let bounce = g.sun_e.rgb * 0.06 * max(n.y, 0.0) * vec3f(0.8, 0.7, 0.55) * (1.0 - g.sky_amb.w * 0.5);
  var amb = (ambE * (0.55 + 0.45 * n.y) + bounce) * ao;
  if (!under && camdN < 160.0) {
    // trasované GI zblízka (2 paprsky, TAA zprůměruje), do dálky plynulý přechod na odhad
    let gi = giIrradiance(p + n * 0.04, n, 2) * clamp(0.6 + ao * 0.4, 0.0, 1.0);
    amb = mix(gi, amb, smoothstep(100.0, 160.0, camdN));
  }
  // písek: zakrytí oblohy vlastním reliéfem (stopy, krátery, nory) s barevnými mezi-odrazy a světlo
  // od osvětlených stěn – důlky zůstanou teplé, ne černé (podle Swash bed_enclosure)
  let sandW = (1.0 - max(rock, steep)) * (1.0 - grassAmt) * (1.0 - creepAmt) * (1.0 - litterAmt);
  var glow = 0.0;
  if (camdN < 25.0 && sandW > 0.05 && sandMoist(p.xz) >= 0.0) {
    let enc = sandEnclosure(p.xz, p.y + sd.x, 0.26);
    let k = (1.0 - smoothstep(18.0, 25.0, camdN)) * sandW;
    amb *= mix(vec3f(1.0), sandMultibounce(enc.x, albedo), k);
    glow = enc.y * k;
  }
  let nvS = max(dot(n, -rd), 0.02);
  let sigmaS = mix(0.85, 0.35, wet);
  let difS = sandDiffuse(albedo, sigmaS, ndl, nvS, dot(L, -rd));
  var col = mix(albedo / PI * ndl, difS, sandW) * sunE + albedo / PI * (moonE + amb);
  col += albedo * glow * g.sun_e.rgb * cloudShadow(p) / PI * vec3f(0.47, 0.367, 0.26) * vec3f(0.78, 0.60, 0.44) * 2.0 * select(1.0, 0.0, under);
  // lesk mokrého písku a kamene (GGX, F0 = 0.02 vodní film)
  let rough = mix(0.8, 0.18, sat);
  let h = normalize(L - rd);
  let nh = max(dot(n, h), 0.0);
  let a2 = rough * rough * rough * rough;
  let dd = nh * nh * (a2 - 1.0) + 1.0;
  let D = a2 / (PI * dd * dd);
  let F = 0.02 + 0.98 * pow(1.0 - max(dot(h, -rd), 0.0), 5.0);
  col += sunE * ndl * D * F * 0.25 * mix(0.3, 1.0, sat);
  // odlesky krystalových plošek jednotlivých zrn (třpyt suchého písku na slunci)
  col += sunE * ndl * glint * pow(max(dot(gfn, h), 0.0), 800.0) * 0.5;
  // tenká vrstva vody ze simulace (dobíhající vlna, stékající voda): zrcadlový film, zákal, pěna
  if (swT > 0.0 && simT.x > 0.0004 && !under) {
    let film = smoothstep(0.0004, 0.006, simT.x) * swT;
    let e2 = 0.05;
    let gx = (simSurfH(p.xz + vec2f(e2, 0.0)) - simSurfH(p.xz - vec2f(e2, 0.0))) / (2.0 * e2);
    let gz = (simSurfH(p.xz + vec2f(0.0, e2)) - simSurfH(p.xz - vec2f(0.0, e2))) / (2.0 * e2);
    let tt = g.world.z;
    let rip = vec2f(noise2(p.xz * 9.0 + vec2f(tt * 1.3, 0.0)), noise2(p.xz * 9.0 + vec2f(0.0, tt * 1.1) + 7.0)) - 0.5;
    let nf = normalize(vec3f(-gx + rip.x * 0.06, 1.0, -gz + rip.y * 0.06));
    let cosv = clamp(dot(-rd, nf), 0.0, 1.0);
    let Ff = 0.02 + 0.98 * pow(1.0 - cosv, 5.0);
    let rr2 = reflect(rd, nf);
    var refl = sky(rr2, false) * (1.0 - 0.6 * g.sky_amb.w);
    // odlesk slunce na hladině filmu (GGX, drsnost 0,06)
    let hf = normalize(L - rd);
    let nhf = max(dot(nf, hf), 0.0);
    let a2f = 0.06 * 0.06 * 0.06 * 0.06;
    let ddf = nhf * nhf * (a2f - 1.0) + 1.0;
    refl += sunE * max(dot(nf, L), 0.0) * a2f / (PI * ddf * ddf) / max(4.0 * cosv * max(dot(nf, L), 0.05), 0.05);
    // zákal: zvířený písek
    let turb = clamp(simT.w * 1.5, 0.0, 1.0);
    let sedCol = vec3f(0.42, 0.36, 0.26) / PI * (sunE * max(L.y, 0.0) * 0.6 + g.sky_amb.rgb);
    var under2 = mix(col * 0.92, sedCol, turb * smoothstep(0.003, 0.04, simT.x) * 0.8);
    var fc = mix(under2, refl, Ff);
    col = mix(col, fc, film);
  }
  // odtékající film: lesklé skvrny vody na písku, který právě osychá po vlně
  if (swT > 0.0 && simT.x <= 0.0006 && !under && sandW > 0.3) {
    let gloss = smoothstep(0.90, 1.0, simT.z) * swT;
    let pixS = pixelFoot(camdN, max(dot(n, -rd), 0.05));
    let fm = sandFilm(p.xz, gloss, sd.x, pixS);
    if (fm.x + fm.y > 0.0) {
      let skin = normalize(n + vec3f(-fm.z, 0.0, -fm.w));
      let nv = clamp(dot(skin, -rd), 0.02, 1.0);
      let Fs = 0.02 + 0.98 * pow(1.0 - nv, 5.0);
      let rf = reflect(rd, skin);
      let mirror = sky(normalize(vec3f(rf.x, abs(rf.y), rf.z)), false) * (1.0 - 0.6 * g.sky_amb.w);
      let hf = normalize(L - rd);
      let a2f = 0.12 * 0.12 * 0.12 * 0.12;
      let nhf = max(dot(skin, hf), 0.0);
      let ddf = nhf * nhf * (a2f - 1.0) + 1.0;
      let glintF = a2f / (PI * ddf * ddf) / max(4.0 * nv * max(dot(skin, L), 0.05), 0.05) * max(dot(skin, L), 0.0) * (0.02 + 0.98 * pow(1.0 - max(dot(hf, -rd), 0.0), 5.0));
      // pod filmem písek nemá rozhraní se vzduchem: tmavší, bez vlastního lesku
      col = mix(col, col * (1.0 - Fs) * 0.80 + mirror * Fs + sunE * glintF, fm.x);
      // nasáklý okraj: hladký, lesklý
      let hM = pow(max(dot(n, hf), 0.0), 60.0) * 0.08;
      col += sunE * hM * fm.y * (1.0 - fm.x) * max(dot(n, L), 0.0);
    }
  }
  // pěna na filmu a pěna, která zůstala ležet na odtékajícím písku: krajka unášená proudem (Swash)
  if (swT > 0.0 && simT.y > 0.003 && !under) {
    let e3 = surfU.window.z;
    let dsx = (surfAt(p.xz + vec2f(e3, 0.0)).y - surfAt(p.xz - vec2f(e3, 0.0)).y) / e3;
    let dsz = (surfAt(p.xz + vec2f(0.0, e3)).y - surfAt(p.xz - vec2f(0.0, e3)).y) / e3;
    let fo = foamLook(p.xz, simT.y * 2.0 * swT, vec2f(dsx, dsz) * 2.0, simT.x, pixelFoot(camdN, max(dot(n, -rd), 0.05)), true);
    let fw = foamShade(fo, n, sunE + g.moon_e.rgb * max(g.moon_dir.y, 0.0), g.sky_amb.rgb);
    col = col * (1.0 - fw.w) + fw.rgb;
    gMove = max(gMove, fw.w * smoothstep(0.05, 0.35, length(torBil(flowTex, p.xz).xy)) * swT);
  }
  return col;
}


fn shadePalm(p: vec3f, rd: vec3f, mat: f32, idx: u32) -> vec3f {
  var n = palmNormal(idx, p);
  let leaf = mat > 1.5 && mat < 2.5;
  if (leaf && dot(n, rd) > 0.0) { n = -n; }
  let a = palms[idx * 2u];
  var albedo = vec3f(0.36, 0.32, 0.27) * (0.8 + 0.25 * noise2(vec2f(p.y * 8.0, a.x)));
  albedo *= 0.75 + 0.25 * smoothstep(0.2, 0.8, fract((p.y - a.y) * 3.2));
  var rough = 0.85;
  if (leaf) {
    let hv = hash12(vec2f(f32(idx), 3.0));
    albedo = mix(vec3f(0.10, 0.20, 0.05), vec3f(0.24, 0.30, 0.08), hv) * (0.8 + 0.3 * noise2(p.xz * 3.0));
    rough = 0.5;
  } else if (mat > 2.5) {
    albedo = vec3f(0.30, 0.26, 0.12);
  }
  let L = g.sun_dir.xyz;
  let ndl = dot(n, L);
  var sh = 0.0;
  if (g.sun_e.g > 0.0) {
    sh = terrainShadow(p + n * 0.05, L) * cloudShadow(p) * palmShadow(p + n * 0.08 + L * 0.05, L);
    if (sh > 0.01) { sh *= plantShadow(p + n * 0.08, L) * vegShadow(p + n * 0.1); }
  }
  var direct = max(ndl, 0.0);
  if (leaf) { direct += max(-ndl, 0.0) * 0.45; } // prosvícení listu
  let ao = select(0.85, 0.6 + 0.4 * clamp((p.y - a.y) / a.w, 0.0, 1.0), leaf);
  var col = albedo / PI * (g.sun_e.rgb * sh * direct + g.moon_e.rgb * max(ndl, 0.0) + g.sky_amb.rgb * (0.55 + 0.45 * n.y) * ao);
  if (leaf) {
    let hh = normalize(L - rd);
    col += g.sun_e.rgb * sh * max(ndl, 0.0) * pow(max(dot(n, hh), 0.0), 40.0) * 0.04;
  }
  return col;
}

fn fog(col: vec3f, t: f32, rd: vec3f, skyc: vec3f) -> vec3f {
  let k = 1.0 - exp(-t * (g.weather.w + 0.000015));
  return mix(col, skyc, k);
}

// odraz z vody: terén nebo obloha (bez mraků, ty se jen naznačí)
fn reflectColor(p: vec3f, r0: vec3f) -> vec3f {
  var r = r0;
  if (r.y < 0.003) { r = normalize(vec3f(r.x, 0.003, r.z)); }
  let t = traceTerrain(p, r, 450.0);
  let sk = sky(r, true);
  var tl = 450.0;
  if (t > 0.0) { tl = t; }
  let tp = tracePalms(p, r, tl, false);
  if (tp.x > 0.0) {
    return fog(shadePalm(p + r * tp.x, r, tp.y, u32(tp.z)), tp.x, r, sky(r, false));
  }
  if (t > 0.0) {
    return fog(shadeTerrain(p + r * t, r, 0.0), t, r, sky(r, false));
  }
  let cl = clouds(p, r, 0.5, 1e9);
  return sk * cl.a + cl.rgb;
}

fn simSurfH(xz: vec2f) -> f32 {
  return th(xz) + sandH(xz) + max(surfAt(xz).x, 0.0);
}
// Podíl slunce, který k místu na hladině propustí voda sama (podle Swash water_shade, MIT): čelo vlny
// vrhá stín na vodu před sebou – při slunci 10° nad obzorem 5,6× delší, než je čelo vysoké.
fn waterShade(xz: vec2f, level: f32) -> f32 {
  let L = g.sun_dir.xyz;
  let across = length(L.xz);
  if (across < 1e-3 || L.y <= 0.0) { return 1.0; }
  let dir = L.xz / across;
  let rise = L.y / across;
  var block = 0.0;
  for (var k = 1; k <= 7; k++) {
    let d = 0.06 * f32(k * k);
    let q = torBil(flowTex, xz + dir * d).w;
    block = max(block, smoothstep(0.0, 0.015 + 0.01 * d, q - level - d * rise));
  }
  return 1.0 - block;
}
// podíl slunečního ozáření (měřeno napříč paprsky), který projde pod hladinu: lom strmě stočí nízké slunce
fn waterBeam(L: vec3f) -> f32 {
  let mu = max(L.y, 0.0);
  let F = 0.02 + 0.98 * pow(1.0 - mu, 5.0);
  return (1.0 - F) * mu / sqrt(max(1.0 - (1.0 - mu * mu) / (1.333 * 1.333), 0.05));
}
// velikost pixelu na povrchu (m) ve vzdálenosti dist pod úhlem cosv
fn pixelFoot(dist: f32, cosv: f32) -> f32 {
  return dist * 2.0 * g.cam_pos.w / g.res.y / sqrt(max(cosv, 0.15));
}

fn shadeWater(p: vec3f, rd: vec3f, dist: f32) -> vec3f {
  let w = waterH(p.xz);
  var n = normalize(vec3f(-w.y, 1.0, -w.z));
  // v simulovaném pásmu příboje normála ze skutečné simulované hladiny (čela vln, proudění kolem kamenů)
  let swv = surfW(p.xz) * (1.0 - smoothstep(0.75, 0.95, -th(p.xz)));
  var simS = vec4f(0.0);
  var flow = vec4f(0.0);
  var simSlope = vec2f(0.0);
  if (swv > 0.0) {
    simS = surfAt(p.xz);
    flow = torBil(flowTex, p.xz);
    let e = 0.06;
    let gx = (simSurfH(p.xz + vec2f(e, 0.0)) - simSurfH(p.xz - vec2f(e, 0.0))) / (2.0 * e);
    let gz = (simSurfH(p.xz + vec2f(0.0, e)) - simSurfH(p.xz - vec2f(0.0, e))) / (2.0 * e);
    simSlope = vec2f(gx, gz);
    n = normalize(mix(n, normalize(vec3f(-gx, 1.0, -gz) + vec3f(-w.y, 0.0, -w.z) * 0.15), swv));
  }
  let nWave = n;
  let tt = g.world.z;
  let fade = exp(-dist * 0.012);
  // Krátké vlnky jedou na delší vlně: na stoupajícím čele se zhušťují, za hřebenem vyhlazují
  // (hydrodynamická modulace, ~10 % energie vlnek na 0,01 sklonu; podle Swash surface_at).
  let depthHere = max(w.x - th(p.xz), 0.0);
  let rising = flow.z / sqrt(9.81 * max(depthHere, 0.05));
  let bore = smoothstep(0.1, 0.2, length(simSlope));
  let rippleMod = 1.0 + 5.0 * clamp(rising, -0.1, 0.1) * (1.0 - bore) * smoothstep(0.35, 0.9, depthHere) * swv;
  let m1 = vec2f(noise2(p.xz * 1.7 + vec2f(tt * 0.9, tt * 0.4)), noise2(p.xz * 1.7 + vec2f(-tt * 0.5, tt * 0.8) + 9.0)) - 0.5;
  let m2 = vec2f(noise2(p.xz * 5.3 + vec2f(tt * 1.4, 0.0)), noise2(p.xz * 5.3 + vec2f(0.0, tt * 1.3) + 4.0)) - 0.5;
  n = normalize(n + vec3f(m1.x + m2.x * 0.5, 0.0, m1.y + m2.y * 0.5) * (0.12 + g.weather.x * 0.012) * fade * rippleMod);
  if (dot(n, -rd) < 0.02) { n = normalize(n + (-rd) * 0.1); }
  // Fresnel z vlnové normály (jemný šumový detail by dělal tečkované mísení odrazu a dna)
  let cosi = clamp(dot(-rd, normalize(mix(nWave, n, 0.25))), 0.0, 1.0);
  let F = 0.02 + 0.98 * pow(1.0 - cosi, 5.0);
  let refl = reflectColor(p + n * 0.03, reflect(rd, n));
  let L = g.sun_dir.xyz;

  // vlastní stín vody: čelo vlny zastíní slunce vodě před sebou (dno pod ním dál vidí oblohu)
  var shade = 1.0;
  if (swv > 0.0 && dist < 80.0) { shade = mix(1.0, waterShade(p.xz, w.x), swv); }
  let shadeGround = mix(0.37, 1.0, shade);

  // pěna (Swash foam.wgsl): hustota ze simulace porovnaná s krajkou unášenou proudem; mimo okno
  // simulace hustota z analytického příboje a klidný vzor
  let thin = w.x - th(p.xz);
  let along = dot(p.xz, vec2f(0.6, 0.8)) * 0.05;
  let swash = 0.18 + 0.14 * sin(tt * 0.55 + along * 6.0 + noise2(p.xz * 0.05) * 4.0);
  let front = smoothstep(0.06, 0.0, abs(thin - swash * 0.35)) * smoothstep(0.0, 0.02, thin);
  let behind = smoothstep(swash * 0.4, 0.0, thin) * 0.5;
  let crest = smoothstep(0.55, 0.9, w.w);
  let procD = clamp(front * 1.3 + behind + crest * 1.2, 0.0, 2.0);
  var density = procD;
  var densSlope = vec2f(0.0);
  if (swv > 0.0) {
    let e = surfU.window.z;
    let simD = simS.y * 2.0;
    let dsx = (surfAt(p.xz + vec2f(e, 0.0)).y - surfAt(p.xz - vec2f(e, 0.0)).y) / e;
    let dsz = (surfAt(p.xz + vec2f(0.0, e)).y - surfAt(p.xz - vec2f(0.0, e)).y) / e;
    density = mix(procD, max(simD, crest * 1.2 * smoothstep(0.6, 0.9, -th(p.xz))), swv);
    densSlope = vec2f(dsx, dsz) * swv;
  }
  let px = pixelFoot(dist, cosi);
  let fo = foamLook(p.xz, density, densSlope, thin, px, swv > 0.01);
  let foamCov = clamp(fo.white + fo.film, 0.0, 1.0);

  // lom: pohled na dno přes vodní sloupec
  let rr = refract(rd, n, 1.0 / 1.333);
  let tb = traceTerrain(p, rr, 70.0);
  var floorc = vec3f(0.0);
  var path = 70.0;
  let tbw = traceBoulders(p, rr, select(70.0, tb, tb > 0.0), false);
  if (tbw.x > 0.0) {
    path = tbw.x;
    floorc = shadeBoulder(p + rr * tbw.x, rr, u32(tbw.y));
  } else if (tb > 0.0) {
    path = tb;
    floorc = shadeTerrain(p + rr * tb, rr, w.x);
  } else {
    // tenká voda u břehu: paprsek začal pod terénem a nic nenašel – dno je přímo pod hladinou
    let depth = max(w.x - th(p.xz), 0.0);
    if (depth < 3.0) {
      path = depth / max(-rr.y, 0.15);
      floorc = shadeTerrain(vec3f(p.x, th(p.xz), p.z), rr, w.x);
    }
  }
  floorc *= shadeGround;
  // Absorpce a jednonásobný rozptyl (podle Swash water.wgsl): světlo, které rozptyl vrací, samo
  // slábne cestou dolů; zvířený písek a bubliny přidávají rozptyl a barví vodu do písková.
  let murk = clamp(simS.w * 1.5, 0.0, 1.0) * swv * 6.0;
  let bubbles = clamp(simS.y, 0.0, 1.0) * swv * 0.8;
  let scat = W_SCA + murk * vec3f(0.9, 0.75, 0.55) + bubbles;
  let sigma = W_ABS + scat;
  let trans = exp(-sigma * path);
  let down = W_ABS * 1.15 + 0.25 * scat;
  let cc = sigma + down * max(-rr.y, 0.05) * 1.35;
  let tint = mix(vec3f(1.0), vec3f(0.62, 0.5, 0.34) * 1.6, clamp(murk / (murk + 0.2), 0.0, 1.0));
  // čelo vlny odvrácené od nízkého slunce nedostane slunce skrz sebe: leží ve vlastním modrém stínu
  let facing = dot(nWave, L);
  let sunIn = (g.sun_e.rgb * cloudShadow(p) * shade * smoothstep(-0.05, 0.12, facing) * waterBeam(L) + g.moon_e.rgb * 0.08) * 0.085;
  let source = (sunIn + g.sky_amb.rgb / PI * 0.24) * tint;
  let volume = scat * source * (1.0 - exp(-cc * path)) / cc;
  let refr = floorc * trans + volume;
  var col = mix(refr, refl, F);

  let sh = cloudShadow(p) * shade;
  let sunE = g.sun_e.rgb * sh + g.moon_e.rgb * max(g.moon_dir.y, 0.0);
  let fw = foamShade(fo, nWave, sunE, g.sky_amb.rgb);
  col = col * (1.0 - fw.w) + fw.rgb;
  gMove = max(gMove, fw.w * smoothstep(0.05, 0.35, length(flow.xy)) * swv);
  return col;
}

// ---------------------------------------------------------------- hlavní
@fragment
fn fs(in: VSOut) -> @location(0) vec4f {
  gPix = in.pos.xy;
  let px = in.pos.xy + g.res.zw;
  let ndc = vec2f(px.x / g.res.x * 2.0 - 1.0, 1.0 - px.y / g.res.y * 2.0);
  let tanf = g.cam_pos.w;
  let rd = normalize(g.cam_fwd.xyz + g.cam_right.xyz * ndc.x * tanf * g.cam_fwd.w + g.cam_up.xyz * ndc.y * tanf);
  let ro = g.cam_pos.xyz;
  let jit = hash12(in.pos.xy + vec2f(g.world.w * 7.31, g.world.w * 3.17));

  let skyc = sky(rd, false);
  let camWater = waterH(ro.xz).x;

  // kamera pod hladinou
  if (ro.y < camWater) {
    let tt = traceTerrain(ro, rd, 120.0);
    var col = vec3f(0.0);
    var dist = 120.0;
    if (tt > 0.0 && (rd.y <= 0.0 || tt < (camWater - ro.y) / max(rd.y, 1e-4))) {
      dist = tt;
      col = shadeTerrain(ro + rd * tt, rd, camWater);
    } else if (rd.y > 0.0) {
      dist = (camWater - ro.y) / rd.y;
      let r = refract(rd, vec3f(0.0, -1.0, 0.0), 1.333);
      if (dot(r, r) > 0.0) {
        col = sky(r, true) * 0.95;
      } else {
        col = g.sky_amb.rgb / PI * 0.05 * vec3f(0.2, 0.6, 0.7);
      }
    }
    let ext = W_ABS + W_SCA;
    let tr = exp(-ext * dist);
    let inl = (g.sun_e.rgb * 0.1 + g.sky_amb.rgb / PI) * exp(-ext * max(-ro.y, 0.0)) * (W_SCA / ext);
    return vec4f(col * tr + inl * (1.0 - tr), min(dist, FAR));
  }

  // vegetace (rasterizovaná geometrie): vzdálenost omezí trasování všeho za ní
  let veg = textureLoad(vegTex, vec2i(in.pos.xy), 0);
  let vdist = veg.a;
  var tw = traceWater(ro, rd);
  if (tw > vdist) { tw = -1.0; }
  var tmax = min(6000.0, vdist);
  if (tw > 0.0) { tmax = tw; }
  let tt = traceTerrain(ro, rd, tmax);
  var tlim = tmax;
  if (tt > 0.0) { tlim = tt; }
  var tp = vec3f(-1.0, 0.0, 0.0);
  if (su.p0.w < 0.5) { tp = tracePalms(ro, rd, min(tlim, 900.0), false); }
  var tnear = min(tlim, 900.0);
  if (tp.x > 0.0) { tnear = tp.x; }
  let tq = tracePlants(ro, rd, tnear, false);
  if (tq.x > 0.0) { tnear = tq.x; }
  let tbo = traceBoulders(ro, rd, tnear, false);
  if (tbo.x > 0.0) { tnear = tbo.x; }
  let tsn = traceStones(ro, rd, tnear);
  var col = vec3f(0.0);
  var dist = FAR;
  if (tsn.x > 0.0) {
    dist = tsn.x;
    col = fog(shadeStone(ro + rd * tsn.x, rd, u32(tsn.y)), tsn.x, rd, skyc);
  } else if (tbo.x > 0.0) {
    dist = tbo.x;
    col = fog(shadeBoulder(ro + rd * tbo.x, rd, u32(tbo.y)), tbo.x, rd, skyc);
  } else if (tq.x > 0.0) {
    dist = tq.x;
    col = fog(shadePlant(ro + rd * tq.x, rd, tq.y, u32(tq.z)), tq.x, rd, skyc);
  } else if (tp.x > 0.0) {
    dist = tp.x;
    col = fog(shadePalm(ro + rd * tp.x, rd, tp.y, u32(tp.z)), tp.x, rd, skyc);
  } else if (tt > 0.0) {
    dist = tt;
    col = fog(shadeTerrain(ro + rd * tt, rd, 0.0), tt, rd, skyc);
  } else if (tw > 0.0) {
    dist = tw;
    col = fog(shadeWater(ro + rd * tw, rd, tw), tw, rd, skyc);
  } else if (rd.y < 0.0) {
    // paprsek dolů bez zásahu (moře za dosahem trasování z výšky): odraz oblohy s Fresnelem
    let mr = vec3f(rd.x, -rd.y, rd.z);
    let F = 0.02 + 0.98 * pow(1.0 - max(-rd.y, 0.0), 5.0);
    col = sky(mr, false) * F * (1.0 - 0.85 * g.sky_amb.w) + g.sky_amb.rgb / PI * 0.03 * (1.0 - F);
    let cl = clouds(ro, rd, jit, 1e9);
    col = col * cl.a + cl.rgb;
  } else {
    let cl = clouds(ro, rd, jit, 1e9);
    col = sky(rd, true) * cl.a + cl.rgb;
  }
  if (vdist < dist) {
    dist = vdist;
    col = fog(veg.rgb, vdist, rd, skyc);
  }
  // kamera nad spodní hranicí mraků: mraky leží mezi kamerou a povrchem
  if (dist < FAR && ro.y > CLOUD_BASE - 50.0) {
    let cl = clouds(ro, rd, jit, dist);
    col = col * cl.a + cl.rgb;
  }
  // ochrana HDR bufferu (fp16): žádné NaN, záporné ani nekonečné hodnoty
  if (any(col != col)) { col = vec3f(0.0); }
  // záporná vzdálenost = pohyblivá pěna (TAA použije kratší historii)
  return vec4f(clamp(col, vec3f(0.0), vec3f(60000.0)), min(dist, FAR) * select(1.0, -1.0, gMove > 0.25));
}
