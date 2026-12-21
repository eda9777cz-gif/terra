// Vegetace jako geometrie (vkládá se za common.wgsl a scene.wgsl – sdílí stíny, oblohu a funkce šumu).
// Výstup: rgb = zář (bez mlhy, tu přidá scéna), a = vzdálenost od kamery (m).
struct VegU {
  vp: mat4x4f,
  cam: vec4f,
  lod: vec4f, // x, y = hranice LOD0→1, LOD1→2; z, w = poloviční šířky pásem přechodu
};
@group(2) @binding(0) var<storage, read> vinst: array<vec4f>;
@group(2) @binding(1) var<storage, read> vis: array<u32>;
@group(2) @binding(2) var<uniform> vu: VegU;
@group(2) @binding(3) var<storage, read> leaves: array<vec4f>;
// počet úseků listu (řapík + čepel) – podle úrovně detailu nastaví pipeline
override LEAF_SEGS: u32 = 6u;
// ladění: listy obarvené podle tvaru (TERRA_LEAF_DEBUG=1): jehlice fialově, lopatkovité žlutě
override LEAF_DEBUG: bool = false;

struct VIn {
  @location(0) pos: vec3f,
  @location(1) oct: vec2f,
  @location(2) packed: u32,
  @location(3) bk: vec3f,
};

fn octDecode(e: vec2f) -> vec3f {
  var n = vec3f(e.x, e.y, 1.0 - abs(e.x) - abs(e.y));
  if (n.z < 0.0) {
    let xy = (1.0 - abs(n.yx)) * select(vec2f(-1.0), vec2f(1.0), n.xy >= vec2f(0.0));
    n = vec3f(xy, n.z);
  }
  return normalize(n);
}
struct VOut {
  @builtin(position) clip: vec4f,
  @location(0) wp: vec3f,
  @location(1) n: vec3f,
  @location(2) @interpolate(flat) mat: u32,
  @location(3) var_ao: vec2f,
  @location(4) t: f32,
  @location(5) @interpolate(flat) leaf: vec4f,
  @location(6) @interpolate(flat) bark: vec4f,
  @location(7) lp: vec3f,
  @location(8) loc: vec3f,
  @location(9) @interpolate(flat) barkp: vec4f,
  @location(10) across: f32,
  // rozsah hashe pixelu, který patří této úrovni detailu (prolnutí LOD)
  @location(11) @interpolate(flat) lodr: vec2f,
  // kůra podél větve: úhel 0..1, délka podél osy (m), poloměr (m); 0 = stará parametrizace
  @location(12) bk: vec3f,
};

// variace, okluze, poloha napříč listem: u listů (mat 1, 2) variace a okluze po 4 bitech
fn decodeVA(packed: u32) -> vec3f {
  let mat = packed & 255u;
  if (mat == 1u || mat == 2u) {
    let b = (packed >> 8u) & 255u;
    return vec3f(f32(b >> 4u) / 15.0, f32(b & 15u) / 15.0, f32((packed >> 16u) & 255u) / 255.0);
  }
  return vec3f(f32((packed >> 8u) & 255u) / 255.0, f32((packed >> 16u) & 255u) / 255.0, 0.5);
}

@vertex
fn vs_veg(v: VIn, @builtin(instance_index) ii: u32) -> VOut {
  return vegVert(v.pos, octDecode(v.oct), v.packed, v.bk, ii);
}

// List z popisu (vertex pulling): vertex_index = list · 12·LEAF_SEGS + vrchol (draw začíná na
// prvním listu prototypu, `first_vertex` = první list · 12·LEAF_SEGS).
@vertex
fn vs_leaf(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
  let per = 12u * LEAF_SEGS;
  var lf = leafVertex(vi / per, vi % per, LEAF_SEGS);
  if (lf.shape == 8u) {
    // Větévky přesličníku (~1 mm) jsou zdálky užší než pixel a koruna by „zmizela“ (holé větve).
    // Šířka se proto drží aspoň na ~0,9 px (náhrada pokrytí za stovky tisíc skutečných větévek).
    let ins = vis[ii] & 0x3FFFFFFFu;
    let c0 = vinst[ins * 7u];
    let c1 = vinst[ins * 7u + 1u];
    let c2 = vinst[ins * 7u + 2u];
    let wpos = c0.xyz * lf.pos.x + c1.xyz * lf.pos.y + c2.xyz * lf.pos.z + vec3f(c0.w, c1.w, c2.w);
    let px = 2.0 * length(wpos - vu.cam.xyz) * g.cam_pos.w / max(g.res.y, 1.0);
    let wmin = 0.45 * px / max(length(c0.xyz), 1e-3);
    lf.pos += lf.sdir * max(wmin - lf.hw, 0.0);
  }
  let q4 = vec2u(clamp(lf.va, vec2f(0.0), vec2f(1.0)) * 15.0 + 0.5);
  // tenké větévky přesličníku se netřepetají jako čepele (jinak by je TAA rozmazalo do pásků)
  let tq = select(u32(lf.t * 255.0 + 0.5), 0u, lf.shape == 8u);
  var packed = 1u | (((q4.x << 4u) | q4.y) << 8u) | (u32(lf.across * 255.0 + 0.5) << 16u) | (tq << 24u);
  if (LEAF_DEBUG) {
    let code = select(select(0.0, 0.3, lf.shape == 6u), 0.9, lf.shape == 8u);
    packed = 10u | (u32(code * 255.0) << 16u);
  }
  return vegVert(lf.pos, lf.nrm, packed, vec3f(0.0), ii);
}

