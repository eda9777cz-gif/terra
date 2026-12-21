// Simulace písku na GPU (viz src/sand.rs): stav r = výška odchylky od terénu (m), g = vlhkost 0..1,
// b = zhutnění 0..1 (pro vzhled a únosnost). Mřížka N×N po CELL, toroidní adresování podle
// absolutní buňky. Přechody: cs_stamp (okno, zatížení, vlhkost, změny dna od vody) a cs_relax (sesuv,
// vítr).

struct SimU {
  center: vec4f,  // xy = nový střed okna (buňky), zw = předchozí střed
  p0: vec4f,      // x = buňka (m), y = N, z = dt (s), w = počet razítek
  wind: vec4f,    // xy = směr větru, z = rychlost (m/s), w = déšť 0..1
  world: vec4f,   // x = velikost světa, y = rozlišení terénu, z = slunce (ozáření 0..1), w = přičíst změny dna
  surf: vec4f,    // simulace příboje: xy = střed (buňky), z = buňka, w = M (0 = neaktivní)
  bed: vec4f,     // okno změn dna: xy = střed, z = buňka, w = M
  flags: vec4f,   // x = 1 při průchodu s větrem
};
struct Stamp {
  a: vec4f,
  b: vec4f,
};

@group(0) @binding(0) var<uniform> u: SimU;
@group(0) @binding(1) var terrainTex: texture_2d<f32>;
@group(0) @binding(2) var surfTex: texture_2d<f32>;
@group(0) @binding(3) var bedTex: texture_2d<f32>;
@group(0) @binding(4) var<storage, read> stamps: array<Stamp>;
@group(0) @binding(5) var src: texture_2d<f32>;
@group(0) @binding(6) var dst: texture_storage_2d<rgba32float, write>;

fn nn() -> i32 { return i32(u.p0.y); }
fn wrapi(c: i32, n: i32) -> i32 { return ((c % n) + n) % n; }

// absolutní buňka pro index toroidu při daném středu okna
fn absCell(ix: vec2i, center: vec2f) -> vec2i {
  let n = nn();
  let half = n / 2;
  let lo = vec2i(center) - vec2i(half);
  return lo + vec2i(wrapi(ix.x - lo.x, n), wrapi(ix.y - lo.y, n));
}

fn terrainH(xz: vec2f) -> f32 {
  let n = u.world.y;
  let gp = clamp((xz / u.world.x + 0.5) * n - 0.5, vec2f(0.0), vec2f(n - 1.001));
  let i = vec2i(floor(gp));
  let f = gp - floor(gp);
  let a = textureLoad(terrainTex, i, 0).r;
  let b = textureLoad(terrainTex, i + vec2i(1, 0), 0).r;
  let c = textureLoad(terrainTex, i + vec2i(0, 1), 0).r;
  let d = textureLoad(terrainTex, i + vec2i(1, 1), 0).r;
  return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}
fn rockAt(xz: vec2f) -> f32 {
  let n = u.world.y;
  let gp = clamp((xz / u.world.x + 0.5) * n - 0.5, vec2f(0.0), vec2f(n - 1.001));
  return textureLoad(terrainTex, vec2i(round(gp)), 0).g;
}

fn loadState(c: vec2i) -> vec4f {
  let n = nn();
  return textureLoad(src, vec2i(wrapi(c.x, n), wrapi(c.y, n)), 0);
}

