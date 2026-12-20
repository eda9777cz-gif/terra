// Vegetace jako geometrie (vkládá se za common.wgsl a scene.wgsl – sdílí stíny, oblohu a funkce šumu).
// Výstup: rgb = zář (bez mlhy, tu přidá scéna), a = vzdálenost od kamery (m).
struct VegU {
  vp: mat4x4f,
  cam: vec4f,
};
@group(2) @binding(0) var<storage, read> vinst: array<vec4f>;
@group(2) @binding(1) var<storage, read> vis: array<u32>;
@group(2) @binding(2) var<uniform> vu: VegU;

struct VIn {
  @location(0) pos: vec3f,
  @location(1) oct: vec2f,
  @location(2) packed: u32,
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
};

@vertex
fn vs_veg(v: VIn, @builtin(instance_index) ii: u32) -> VOut {
  let i = vis[ii];
  let c0 = vinst[i * 6u];
  let c1 = vinst[i * 6u + 1u];
  let c2 = vinst[i * 6u + 2u];
  var wp = c0.xyz * v.pos.x + c1.xyz * v.pos.y + c2.xyz * v.pos.z + vec3f(c0.w, c1.w, c2.w);
  // palmy: kvadratický náklon kmene (shodný se SDF palmou a kolizí hráče)
  let e = vinst[i * 6u + 5u];
  if (e.w > 0.5) {
    let hy0 = max(wp.y - c1.w, 0.0);
    wp += vec3f(e.x, 0.0, e.y) * hy0 * hy0 / e.z;
  }
  var o: VOut;
  let nl = octDecode(v.oct);
  o.n = normalize(c0.xyz * nl.x + c1.xyz * nl.y + c2.xyz * nl.z);
  // vítr: ohyb celé rostliny ~ výška² (konzola s tuhostí kmene) a nárazy; listy se chvějí
  let wspd = g.weather.x;
  let wdir = vec3f(cos(g.weather.y), 0.0, sin(g.weather.y));
  let tt = g.world.z;
  let ph = c0.w * 0.37 + c2.w * 0.21;
  let hy = max(wp.y - c1.w, 0.0);
  let gust = 0.6 + 0.3 * sin(tt * 1.1 + ph) + 0.15 * sin(tt * 2.7 + ph * 1.7) + 0.1 * sin(tt * 4.3 + ph * 0.6);
  let bend = 0.00004 * wspd * wspd * hy * hy * gust;
  wp += wdir * bend - vec3f(0.0, bend * bend / max(hy, 0.5) * 0.5, 0.0);
  let mat = v.packed & 255u;
  if (mat == 1u || mat == 2u) {
    let tl = f32(v.packed >> 24u) / 255.0;
    let hsh = fract(sin(dot(v.pos, vec3f(12.9898, 78.233, 37.719))) * 43758.5453);
    let flutter = (0.004 + 0.0025 * wspd) * tl * sin(tt * (7.0 + 5.0 * hsh) + hsh * 6.28 + ph);
    wp += o.n * flutter + wdir * abs(flutter) * 0.5;
  }
  o.clip = vu.vp * vec4f(wp, 1.0);
  o.wp = wp;
  o.mat = v.packed & 255u;
  o.var_ao = vec2f(f32((v.packed >> 8u) & 255u), f32((v.packed >> 16u) & 255u)) / 255.0;
  o.t = f32(v.packed >> 24u) / 255.0;
  o.leaf = vinst[i * 6u + 3u];
  o.bark = vinst[i * 6u + 4u];
  o.lp = v.pos + vec3f(f32(i) * 7.31, 0.0, f32(i) * 3.17);
  return o;
}

// kůra: podélné brázdy a plátky (Voronoi protažený podél osy), lišejník
fn barkPattern(p: vec3f) -> vec2f {
  let q = vec2f((p.x + p.z) * 7.0, p.y * 2.2);
  let i = floor(q);
  let f = q - i;
  var d1 = 9.0;
  var d2 = 9.0;
  for (var y = -1; y <= 1; y++) {
    for (var x = -1; x <= 1; x++) {
      let g = vec2f(f32(x), f32(y));
      let o = vec2f(hash12(i + g), hash12(i + g + 17.3));
      let d = length(g + o - f);
      if (d < d1) { d2 = d1; d1 = d; } else if (d < d2) { d2 = d; }
    }
  }
  let fissure = smoothstep(0.0, 0.12, d2 - d1);
  let lichen = smoothstep(0.62, 0.75, fbm3(p * 3.0, 3));
  return vec2f(fissure, lichen);
}