fn vegVert(vpos: vec3f, nl: vec3f, vpacked: u32, vbk: vec3f, ii: u32) -> VOut {
  let raw = vis[ii];
  let i = raw & 0x3FFFFFFFu;
  let lodl = raw >> 30u;
  let c0 = vinst[i * 7u];
  let c1 = vinst[i * 7u + 1u];
  let c2 = vinst[i * 7u + 2u];
  var wp = c0.xyz * vpos.x + c1.xyz * vpos.y + c2.xyz * vpos.z + vec3f(c0.w, c1.w, c2.w);
  // palmy: kvadratický náklon kmene (shodný se SDF palmou a kolizí hráče)
  let e = vinst[i * 7u + 5u];
  if (e.w > 0.5 && e.w < 1.5) {
    let hy0 = max(wp.y - c1.w, 0.0);
    wp += vec3f(e.x, 0.0, e.y) * hy0 * hy0 / e.z;
  }
  var o: VOut;
  o.bk = vbk;
  o.n = normalize(c0.xyz * nl.x + c1.xyz * nl.y + c2.xyz * nl.z);
  // vítr: ohyb celé rostliny ~ výška² (konzola s tuhostí kmene) a nárazy; listy se chvějí
  let wspd = g.weather.x;
  let wdir = vec3f(cos(g.weather.y), 0.0, sin(g.weather.y));
  let tt = g.world.z;
  let ph = c0.w * 0.37 + c2.w * 0.21;
  let hy = max(wp.y - c1.w, 0.0);
  let windk = select(1.0, 0.0, e.w > 1.5); // tělo hráče se ve větru neohýbá
  let gust = 0.6 + 0.3 * sin(tt * 1.1 + ph) + 0.15 * sin(tt * 2.7 + ph * 1.7) + 0.1 * sin(tt * 4.3 + ph * 0.6);
  // Tlustý kmen je tuhý (tuhost ~ r⁴): ve větru se znatelně pohybuje koruna a konce větví, ne spodek
  // kmene. Ohyb proto roste až v horní části (nad ~40 % výšky) a s vzdáleností od osy kmene (větve).
  let H = max(e.z, 0.5);
  let crownW = smoothstep(0.35, 1.0, hy / H);
  let rAx = length(vec2f(wp.x - c0.w, wp.z - c2.w));
  let branchW = min(rAx * rAx * 0.02, 0.6) * smoothstep(0.25, 0.6, hy / H);
  let bend = 0.00004 * wspd * wspd * hy * hy * gust * windk * select(1.0, crownW, e.w < 0.5);
  let sway = 0.0035 * wspd * wspd * branchW * windk * select(0.0, 1.0, e.w < 0.5) * sin(tt * 1.9 + ph * 2.3 + rAx * 0.7);
  wp += wdir * (bend + sway * 0.1) - vec3f(0.0, bend * bend / max(hy, 0.5) * 0.5, 0.0) + vec3f(-wdir.z, 0.0, wdir.x) * sway * 0.05;
  let mat = vpacked & 255u;
  // průchod keřem: listy a větvičky v dosahu hráče se rozkývají
  let dPl = length(vec2f(wp.x, wp.z) - vu.cam.xz);
  let nearP = (1.0 - smoothstep(0.4, 1.3, dPl)) * step(abs(wp.y - (vu.cam.y - 0.8)), 1.4) * windk;
  if (nearP > 0.0 && e.w < 0.5) {
    let away = normalize(vec3f(wp.x - vu.cam.x, 0.0, wp.z - vu.cam.z) + vec3f(1e-4, 0.0, 0.0));
    wp += away * nearP * 0.12 + vec3f(sin(tt * 9.0 + wp.x * 7.0), 0.0, cos(tt * 8.0 + wp.z * 7.0)) * nearP * 0.02;
  }
  if (mat == 1u || mat == 2u) {
    let tl = f32(vpacked >> 24u) / 255.0;
    let hsh = fract(sin(dot(vpos, vec3f(12.9898, 78.233, 37.719))) * 43758.5453);
    let flutter = (0.004 + 0.0025 * wspd) * tl * sin(tt * (7.0 + 5.0 * hsh) + hsh * 6.28 + ph);
    wp += o.n * flutter + wdir * abs(flutter) * 0.5;
  }
  o.clip = vu.vp * vec4f(wp, 1.0);
  o.wp = wp;
  o.mat = vpacked & 255u;
  let va = decodeVA(vpacked);
  o.var_ao = va.xy;
  o.across = va.z;
  o.t = f32(vpacked >> 24u) / 255.0;
  o.leaf = vinst[i * 7u + 3u];
  o.bark = vinst[i * 7u + 4u];
  o.lp = vpos + vec3f(f32(i) * 7.31, 0.0, f32(i) * 3.17);
  o.loc = vpos;
  o.barkp = vinst[i * 7u + 6u];
  // prolnutí LOD: podíl pixelů pro tuto úroveň podle vzdálenosti středu instance
  let ctr = vec3f(c0.w, c1.w + e.z * 0.5, c2.w);
  let dist = length(ctr - vu.cam.xyz);
  let f01 = smoothstep(vu.lod.x - vu.lod.z, vu.lod.x + vu.lod.z, dist);
  let f12 = smoothstep(vu.lod.y - vu.lod.w, vu.lod.y + vu.lod.w, dist);
  if (e.w > 1.5) {
    o.lodr = vec2f(0.0, 2.0);       // tělo hráče a živočichové: vždy
  } else if (lodl == 0u) {
    o.lodr = vec2f(f01, 2.0);
  } else if (lodl == 1u) {
    o.lodr = vec2f(f12, f01);
  } else {
    o.lodr = vec2f(-1.0, f12);
  }
  return o;
}

fn voronoi2(q: vec2f) -> vec3f {
  let i = floor(q);
  let f = q - i;
  var d1 = 9.0;
  var d2 = 9.0;
  var id = 0.0;
  for (var y = -1; y <= 1; y++) {
    for (var x = -1; x <= 1; x++) {
      let gg = vec2f(f32(x), f32(y));
      let o = vec2f(hash12(i + gg), hash12(i + gg + 17.3));
      let d = length(gg + o - f);
      if (d < d1) { d2 = d1; d1 = d; id = hash12(i + gg + 5.1); } else if (d < d2) { d2 = d; }
    }
  }
  return vec3f(d1, d2, id);
}

// Vzor kůry podle druhu (BarkLook): x = jas povrchu, y = brázda 0..1 (tmavá, hluboká).
// u = obvod kmene (m), v = podél kmene (m); sc = velikost prvku, dp = hloubka.
fn barkPattern(u: f32, v: f32, pat: f32, sc: f32, dp: f32, wp: vec3f) -> vec2f {
  var bright = 1.0;
  var groove = 0.0;
  if (pat < 0.5) {
    // podélné brázdy: Voronoi protažený 1 : 3 podél kmene
    let vo = voronoi2(vec2f(u / sc, v / (sc * 3.0)));
    groove = 1.0 - smoothstep(0.0, 0.18, vo.y - vo.x);
    bright = 0.85 + 0.3 * vo.z;
  } else if (pat < 1.5) {
    // kosočtverečné brázdy: dvě sady šikmých rýh
    // (Calophyllum: mělké, protáhlé, nepravidelně se křížící trhliny – žádný pravidelný vzor)
    let wu = u + (noise2(vec2f(u, v * 0.3) * 4.0 / sc) - 0.5) * sc * 0.6;
    let a = abs(fract((wu + v * 0.18) / sc) - 0.5);
    let b = abs(fract((wu - v * 0.18) / sc + 0.37) - 0.5);
    let net = min(a, b) + (noise2(vec2f(u, v) * 9.0 / sc) - 0.5) * 0.12;
    groove = (1.0 - smoothstep(0.02, 0.08, net)) * (0.35 + 0.65 * noise2(vec2f(u * 3.0, v) / sc));
    bright = 0.9 + 0.15 * noise2(vec2f(wu, v * 0.25) * 2.0 / sc);
  } else if (pat < 2.5) {
    // hladká kůra: skvrny, vodorovné lenticely
    let m = fbm2(vec2f(u, v) * 3.0 / sc * 0.1, 3);
    let len = smoothstep(0.86, 0.9, noise2(vec2f(u * 9.0 / sc, v * 40.0 / sc)));
    bright = 0.8 + 0.4 * m + 0.25 * len;
    groove = 0.1 * (1.0 - m);
  } else if (pat < 3.5) {
    // odlupující se plátky: izotropní buňky s různým odstínem
    let vo = voronoi2(vec2f(u, v) / sc);
    groove = 1.0 - smoothstep(0.0, 0.1, vo.y - vo.x);
    bright = 0.7 + 0.55 * vo.z;
  } else if (pat < 4.5) {
    // prstence listových jizev + podélná vlákna
    let r = fract(v / sc);
    groove = smoothstep(0.75, 0.95, r) * (1.0 - smoothstep(0.95, 1.0, r));
    bright = 0.85 + 0.2 * noise2(vec2f(u * 40.0, v * 3.0));
  } else {
    // hrubé podélné šupiny
    let vo = voronoi2(vec2f(u / sc, v / (sc * 2.0)));
    groove = 1.0 - smoothstep(0.0, 0.25, vo.y - vo.x);
    bright = 0.75 + 0.4 * vo.z;
  }
  return vec2f(bright, groove * dp);
}