// vlhkost z prostředí: podzemní voda u břehu (vzlínání), déšť, voda z příboje
fn moistureSource(xz: vec2f, th: f32) -> f32 {
  var m = smoothstep(1.1, 0.15, th) * 0.55;
  if (th < -0.02) { m = 1.0; }
  m = max(m, u.wind.w);
  if (u.surf.w > 0.5) {
    let half = u.surf.w * 0.5;
    let sc = floor(xz / u.surf.z);
    if (all(abs(sc - u.surf.xy) < vec2f(half - 2.0))) {
      // bilineárně (buňka vody 10 cm je 4× větší než buňka písku): jinak má hranice mokrého písku schody
      let m2 = i32(u.surf.w);
      let gp = xz / u.surf.z - 0.5;
      let c = vec2i(floor(gp));
      let f = gp - floor(gp);
      var s = vec4f(0.0);
      for (var k = 0; k < 4; k++) {
        let q = c + vec2i(k & 1, k >> 1);
        let w = select(1.0 - f.x, f.x, (k & 1) == 1) * select(1.0 - f.y, f.y, (k >> 1) == 1);
        s += textureLoad(surfTex, vec2i(wrapi(q.x, m2), wrapi(q.y, m2)), 0) * w;
      }
      m = max(m, smoothstep(0.0005, 0.003, s.r));
      m = max(m, s.b * 0.9);
    }
  }
  return m;
}

// tvar chodidla (elipsy v souřadnicích chodidla, m): pata, vnější klenba, přední část, prsty
fn footShape(uv: vec2f) -> vec2f {
  var bl = array<vec4f, 7>(
    vec4f(-0.085, 0.0, 0.035, 0.03), vec4f(-0.02, 0.012, 0.03, 0.022), vec4f(0.045, 0.004, 0.04, 0.036),
    vec4f(0.098, -0.022, 0.014, 0.013), vec4f(0.093, 0.0, 0.01, 0.009), vec4f(0.087, 0.016, 0.009, 0.008),
    vec4f(0.078, 0.03, 0.008, 0.007));
  var m = 0.0;
  var q = 1e9;
  for (var k = 0; k < 7; k++) {
    let b = bl[k];
    let e = ((uv.x - b.x) / b.z) * ((uv.x - b.x) / b.z) + ((uv.y - b.y) / b.w) * ((uv.y - b.y) / b.w);
    m = max(m, clamp(1.0 - e, 0.0, 1.0));
    q = min(q, sqrt(e));
  }
  return vec2f(m, q); // příslušnost, „vzdálenost“ od nejbližší elipsy (1 = okraj)
}