@fragment
fn fs_veg(in: VOut, @builtin(front_facing) ff: bool) -> @location(0) vec4f {
  var n = normalize(in.n);
  let rd = normalize(in.wp - vu.cam.xyz);
  let leaf = in.mat == 1u || in.mat == 2u;
  if (leaf && dot(n, rd) > 0.0) { n = -n; } // oboustranný list
  let L = g.sun_dir.xyz;
  var albedo: vec3f;
  var trans = 0.0;
  var rough = 0.8;
  var spec = 0.04;
  if (in.mat == 1u) {
    // list: barva druhu, mladé listy světlejší a žlutější, starší tmavší; špičky někdy žloutnou
    let v = in.var_ao.x;
    albedo = in.leaf.rgb * mix(0.65, 1.35, v) * mix(vec3f(1.0), vec3f(1.15, 1.12, 0.6), v * v * 0.5);
    let yellow = smoothstep(0.82, 0.95, hash12(floor(in.lp.xz * 3.0))) * smoothstep(0.4, 1.0, in.t);
    albedo = mix(albedo, vec3f(0.35, 0.27, 0.05), yellow * 0.6);
    // žilnatina a jemná struktura čepele
    albedo *= 0.85 + 0.3 * noise2(in.lp.xz * 60.0 + in.t * 13.0);
    trans = in.leaf.w;
    rough = mix(0.6, 0.25, in.bark.w);
    spec = 0.03 + 0.05 * in.bark.w;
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
    let bp = barkPattern(in.wp);
    let base = select(in.bark.rgb, in.bark.rgb * vec3f(1.3, 1.2, 1.05), in.mat == 3u);
    albedo = base * 0.6 * (0.45 + 0.65 * bp.x) * (0.85 + 0.3 * noise2(in.wp.xz * 9.0 + in.wp.y * 4.0));
    albedo = mix(albedo, vec3f(0.42, 0.44, 0.36), bp.y * 0.5);
    rough = 0.9;
  }
  // stíny: terén, mraky, palmy, stínová mapa vegetace
  let ndl = dot(n, L);
  var sh = 0.0;
  if (g.sun_e.g > 0.0) {
    sh = cloudShadow(in.wp) * vegShadow(in.wp + n * 0.08 + L * 0.06);
    if (sh > 0.01) { sh *= terrainShadow(in.wp + n * 0.05, L); }
    if (sh > 0.01) { sh *= palmShadow(in.wp + n * 0.08, L); }
  }
  let ao = in.var_ao.y;
  var direct = max(ndl, 0.0);
  // difuzní průsvit tenkého listu: světlo prošlé čepelí, zabarvené chlorofylem
  var transCol = vec3f(0.0);
  if (leaf) {
    transCol = albedo * vec3f(1.1, 1.25, 0.55) * trans * max(-ndl, 0.0) * 1.6;
  }
  let amb = g.sky_amb.rgb * (0.5 + 0.5 * n.y) * ao;
  var col = albedo / PI * (g.sun_e.rgb * sh * direct + g.moon_e.rgb * max(dot(n, g.moon_dir.xyz), 0.0) + amb) + g.sun_e.rgb * sh * transCol / PI;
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
// Trsy na mřížce ukotvené ve světě: blízko hustě (buňka 0,35 m do ~34 m), dál řídce (0,9 m do ~100 m).
// Hustota = pokryv trav z eco::Vegetation::ground_map (kanál r), výška z terénu.
const GRASS_NN: u32 = 96u;
const GRASS_NS: f32 = 0.35;
const GRASS_FN: u32 = 112u;
const GRASS_FS: f32 = 0.9;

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
  let farR = f32(GRASS_FN / 2u) * GRASS_FS;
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
  let hgt = (0.16 + 0.26 * h1) * (0.65 + 0.35 * gc.r);
  let sxz = select(1.0, 2.3, far);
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
  o.clip = vu.vp * vec4f(wp, 1.0);
  o.wp = wp;
  o.mat = 1u;
  o.var_ao = vec2f(f32((v.packed >> 8u) & 255u), f32((v.packed >> 16u) & 255u)) / 255.0 * vec2f(1.0, 0.8);
  o.t = tl;
  // Lepturus / Sporobolus: šedozelené, místy suché stébla
  let dry = smoothstep(0.55, 0.9, hash12(cell * 3.3 + 7.0));
  o.leaf = vec4f(mix(vec3f(0.06, 0.095, 0.035), vec3f(0.16, 0.14, 0.07), dry), 0.3);
  o.bark = vec4f(0.1, 0.1, 0.1, 0.25);
  o.lp = wp * 3.0;
  return o;
}