// Kůra větví: válcové mapování kolem osy kmene na vodorovných větvích dává šikmé „krokvice“ (šev atan2,
// protažení), proto mimo kmen 3D vzor: síť trhlin z hřebenů 3D šumu (izotropní, bez švů).
fn barkPattern3(q: vec3f, pat: f32, sc: f32, dp: f32) -> vec2f {
  let k = q / max(sc, 0.002);
  let w = vec3f(noise3(k * 0.5), noise3(k * 0.5 + 7.1), noise3(k * 0.5 + 3.7)) - 0.5;
  let f = noise3(k * 2.2 + w * 1.5);
  let f2 = noise3(k * 5.0 + w * 2.0);
  var groove = max(1.0 - smoothstep(0.0, 0.16, abs(f - 0.5)), 0.6 * (1.0 - smoothstep(0.0, 0.1, abs(f2 - 0.5))));
  var bright = 0.82 + 0.3 * noise3(k * 0.35 + 5.0);
  if (pat > 1.5 && pat < 2.5) { groove *= 0.15; bright = 0.85 + 0.3 * noise3(k * 0.2); }
  return vec2f(bright, groove * dp);
}


// ---------------------------------------------------------------- kůra z růstu
// Kůra parametrizovaná podél každé větve: θ = úhel po obvodu (0..1), s = délka podél osy (m),
// R = poloměr větve (m). Trhliny vznikají tloustnutím (Lefebvre & Neyret 2002, „Synthesizing bark“):
// mrtvá vnější kůra se při růstu obvodu natahuje, po překročení pevnosti praskne; desky se dál
// rozestupují a dělí. Generace trhlin k vzniká při obvodu C_k = N_k·w0 (N_k = N0·2^k, w0 = šířka desky
// druhu); starší trhliny jsou širší a hlubší (otevření 1 − C_k/C). Počet trhlin po obvodu je celé
// číslo -> vzor je periodický (bez švu). Mladé větvičky jsou hladké s lenticelami.
fn bkHash(a: f32, b: f32) -> f32 {
  return fract(sin(a * 127.1 + b * 311.7) * 43758.5453);
}
fn bkNoise1(col: f32, y: f32, k: f32) -> f32 {
  let i = floor(y);
  let f = y - i;
  let u = f * f * (3.0 - 2.0 * f);
  return mix(bkHash(col + k * 31.0, i), bkHash(col + k * 31.0, i + 1.0), u);
}

// Buňkový šum pro kůru: p.x po obvodu (perioda nk buněk), p.y podél osy; buňka má v metrech rozměr
// pw × cl. Vrací (vzdálenost od hranice buněk v metrech, identita buňky). Hranice je osa úsečky mezi
// dvěma nejbližšími body v prostoru buněk; vzdálenost se počítá v metrech (normála přes inverzní
// transpozici měřítka), takže trhliny mají stejnou šířku podélně i napříč.
fn bkVoronoi(p: vec2f, nk: f32, lvl: f32, pw: f32, cl: f32) -> vec2f {
  let i = floor(p);
  let f = p - i;
  var d1 = 1e9;
  var d2 = 1e9;
  var a = vec2f(0.0);
  var b = vec2f(0.0);
  var id = 0.0;
  for (var yy = -1; yy <= 1; yy++) {
    for (var xx = -1; xx <= 1; xx++) {
      let o = vec2f(f32(xx), f32(yy));
      let cx = (i.x + o.x) - nk * floor((i.x + o.x) / nk);
      let cy = i.y + o.y;
      let h = vec2f(bkHash(cx + lvl * 17.0, cy), bkHash(cx + 41.0 + lvl * 5.0, cy + 13.0));
      let fp = o + 0.1 + 0.8 * h;
      let r = fp - f;
      let d = dot(r, r);
      if (d < d1) {
        d2 = d1;
        b = a;
        d1 = d;
        a = fp;
        id = h.x + h.y * 0.37;
      } else if (d < d2) {
        d2 = d;
        b = fp;
      }
    }
  }
  let m = (a + b) * 0.5 - f;
  let nrm = (b - a) / vec2f(pw, cl);
  return vec2f(abs(dot(m * vec2f(pw, cl), nrm)) / max(length(nrm), 1e-6), id);
}