@compute @workgroup_size(8, 8)
fn cs_stamp(@builtin(global_invocation_id) gid: vec3u) {
  let n = nn();
  if (i32(gid.x) >= n || i32(gid.y) >= n) { return; }
  let ix = vec2i(gid.xy);
  let cell = u.p0.x;
  let ca = absCell(ix, u.center.xy);
  let xz = (vec2f(ca) + 0.5) * cell;
  let th = terrainH(xz);
  var s = textureLoad(src, ix, 0);
  // buňka nově vstoupila do okna: rovný povrch, vlhkost podle prostředí
  let co = absCell(ix, u.center.zw);
  if (any(co != ca)) {
    s = vec4f(0.0, moistureSource(xz, th), 0.0, 0.0);
  }
  var h = s.r;
  var m = s.g;
  var comp = s.b;
  let rock = rockAt(xz);

  // zatížení
  let ns = i32(u.p0.w);
  for (var k = 0; k < ns; k++) {
    let st = stamps[k];
    let p = xz - st.a.xy;
    let kind = st.b.x;
    if (dot(p, p) > 0.25 || rock > 0.45) { continue; }
    // vlhkost určuje únosnost: suchý sypký písek se boří (~2,5 cm), vlhký zhutnělý drží (~0,8 cm),
    // nasycený vodou je zase měkký (tekoucí, ~1,5 cm, okraje se rozlévají)
    let wetF = smoothstep(0.08, 0.45, m);
    let sat = smoothstep(0.8, 1.0, m);
    if (kind < 1.5) {
      let d = st.a.zw;
      let side = vec2f(-d.y, d.x) * select(1.0, -1.0, kind < 0.5);
      let fs = footShape(vec2f(dot(p, d), dot(p, side)));
      var depth = mix(mix(0.025, 0.008, wetF), 0.015, sat) * st.b.y * (1.0 - 0.6 * comp);
      if (fs.x > 0.0) {
        // vlhký písek: ostrý otisk se strmými stěnami; suchý a nasycený: zaoblený
        let shape = select(pow(fs.x, 0.8), pow(fs.x, 0.35), wetF > 0.5 && sat < 0.5);
        h = min(h, -depth * shape);
        comp = max(comp, 0.6 * fs.x);
      } else if (fs.y < 1.8) {
        // val: vytlačený písek (u suchého ~90 % objemu, u vlhkého víc zhutnění)
        let w = (1.8 - fs.y) / 0.8;
        h += depth * mix(0.75, 0.55, wetF) * 0.55 * w * w;
      }
    } else if (kind < 2.5) {
      // kráter: hloubka ~ E^(1/3), vlhký písek odolnější
      let E = st.b.w;
      let rr = st.b.z;
      let depth = min(0.012 * pow(max(E, 0.0), 0.3333) * (1.0 - 0.6 * wetF), rr * 1.2);
      let R = rr * 1.3 + depth;
      let dd = length(p) / R;
      if (dd < 1.0) {
        h = min(h, -depth * (1.0 - dd * dd));
      } else if (dd < 1.8) {
        let w = 1.0 - (dd - 1.0) / 0.8;
        h += depth * 0.85 * 0.45 * w * w;
      }
    } else {
      // nora kraba: úzká hluboká díra a vějíř vyhrabaného písku
      let r = st.b.z * 0.6;
      let dl = length(p);
      if (dl < r * 1.4) {
        h = min(h, -0.07 * (1.0 - pow(dl / (r * 1.4), 4.0)));
        comp = 1.0;
      } else {
        let fd = st.a.zw;
        let reach = r * 6.0;
        let along = dot(p, fd);
        let lat = length(p - fd * along);
        let lim = reach * 0.6 * (along / reach + 0.3);
        if (along > 0.0 && along < reach && lat < lim) {
          let kk = (1.0 - along / reach) * (1.0 - lat / lim);
          h = max(h, 0.03 * kk * kk);
        }
      }
    }
  }

  // změny dna od proudící vody (eroze/usazení ze simulace příboje)
  if (u.world.w > 0.5 && u.bed.w > 0.5) {
    let bc = xz / u.bed.z - 0.5;
    let b0 = floor(bc);
    let f = bc - b0;
    let m2 = i32(u.bed.w);
    let half = u.bed.w * 0.5;
    if (all(abs(b0 - u.bed.xy) < vec2f(half - 2.0))) {
      let i0 = vec2i(b0);
      let a = textureLoad(bedTex, vec2i(wrapi(i0.x, m2), wrapi(i0.y, m2)), 0).r;
      let b = textureLoad(bedTex, vec2i(wrapi(i0.x + 1, m2), wrapi(i0.y, m2)), 0).r;
      let c = textureLoad(bedTex, vec2i(wrapi(i0.x, m2), wrapi(i0.y + 1, m2)), 0).r;
      let d = textureLoad(bedTex, vec2i(wrapi(i0.x + 1, m2), wrapi(i0.y + 1, m2)), 0).r;
      h += mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
    }
  }

  // vlhkost: zdroje okamžitě, osychání podle slunce a větru (suchý povrch během desítek minut)
  let srcM = moistureSource(xz, th);
  let tau = 900.0 / (0.15 + u.world.z + u.wind.z * 0.05);
  m = max(m * exp(-u.p0.z / tau), srcM);
  // zhutnění pomalu mizí (vítr, otřesy) jen na suchém písku
  comp *= exp(-u.p0.z / 600.0 * (1.0 - smoothstep(0.1, 0.4, m)));
  // pod vodou neudrží písek strmé tvary dlouho (u skal nic)
  if (rock > 0.45) { h = 0.0; }
  textureStore(dst, ix, vec4f(clamp(h, -0.15, 0.15), clamp(m, 0.0, 1.0), clamp(comp, 0.0, 1.0), 0.0));
}