// vrací (jas desky, hloubka brázdy 0..1, otevření trhlin – stáří kůry 0..1)
fn barkGrowth(bk: vec3f, pat: f32, sc: f32) -> vec3f {
  let R = max(bk.z, 0.002);
  let C = 6.2832 * R;
  let th = fract(bk.x);
  let sv = bk.y;
  var elong = 4.0;
  var wander = 0.75;
  var cross = 0.0;
  if (pat > 0.5 && pat < 1.5) { elong = 2.2; wander = 1.25; }        // kosočtverečné (Calophyllum)
  else if (pat > 2.5 && pat < 3.5) { elong = 1.3; wander = 0.55; cross = 1.0; } // desky
  else if (pat > 4.5) { elong = 3.5; wander = 0.35; cross = 0.6; }   // šupiny (Casuarina)
  let w0 = max(sc, 0.01);
  let n0 = 3.0;
  let lv = log2(max(C / (w0 * n0), 1e-3));
  var groove = 0.0;
  var bright = 1.0;
  var openAll = 0.0;
  let smoothBark = pat > 1.5 && pat < 2.5;
  if (!smoothBark && C > w0 * 1.5) {
    // Síť trhlin: protažený buňkový šum (Voronoi) v souřadnicích (obvod, délka) periodický po obvodu.
    // Hranice buněk = trhliny, které se větví a spojují (anastomóza) jako u skutečné rozpraskané kůry;
    // počet desek po obvodu roste s obvodem (kůra praská tloustnutím), šířka trhlin s otevřením.
    // Druhá úroveň: mělčí mladší trhliny uvnitř desek.
    let open = clamp(1.0 - 2.5 * w0 / C, 0.0, 0.92);
    for (var k = 0; k < 2; k++) {
      let kf = f32(k);
      let nk = max(round(C / (w0 * (1.0 - 0.45 * kf))), 2.0);
      let pw = C / nk;                         // šířka desky (m)
      let cl = w0 * elong * (1.0 + 0.8 * kf); // délka desky (m); mladší trhliny ještě protáhlejší
      // zvlnění trhlin: plynulý šum periodický po obvodu (na válci), ne klikaté čárky
      let ang = th * 6.2832;
      let rw = R / max(pw * 1.6, 1e-3);
      let wq = vec3f(cos(ang) * rw, sin(ang) * rw, sv / (cl * 0.9) + kf * 17.0);
      let warp = (noise3(wq) - 0.5) * wander * 0.9;
      let q = vec2f(th * nk + warp, sv / cl + (noise3(wq * 1.7 + 5.0) - 0.5) * 0.4);
      let vo = bkVoronoi(q, nk, kf, pw, cl);
      let edge = vo.x;                          // vzdálenost od osy trhliny (m)
      let hw = (0.0006 + min(0.2 * w0 * open, 0.3 * pw)) * (1.0 - 0.5 * kf);
      // jádro trhliny (V profil) a zaoblené hrany desek
      let core = 1.0 - smoothstep(hw * 0.25, hw * 1.15 + 0.0004, edge);
      let shoulder = 1.0 - smoothstep(0.0, hw * 2.5 + 0.2 * pw, edge);
      var g = max(core, select(0.15, 0.0, k == 1) * shoulder);
      // příčné trhliny desek a šupin
      if (cross > 0.0 && k == 0) {
        let yc = sv / (cl / cross) + vo.y * 7.0;
        let dy = abs(fract(yc) - 0.5) * (cl / cross);
        let hc = hw * 0.8;
        g = max(g, (1.0 - smoothstep(hc * 0.4, hc * 1.3 + 0.0005, dy)) * smoothstep(0.1, 0.4, open));
      }
      let depth = (0.3 + 0.7 * open) * select(1.0, 0.3, k == 1);
      groove = max(groove, g * depth);
      if (k == 0) {
        // odstín desky podle její identity (stáří, odlupování svrchní vrstvy)
        bright = 0.8 + 0.32 * fract(vo.y * 13.7);
        bright *= 0.9 + 0.2 * noise3(wq * 3.0 + vo.y * 10.0);
      }
    }
    openAll = open;
    // podélná vlákna na hřbetech desek
    bright *= 0.94 + 0.08 * bkNoise1(floor(th * C / 0.003), sv / 0.05, 7.0);
  } else {
    // hladká kůra: skvrny a mramorování
    bright = 0.82 + 0.3 * bkNoise1(floor(th * C / 0.04), sv / 0.12, 2.0) * bkNoise1(floor(th * C / 0.11) + 50.0, sv / 0.3, 3.0) * 1.5;
  }
  // lenticely: vodorovné čárky (protahují se po obvodu s tloušťkou větve), hlavně na mladé a hladké kůře
  let lenW = mix(1.0, 0.25, smoothstep(0.03, 0.15, R)) * select(1.0 - smoothstep(0.02, 0.06, R), 1.0, smoothBark);
  if (lenW > 0.0) {
    let cu = th * C / 0.012;
    let cv = sv / 0.009;
    let ci = floor(vec2f(cu, cv));
    let h = bkHash(ci.x + 3.3, ci.y);
    let f = fract(vec2f(cu, cv)) - 0.5;
    let ll = clamp(0.15 + R * 4.0, 0.15, 0.45);
    let e = length(vec2f(f.x / ll, f.y / 0.16));
    let len = (1.0 - smoothstep(0.7, 1.0, e)) * step(0.62, h) * lenW;
    bright = mix(bright, 1.35, len * 0.7);
    groove = max(groove, len * 0.25);
  }
  // mladá kůra letorostů je hladká
  let young = 1.0 - smoothstep(0.006, 0.02, R);
  groove *= 1.0 - young * 0.9;
  return vec3f(bright, groove, max(openAll, young * -1.0));
}

@fragment
fn fs_veg(in: VOut, @builtin(front_facing) ff: bool) -> @location(0) vec4f {
  // prolnutí LOD: hash pixelu proměnný v čase (TAA ho slije do plynulého přechodu)
  let lh = fract(hash12(floor(in.clip.xy)) + g.world.w * 0.618034);
  if (lh < in.lodr.x || lh >= in.lodr.y) { discard; }
  var n = normalize(in.n);
  let rd = normalize(in.wp - vu.cam.xyz);
  // derivace pro reliéf kůry (musí být v jednotném toku řízení, proto před větvením podle materiálu)
  let rlb = max(length(in.loc.xz), 0.02);
  let ub = atan2(in.loc.z, in.loc.x) * rlb;
  let vb = in.loc.y;
  var dux = dpdx(ub);
  var duy = dpdy(ub);
  if (abs(dux) > 0.3) { dux = 0.0; } // šev atan2
  if (abs(duy) > 0.3) { duy = 0.0; }
  let dvx = dpdx(vb);
  let dvy = dpdy(vb);
  let dpx = dpdx(in.wp);
  let dpy = dpdy(in.wp);
  let dlx = dpdx(in.loc);
  let dly = dpdy(in.loc);
  var dbx = dpdx(in.bk);
  var dby = dpdy(in.bk);
  dbx.x = dbx.x - round(dbx.x); // šev úhlu 1 -> 0
  dby.x = dby.x - round(dby.x);
  let leaf = in.mat == 1u || in.mat == 2u;
  if (leaf && dot(n, rd) > 0.0) { n = -n; } // oboustranný list
  let L = g.sun_dir.xyz;
  var albedo: vec3f;
  var trans = 0.0;
  var rough = 0.8;
  var spec = 0.04;
  if (in.mat == 1u) {
    // list: barva druhu, mladé listy světlejší a žlutější, starší tmavší
    let v = in.var_ao.x;
    albedo = in.leaf.rgb * mix(0.7, 1.3, v) * mix(vec3f(1.0), vec3f(1.12, 1.1, 0.65), v * v * 0.5);
    // textura čepele v souřadnicích listu: x napříč (−1..1), t podél (0 báze .. 1 špička)
    let x = (in.across - 0.5) * 2.0;
    let ax = abs(x);
    let rib = 1.0 - smoothstep(0.0, 0.07, ax);                          // střední žebro
    let ph = in.t * 8.0 - ax * 2.4;                                      // zpeřená žilnatina
    let veinl = 1.0 - smoothstep(0.0, 0.11, abs(fract(ph) - 0.5));
    let veins = max(rib, veinl * smoothstep(0.08, 0.3, ax) * (1.0 - smoothstep(0.8, 0.97, ax)));
    let margin = smoothstep(0.8, 1.0, ax);
    albedo *= 1.0 + 0.28 * rib + 0.12 * veins;                          // žilky světlejší na líci
    albedo = mix(albedo, albedo * vec3f(1.15, 1.05, 0.6), margin * 0.35 + (1.0 - in.t) * 0.1);
    // drobné skvrny, okusy a nekrózy (podle listu, ne podle světa)
    let lh = hash12(floor(in.lp.xz * 7.0) + floor(in.lp.y * 7.0));
    // drobné tečky (ne velké „nálepky“): jen část listů, měkké okraje, nízký kontrast
    let spot = smoothstep(0.78, 0.9, noise2(vec2f(in.across * 14.0, in.t * 30.0) + lh * 37.0)) * step(0.85, lh);
    albedo = mix(albedo, albedo * vec3f(0.75, 0.62, 0.35), spot * 0.5);
    let yellow = smoothstep(0.86, 0.97, lh) * smoothstep(0.3, 1.0, in.t + ax * 0.3);
    albedo = mix(albedo, vec3f(0.42, 0.33, 0.06), yellow * 0.55);
    albedo *= 0.92 + 0.16 * noise2(vec2f(in.across * 40.0, in.t * 90.0) + lh * 11.0); // mezofyl
    // prosvícení: žilky a žebro propouštějí méně světla (tmavé čáry proti slunci)
    trans = in.leaf.w * (1.0 - 0.55 * veins);
    rough = mix(0.55, 0.22, in.bark.w) + 0.15 * margin;
    spec = 0.03 + 0.05 * in.bark.w;
  } else if (in.mat == 10u) {
    // květ plazivky: barva podle druhu (z vertex shaderu v `across`), bez květů -> zelená
    let fcode = in.across;
    albedo = select(select(vec3f(0.06, 0.12, 0.03), vec3f(0.85, 0.6, 0.03), fcode > 0.2), vec3f(0.55, 0.22, 0.55), fcode > 0.5);
    trans = 0.35;
    rough = 0.6;
  } else if (in.mat == 8u || in.mat == 9u) {
    // peří: rybák bílý (průsvitná bílá křídla), nody tmavě hnědý s šedavým temenem
    albedo = select(vec3f(0.09, 0.07, 0.055), vec3f(0.82, 0.82, 0.8), in.mat == 8u) * (0.92 + 0.12 * noise2(in.wp.xz * 60.0));
    trans = select(0.05, 0.45, in.mat == 8u);
    rough = 0.7;
    spec = 0.03;
  } else if (in.mat == 7u) {
    // krunýř kraba ducha: světle pískový, průsvitný chitin; oči (variace 0) černé a lesklé
    let eye = in.var_ao.x < 0.1;
    albedo = select(vec3f(0.42, 0.36, 0.25) * (0.85 + 0.3 * noise2(in.wp.xz * 400.0)), vec3f(0.02, 0.02, 0.02), eye);
    trans = 0.2;
    rough = select(0.5, 0.15, eye);
    spec = select(0.04, 0.06, eye);
  } else if (in.mat == 5u) {
    // kůže: barva podle instance, jemné póry a nerovnosti, podpovrchový rozptyl (zábal světla)
    // jemná variace (prokrvení, opálení) bez vyrážkového šumu
    albedo = in.leaf.rgb * (0.96 + 0.06 * noise3(in.wp * 9.0)) * mix(vec3f(1.0), vec3f(1.06, 0.97, 0.95), noise3(in.wp * 3.0));
    trans = 0.0;
    rough = 0.45;
    spec = 0.028;
  } else if (in.mat == 6u) {
    // tkanina: vazba a vybledlá místa
    albedo = in.bark.rgb * (0.85 + 0.25 * noise2(in.wp.xz * 120.0 + in.wp.y * 120.0));
    rough = 0.95;
    spec = 0.02;
  } else if (in.mat == 4u) {
    // kokosové ořechy: zelené až žlutohnědé, lesklé
    albedo = mix(vec3f(0.12, 0.16, 0.03), vec3f(0.30, 0.22, 0.06), in.var_ao.x);
    rough = 0.45;
    spec = 0.04;
  } else if (in.mat == 2u) {
    albedo = mix(vec3f(0.16, 0.10, 0.05), vec3f(0.33, 0.24, 0.12), in.var_ao.x) * (0.8 + 0.3 * noise2(in.lp.xz * 30.0));
    trans = 0.15;
    rough = 0.9;
  } else {
    if (in.bk.z > 0.0) {
      // kůra z růstové simulace: vzor podél vlastní osy větve
      let sc = in.barkp.y;
      let b0 = barkGrowth(in.bk, in.barkp.x, sc);
      let bxx = barkGrowth(in.bk + dbx, in.barkp.x, sc).y;
      let byy = barkGrowth(in.bk + dby, in.barkp.x, sc).y;
      // límec větve: kůra se v něm vrásní a vzor trhlin slábne (přechod do mateřské kůry)
      let collar = in.t;
      let gr = b0.y * (1.0 - 0.6 * collar);
      let depthM = (0.004 + 0.25 * sc * in.barkp.z) * (0.4 + 0.6 * b0.z);
      let h0 = -gr * depthM;
      let hx = -bxx * (1.0 - 0.6 * collar) * depthM;
      let hy = -byy * (1.0 - 0.6 * collar) * depthM;
      let r1 = cross(dpy, n);
      let r2 = cross(n, dpx);
      let det = dot(dpx, r1);
      if (abs(det) > 1e-12) {
        let grad = sign(det) * ((hx - h0) * r1 + (hy - h0) * r2);
        n = normalize(abs(det) * n - grad * 0.8);
      }
      // brázdy: tmavé, na dně načervenalá živá kůra (lýko prosvítá u čerstvých trhlin)
      let base = in.bark.rgb;
      let inner = base * vec3f(1.05, 0.62, 0.45) * 0.55;
      let youngTwig = 1.0 - smoothstep(0.005, 0.02, in.bk.z);
      var bc = base * 1.15 * b0.x;
      bc = mix(bc, base * vec3f(0.85, 1.0, 0.75) * 1.2, youngTwig * 0.6);   // zelenavé letorosty
      albedo = mix(bc, inner, smoothstep(0.15, 0.9, gr) * (0.7 - 0.4 * b0.z)) * (1.0 - 0.45 * gr);
      // lišejník a řasy na hřbetech desek starší kůry
      let lich = smoothstep(0.6, 0.74, fbm3(in.lp * 2.5, 3)) * in.barkp.w * (1.0 - gr) * smoothstep(0.03, 0.12, in.bk.z);
      albedo = mix(albedo, vec3f(0.40, 0.43, 0.34), lich);
      rough = 0.85 + 0.1 * gr;
    } else {
      // souřadnice po obvodu a podél kmene v prostoru prototypu (kmen = osa Y)
      let rl = max(length(in.loc.xz), 0.02);
      let u = atan2(in.loc.z, in.loc.x) * rl;
      // kmen (blízko osy): válcové mapování s protažením podél kmene; větve: 3D vzor
      let cw = 1.0 - smoothstep(0.25, 0.55, rl);
      var bp = barkPattern3(in.loc, in.barkp.x, in.barkp.y, in.barkp.z);
      var bx = barkPattern3(in.loc + dlx, in.barkp.x, in.barkp.y, in.barkp.z).y;
      var by = barkPattern3(in.loc + dly, in.barkp.x, in.barkp.y, in.barkp.z).y;
      if (cw > 0.0) {
        let bc = barkPattern(u, in.loc.y, in.barkp.x, in.barkp.y, in.barkp.z, in.wp);
        bp = mix(bp, bc, cw);
        bx = mix(bx, barkPattern(u + dux, in.loc.y + dvx, in.barkp.x, in.barkp.y, in.barkp.z, in.wp).y, cw);
        by = mix(by, barkPattern(u + duy, in.loc.y + dvy, in.barkp.x, in.barkp.y, in.barkp.z, in.wp).y, cw);
      }
      // reliéf: výška povrchu = −hloubka brázd; normála z gradientu povrchu (Mikkelsen 2020)
      let depthM = in.barkp.y * 0.35;
      let h0 = -bp.y * depthM;
      let hx = -bx * depthM;
      let hy = -by * depthM;
      let r1 = cross(dpy, n);
      let r2 = cross(n, dpx);
      let det = dot(dpx, r1);
      if (abs(det) > 1e-12) {
        let grad = sign(det) * ((hx - h0) * r1 + (hy - h0) * r2);
        n = normalize(abs(det) * n - grad);
      }
      let base = select(in.bark.rgb, in.bark.rgb * vec3f(1.3, 1.2, 1.05), in.mat == 3u);
      // albedo kůry ~0,15–0,35 (dřív dvojí ztmavení dávalo skoro černé kmeny); brázdy tmavší o polovinu
      albedo = base * 1.1 * bp.x * (1.0 - 0.5 * bp.y) * (0.9 + 0.2 * noise2(in.lp.xz * 9.0 + in.lp.y * 4.0));
      // lišejník: skvrny na návětrné/stinné straně podle vlhkosti
      let lich = smoothstep(0.6, 0.72, fbm3(in.lp * 2.5, 3)) * in.barkp.w * (1.0 - bp.y);
      albedo = mix(albedo, vec3f(0.40, 0.43, 0.34), lich);
      rough = 0.9;
    }
  }
  // stíny: terén, mraky, palmy, stínová mapa vegetace
  let ndl = dot(n, L);
  var sh = 0.0;
  if (g.sun_e.g > 0.0) {
    sh = cloudShadow(in.wp) * vegShadow(in.wp + n * 0.08 + L * 0.06);
    // stínový paprsek terénu začíná aspoň 15 cm nad zemí (jinak drobné objekty u země – krabi,
    // stébla, chodidla – „vidí“ terén pod sebou jako překážku)
    if (sh > 0.01) { sh *= terrainShadow(in.wp + n * 0.05 + vec3f(0.0, 0.15, 0.0), L); }
    if (sh > 0.01) { sh *= palmShadow(in.wp + n * 0.08, L); }
  }
  let ao = in.var_ao.y;
  var direct = max(ndl, 0.0);
  if (in.mat == 5u) {
    // kůže: zábal světla (wrap lighting) jako náhrada podpovrchového rozptylu, načervenalý přechod
    direct = max((ndl + 0.35) / 1.35, 0.0);
  }
  // difuzní průsvit tenkého listu: světlo prošlé čepelí, zabarvené chlorofylem
  // Prosvícení: světlo prochází čepelí ze strany odvrácené od kamery. Stín se testuje v bodě posunutém
  // ke slunci (za list), jinak by list stínil sám sebe a protisvětlo by nikdy nevzniklo. Propustnost
  // listu ~0,3–0,45 v zelené, málo v modré a červené (chlorofyl, PROSPECT); průchozí světlo se rozptyluje
  // dopředu, proto září nejvíc při pohledu proti slunci.
  var transCol = vec3f(0.0);
  if (leaf && ndl < 0.0 && g.sun_e.g > 0.0) {
    var shT = cloudShadow(in.wp) * vegShadow(in.wp + L * 0.25);
    let fwdS = 1.0 + 2.5 * pow(max(dot(rd, L), 0.0), 6.0);
    transCol = albedo * vec3f(0.95, 1.3, 0.45) * trans * (-ndl * 0.6 + 0.4) * fwdS * 1.9 * shT;
  }
  // Nepřímé světlo (Lambert, hemisféra rozdělená na oblohu a zem):
  //  - obloha: zakrytá korunami nad bodem (test ve stínové mapě 2 a 5 m nad bodem – je-li bod pod
  //    povrchem listí viditelným od slunce, je nad ním koruna) – vnitřek koruny je tmavší než okraj;
  //  - zem: světlo odražené od osluněného terénu pod bodem (albedo písku/trávy) – zespodu nasvícené
  //    listy a kmeny, teplý odraz od písku na pláži.
  let skyVis = 0.35 + 0.65 * (0.4 * canopyAt(in.wp + vec3f(0.0, 2.0, 0.0)) + 0.6 * canopyAt(in.wp + vec3f(0.0, 5.0, 0.0)));
  let gy = th(in.wp.xz);
  let gAlb = giAlbedo(in.wp.xz);
  var gLit = g.sky_amb.rgb * 0.6 * skyVis;
  if (g.sun_e.g > 0.0) {
    gLit += g.sun_e.rgb * max(L.y, 0.0) * cloudShadow(in.wp) * vegShadow(vec3f(in.wp.x, gy + 0.1, in.wp.z));
  }
  let groundE = gAlb * gLit * smoothstep(12.0, 0.0, in.wp.y - gy);
  var amb = (g.sky_amb.rgb * skyVis * (0.5 + 0.5 * n.y) + groundE * (0.5 - 0.5 * n.y)) * ao;
  if (leaf) {
    // list propouští i světlo oblohy z druhé strany (spodní listy proti obloze nejsou černé)
    amb += (g.sky_amb.rgb * skyVis + groundE) * (0.5 - 0.5 * n.y) * ao * (0.2 + trans * 0.5) * vec3f(0.9, 1.05, 0.7);
  }
  var col = albedo / PI * (g.sun_e.rgb * sh * direct + g.moon_e.rgb * max(dot(n, g.moon_dir.xyz), 0.0) + amb) + g.sun_e.rgb * transCol / PI;
  // lesk voskové vrstvy (GGX)
  let h = normalize(L - rd);
  let nh = max(dot(n, h), 0.0);
  let a2 = rough * rough * rough * rough;
  let dd = nh * nh * (a2 - 1.0) + 1.0;
  let F = spec + (1.0 - spec) * pow(1.0 - max(dot(h, -rd), 0.0), 5.0);
  col += g.sun_e.rgb * sh * direct * a2 / (PI * dd * dd) * F * 0.25;
  return vec4f(col, length(in.wp - vu.cam.xyz));
}