// úhel vnitřního tření (tan) podle vlhkosti: suchý 33°, vlhký s kapilárními můstky až ~60°,
// nasycený vodou ztrácí soudržnost a teče
fn reposeTan(m: f32) -> f32 {
  var t = mix(0.65, 1.7, smoothstep(0.04, 0.35, m));
  return mix(t, 0.28, smoothstep(0.82, 1.0, m));
}

// přesun z buňky a do b (symetrický výpočet z obou stran -> zachování objemu)
fn pairFlow(sa: vec4f, sb: vec4f, Ha: f32, Hb: f32, dist: f32) -> f32 {
  let tn = reposeTan(0.5 * (sa.g + sb.g));
  let ex = (Ha - Hb) - tn * dist;
  if (ex <= 0.0) { return 0.0; }
  // rychlost toku: suchý písek se sype hned, vlhký pomalu (tečení), nasycený jako kaše
  let k = mix(0.11, 0.03, smoothstep(0.1, 0.5, sa.g)) + 0.06 * smoothstep(0.85, 1.0, sa.g);
  return min(ex * k, max(sa.r + 0.15, 0.0) * 0.12);
}

// tok písku větrem (saltace) z buňky: jen suchý, nad prahovou rychlostí, náveterné svahy víc
fn windFlux(s: vec4f, sUp: vec4f, sDn: vec4f) -> f32 {
  let w = u.wind.z;
  if (w < 5.0) { return 0.0; }
  let dry = 1.0 - smoothstep(0.04, 0.12, s.g);
  let slope = (sDn.r - sUp.r) / (2.0 * u.p0.x); // stoupání po větru
  let q = 4e-7 * (w - 5.0) * (w - 5.0) * w * dry * (1.0 - 0.7 * s.b) * clamp(1.0 + 6.0 * slope, 0.0, 3.0);
  return min(q * u.p0.z, max(s.r + 0.15, 0.0) * 0.2);
}

@compute @workgroup_size(8, 8)
fn cs_relax(@builtin(global_invocation_id) gid: vec3u) {
  let n = nn();
  if (i32(gid.x) >= n || i32(gid.y) >= n) { return; }
  let ix = vec2i(gid.xy);
  let cell = u.p0.x;
  let ca = absCell(ix, u.center.xy);
  let xz = (vec2f(ca) + 0.5) * cell;
  let s = loadState(ix);
  let H = terrainH(xz) + s.r;
  var dh = 0.0;
  var offs = array<vec2i, 8>(vec2i(1, 0), vec2i(-1, 0), vec2i(0, 1), vec2i(0, -1), vec2i(1, 1), vec2i(-1, -1), vec2i(1, -1), vec2i(-1, 1));
  let half = n / 2;
  for (var k = 0; k < 8; k++) {
    let o = offs[k];
    let cb = ca + o;
    // okraj okna: bez toků ven
    if (any(abs(cb - vec2i(u.center.xy)) >= vec2i(half - 1))) { continue; }
    let sb = loadState(ix + o);
    let Hb = terrainH((vec2f(cb) + 0.5) * cell) + sb.r;
    let dist = cell * select(1.0, 1.41421, k >= 4);
    dh -= pairFlow(s, sb, H, Hb, dist);
    dh += pairFlow(sb, s, Hb, H, dist);
  }
  // vítr: odnos po větru, příjem od buňky proti větru (zaokrouhleno na sousední buňku)
  if (u.flags.x > 0.5) {
    let wd = vec2i(round(u.wind.xy * 1.2));
    if (any(wd != vec2i(0))) {
      let sUp = loadState(ix - wd);
      let sDn = loadState(ix + wd);
      let sUp2 = loadState(ix - wd * 2);
      dh -= windFlux(s, sUp, sDn);
      dh += windFlux(sUp, sUp2, s);
    }
  }
  textureStore(dst, ix, vec4f(clamp(s.r + dh, -0.15, 0.15), s.g, s.b, 0.0));
}