// ---------------------------------------------------------------- stébla trávy kolem kamery
// Trsy na mřížce ukotvené ve světě: blízko hustě (buňka 0,25 m do ~16 m, 13 stébel), dál řidčeji
// (0,7 m do ~50 m, 6 širších stébel).
// Hustota = pokryv trav z eco::Vegetation::ground_map (kanál r), výška z terénu.
const GRASS_NN: u32 = 128u;
const GRASS_NS: f32 = 0.25;
const GRASS_FN: u32 = 144u;
const GRASS_FS: f32 = 0.7;

@vertex
fn vs_grass(v: VIn, @builtin(instance_index) ii: u32) -> VOut {
  var o: VOut;
  let far = ii >= GRASS_NN * GRASS_NN;
  let idx = select(ii, ii - GRASS_NN * GRASS_NN, far);
  let n = select(GRASS_NN, GRASS_FN, far);
  let s = select(GRASS_NS, GRASS_FS, far);
  let ix = idx % n;
  let iz = idx / n;
  let cell = floor(vu.cam.xz / s) + vec2f(f32(ix), f32(iz)) - f32(n / 2u);
  let salt = select(0.0, 91.7, far);
  let h1 = hash12(cell * 1.37 + salt);
  let h2 = hash12(cell * 2.11 + 13.1 + salt);
  let h3 = hash12(cell * 0.73 + 41.9 + salt);
  let p2 = (cell + vec2f(h1, h2)) * s;
  let d = length(p2 - vu.cam.xz);
  let nearR = f32(GRASS_NN / 2u) * GRASS_NS;
  let farR = f32(GRASS_FN / 2u) * GRASS_FS * clamp(vu.cam.w, 0.45, 1.0);
  // vzdálené trsy jen mimo blízký čtverec, na okrajích plynulé řídnutí
  var keep = 1.0;
  if (far) {
    keep = smoothstep(nearR * 0.85, nearR, d) * (1.0 - smoothstep(farR * 0.8, farR, d));
  } else {
    keep = 1.0 - smoothstep(nearR * 0.85, nearR, d);
  }
  let gc = textureSampleLevel(groundTex, skySamp, p2 / g.world.x + 0.5, 0.0);
  // jemná struktura trsů v rámci buňky pokryvu (shodná se šumem barvy půdy)
  let nG = fbm2(p2 * 0.45, 4) + noise2(p2 * 6.0) * 0.14 + noise2(p2 * 23.0) * 0.07 - 0.1;
  let tuftAmt = smoothstep(1.0 - gc.r - 0.06, 1.0 - gc.r + 0.06, nG * 1.15 - 0.05);
  let ground = th(p2);
  if (h3 > tuftAmt * keep || ground < 0.3) {
    o.clip = vec4f(4.0, 4.0, 0.5, 1.0); // mimo obraz -> trojúhelník se zahodí
    return o;
  }
  let hgt = (0.2 + 0.32 * h1) * (0.6 + 0.4 * gc.r);
  let sxz = select(1.0, 1.6, far);
  let rot = h2 * 6.2832;
  let cr = cos(rot);
  let sr = sin(rot);
  var lp = v.pos * hgt;
  lp = vec3f((lp.x * cr - lp.z * sr) * sxz, lp.y, (lp.x * sr + lp.z * cr) * sxz);
  let nl = octDecode(v.oct);
  o.n = normalize(vec3f(nl.x * cr - nl.z * sr, nl.y, nl.x * sr + nl.z * cr));
  var wp = vec3f(p2.x, ground - 0.02, p2.y) + lp;
  // vítr: stébla se ohýbají úměrně t², vlny poryvů běží po porostu ve směru větru
  let tl = f32(v.packed >> 24u) / 255.0;
  let wspd = g.weather.x;
  let wdir = vec3f(cos(g.weather.y), 0.0, sin(g.weather.y));
  let wave = sin(dot(p2, wdir.xz) * 0.35 - g.world.z * (0.8 + 0.12 * wspd) + h1 * 0.8);
  let bend = (0.012 * wspd + 0.02) * hgt * tl * tl * (0.6 + 0.4 * wave) * 4.0;
  wp += wdir * bend - vec3f(0.0, bend * bend / max(hgt, 0.05) * 0.4, 0.0);
  // hráč: stébla v okruhu ~0,7 m kolem nohou se rozhrnou do stran a polehnou
  let toP = p2 - vu.cam.xz;
  let dP = length(toP);
  let feetY = vu.cam.y - 1.6;
  if (dP < 0.75 && abs(ground - feetY) < 1.0) {
    let k = (1.0 - dP / 0.75) * tl;
    let away = select(vec2f(1.0, 0.0), toP / max(dP, 1e-3), dP > 1e-3);
    wp += vec3f(away.x, 0.0, away.y) * k * hgt * 0.9 - vec3f(0.0, k * hgt * 0.6, 0.0);
  }
  o.clip = vu.vp * vec4f(wp, 1.0);
  o.wp = wp;
  o.mat = 1u;
  let va = decodeVA(v.packed);
  o.var_ao = va.xy * vec2f(1.0, 0.8);
  o.across = va.z;
  o.t = tl;
  // Lepturus / Sporobolus: šedozelené, místy suché stébla
  let dry = smoothstep(0.55, 0.9, hash12(cell * 3.3 + 7.0));
  o.leaf = vec4f(mix(vec3f(0.05, 0.1, 0.025), vec3f(0.15, 0.13, 0.06), dry * 0.7), 0.3);
  o.bark = vec4f(0.1, 0.1, 0.1, 0.25);
  o.lp = wp * 3.0;
  o.lodr = vec2f(-1.0, 2.0);
  return o;
}

// ---------------------------------------------------------------- plazivky na písku (Ipomoea, Vigna)
const CREEP_N: u32 = 96u;
const CREEP_S: f32 = 0.7;

@vertex
fn vs_creeper(v: VIn, @builtin(instance_index) ii: u32) -> VOut {
  var o: VOut;
  let ix = ii % CREEP_N;
  let iz = ii / CREEP_N;
  let cell = floor(vu.cam.xz / CREEP_S) + vec2f(f32(ix), f32(iz)) - f32(CREEP_N / 2u);
  let h1 = hash12(cell * 1.91 + 3.3);
  let h2 = hash12(cell * 2.73 + 7.7);
  let h3 = hash12(cell * 0.57 + 19.1);
  let p2 = (cell + vec2f(h1, h2)) * CREEP_S;
  let d = length(p2 - vu.cam.xz);
  let keep = 1.0 - smoothstep(f32(CREEP_N / 2u) * CREEP_S * 0.8, f32(CREEP_N / 2u) * CREEP_S, d);
  let gc = textureSampleLevel(groundTex, skySamp, p2 / g.world.x + 0.5, 0.0);
  let fine = noise2(p2 * 6.0) * 0.14 + noise2(p2 * 23.0) * 0.07 - 0.1;
  let nC = fbm2(p2 * 1.1 + 7.0, 3) + fine;
  let amt = smoothstep(1.0 - gc.g - 0.05, 1.0 - gc.g + 0.05, nC * 1.15 - 0.05);
  let ground = th(p2);
  if (h3 > amt * keep || ground < 0.25) {
    o.clip = vec4f(4.0, 4.0, 0.5, 1.0);
    return o;
  }
  let rot = h2 * 6.2832;
  let cr = cos(rot);
  let sr = sin(rot);
  let sc = 0.8 + 0.5 * h1;
  let lp = vec3f((v.pos.x * cr - v.pos.z * sr) * sc, v.pos.y, (v.pos.x * sr + v.pos.z * cr) * sc);
  let nl = octDecode(v.oct);
  o.n = normalize(vec3f(nl.x * cr - nl.z * sr, nl.y, nl.x * sr + nl.z * cr));
  // položit na terén: výška v místě vrcholu (výběžky sledují tvar písku)
  let wxz = p2 + lp.xz;
  var wp = vec3f(wxz.x, th(wxz) + lp.y - 0.005, wxz.y);
  let tl = f32(v.packed >> 24u) / 255.0;
  let wspd = g.weather.x;
  let wdir = vec3f(cos(g.weather.y), 0.0, sin(g.weather.y));
  wp += wdir * (0.002 + 0.0015 * wspd) * lp.y * 10.0 * sin(g.world.z * 3.0 + h1 * 6.0);
  o.clip = vu.vp * vec4f(wp, 1.0);
  o.wp = wp;
  o.mat = v.packed & 255u;
  let va = decodeVA(v.packed);
  o.var_ao = va.xy;
  o.across = va.z;
  o.t = tl;
  // Ipomoea: sytě zelené lesklé dužnaté listy, načervenalé výběžky; barva květů podle druhu v buňce
  o.leaf = vec4f(0.05, 0.12, 0.025, 0.25);
  o.bark = vec4f(0.18, 0.07, 0.06, 0.6);
  let fc = textureSampleLevel(groundTex2, skySamp, p2 / g.world.x + 0.5, 0.0).b;
  // fialová (Boerhavia, Ipomoea), žlutá (Melanthera, Triumfetta, Tribulus)
  o.across = select(select(0.0, 0.33, fc > 0.2), 0.66, fc > 0.5);
  o.lp = wp * 5.0;
  o.loc = v.pos;
  o.barkp = vec4f(2.0, 0.02, 0.1, 0.0);
  o.lodr = vec2f(-1.0, 2.0);
  return o;
}

// ---------------------------------------------------------------- kapradiny a byliny (druhá mapa pokryvu)
fn groundPlant(v: VIn, ii: u32, n: u32, cs: f32, salt: f32, ch: u32, hmin: f32, hmax: f32) -> VOut {
  var o: VOut;
  let ix = ii % n;
  let iz = ii / n;
  let cell = floor(vu.cam.xz / cs) + vec2f(f32(ix), f32(iz)) - f32(n / 2u);
  let h1 = hash12(cell * 1.71 + salt);
  let h2 = hash12(cell * 2.33 + salt + 5.0);
  let h3 = hash12(cell * 0.91 + salt + 9.0);
  let p2 = (cell + vec2f(h1, h2)) * cs;
  let d = length(p2 - vu.cam.xz);
  let keep = 1.0 - smoothstep(f32(n / 2u) * cs * 0.8, f32(n / 2u) * cs, d);
  let gm = textureSampleLevel(groundTex2, skySamp, p2 / g.world.x + 0.5, 0.0);
  let cov = select(gm.g, gm.r, ch == 0u);
  let nC = fbm2(p2 * 0.6 + salt, 3) + noise2(p2 * 5.0) * 0.1;
  let amt = smoothstep(1.0 - cov - 0.08, 1.0 - cov + 0.08, nC * 1.15 - 0.05);
  let ground = th(p2);
  if (h3 > amt * keep || ground < 0.3) {
    o.clip = vec4f(4.0, 4.0, 0.5, 1.0);
    return o;
  }
  let rot = h2 * 6.2832;
  let cr = cos(rot);
  let sr = sin(rot);
  let sc = mix(hmin, hmax, h1) * (0.7 + 0.3 * cov);
  let lp = vec3f((v.pos.x * cr - v.pos.z * sr) * sc, v.pos.y * sc, (v.pos.x * sr + v.pos.z * cr) * sc);
  let nl = octDecode(v.oct);
  o.n = normalize(vec3f(nl.x * cr - nl.z * sr, nl.y, nl.x * sr + nl.z * cr));
  var wp = vec3f(p2.x, ground - 0.01, p2.y) + lp;
  let tl = f32(v.packed >> 24u) / 255.0;
  let wspd = g.weather.x;
  let wdir = vec3f(cos(g.weather.y), 0.0, sin(g.weather.y));
  wp += wdir * (0.003 + 0.002 * wspd) * lp.y * 6.0 * sin(g.world.z * 2.0 + h1 * 6.0) * tl;
  // hráč rozhrne listy
  let toP = p2 - vu.cam.xz;
  let dP = length(toP);
  if (dP < 0.8 && abs(ground - (vu.cam.y - 1.6)) < 1.0) {
    let k = (1.0 - dP / 0.8) * tl;
    wp += vec3f(toP.x, 0.0, toP.y) / max(dP, 1e-3) * k * sc * 0.4 - vec3f(0.0, k * sc * 0.2, 0.0);
  }
  o.clip = vu.vp * vec4f(wp, 1.0);
  o.wp = wp;
  o.mat = v.packed & 255u;
  let va = decodeVA(v.packed);
  o.var_ao = va.xy;
  o.across = va.z;
  o.t = tl;
  o.leaf = select(vec4f(0.05, 0.1, 0.03, 0.25), vec4f(0.05, 0.11, 0.03, 0.35), ch == 0u);
  o.bark = vec4f(0.15, 0.1, 0.06, 0.3);
  o.lp = wp * 4.0;
  o.loc = v.pos;
  o.barkp = vec4f(2.0, 0.02, 0.1, 0.0);
  o.lodr = vec2f(-1.0, 2.0);
  return o;
}

const FERN_N: u32 = 64u;
const HERB_N: u32 = 80u;

@vertex
fn vs_fern(v: VIn, @builtin(instance_index) ii: u32) -> VOut {
  return groundPlant(v, ii, FERN_N, 0.9, 31.0, 0u, 0.55, 1.15);
}

@vertex
fn vs_herb(v: VIn, @builtin(instance_index) ii: u32) -> VOut {
  return groundPlant(v, ii, HERB_N, 0.45, 57.0, 1u, 0.6, 1.3);
}
