// Výstup „oka“: rozptyl v oku (glare), mezopické/skotopické vidění, expozice dle adaptace, tonemapping.
@group(0) @binding(0) var<uniform> g: G;
@group(0) @binding(1) var hist: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var<storage, read> eye: array<f32, 4>;
// lokální vybělení pigmentu čípků (retina.wgsl) – paobrazy
@group(0) @binding(4) var retina: texture_2d<f32>;
// rozptyl v oku (bloom pyramida, polovina a čtvrtina rozlišení)
@group(0) @binding(5) var bloomTex: texture_2d<f32>;
@group(0) @binding(6) var bloomLo: texture_2d<f32>;

// Odlesky (lens flare): odrazy jasných zdrojů mezi plochami optiky leží na přímce přes střed obrazu
// (zrcadlově převrácené), s barevnou vadou; prstenec (halo) od clony. Oko samo má jen slabé odrazy
// Purkyňových obrázků, proto jsou odlesky jemné.
fn flare(uv: vec2f, thr: f32, aspect: f32) -> vec3f {
  let fuv = vec2f(1.0) - uv;
  let gv = (vec2f(0.5) - fuv) * 0.42;
  var acc = vec3f(0.0);
  let ca = vec3f(-0.012, 0.0, 0.012);
  for (var i = 0; i < 5; i++) {
    let o = fuv + gv * f32(i);
    let w = pow(1.0 - min(length(vec2f(0.5) - o) / 0.7071, 1.0), 8.0);
    var s = vec3f(0.0);
    let dir = normalize(gv + vec2f(1e-5));
    s.r = textureSampleLevel(bloomLo, samp, o + dir * ca.r, 0.0).r;
    s.g = textureSampleLevel(bloomLo, samp, o, 0.0).g;
    s.b = textureSampleLevel(bloomLo, samp, o + dir * ca.b, 0.0).b;
    // každý odraz jinak zbarvený (antireflexní vrstvy)
    let tint = array<vec3f, 5>(vec3f(1.0, 0.8, 0.5), vec3f(0.5, 0.8, 1.0), vec3f(0.7, 1.0, 0.6), vec3f(1.0, 0.6, 0.8), vec3f(0.6, 0.7, 1.0));
    acc += max(s - vec3f(thr), vec3f(0.0)) * w * tint[i];
  }
  // halo: prstenec ve stálé vzdálenosti od středu
  let hv = normalize((vec2f(0.5) - fuv) * vec2f(aspect, 1.0) + vec2f(1e-5)) / vec2f(aspect, 1.0) * 0.38;
  let ho = fuv + hv;
  let hw = pow(1.0 - min(length(vec2f(0.5) - ho) / 0.7071, 1.0), 4.0);
  acc += max(textureSampleLevel(bloomLo, samp, ho, 0.0).rgb - vec3f(thr), vec3f(0.0)) * hw * vec3f(0.9, 0.85, 1.0) * 0.6;
  return acc;
}

// AgX (T. J. Sobotka, výchozí zobrazovací transformace Blenderu): tónová křivka v logaritmickém
// prostoru s vlastními primárami – jasné barvy přirozeně blednou do bílé jako u filmu/fotografie,
// bez neonového přesycení zelení a posunů odstínu typických pro ACES. Aproximace B. Wrensch (2023).
fn agxContrast(x: vec3f) -> vec3f {
  let x2 = x * x;
  let x4 = x2 * x2;
  return 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
}
fn agx(c: vec3f) -> vec3f {
  let m = mat3x3f(vec3f(0.842479062253094, 0.0423282422610123, 0.0423756549057051),
                  vec3f(0.0784335999999992, 0.878468636469772, 0.0784336),
                  vec3f(0.0792237451477643, 0.0791661274605434, 0.879142973793104));
  let mi = mat3x3f(vec3f(1.19687900512017, -0.0528968517574562, -0.0529716355144438),
                   vec3f(-0.0980208811401368, 1.15190312990417, -0.0980434501171241),
                   vec3f(-0.0990297440797205, -0.0989611768448433, 1.15107367264116));
  let minEv = -12.47393;
  let maxEv = 4.026069;
  var v = m * max(c, vec3f(0.0));
  v = clamp(log2(max(v, vec3f(1e-10))), vec3f(minEv), vec3f(maxEv));
  v = (v - minEv) / (maxEv - minEv);
  v = agxContrast(v);
  // jemný „look“: o něco víc sytosti ve středních tónech (jako fotoaparát)
  // „look“ (ASC CDL jako AgX Punchy, zmírněný): kontrast mocninou, sytost
  v = pow(max(v, vec3f(0.0)), vec3f(1.18));
  let lum = dot(v, vec3f(0.2126, 0.7152, 0.0722));
  v = lum + (v - lum) * 1.18;
  v = mi * v;
  // výstup je v kódování displeje (~gama 2,2); cíl je sRGB textura, proto zpět do lineárního
  return pow(clamp(v, vec3f(0.0), vec3f(1.0)), vec3f(2.2));
}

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
  // Kontrastně adaptivní doostření (CAS, Lottes 2019, podle Swash/Zicore – MIT): po TAA, jen jas, na hodnotách
  // podobných displeji (sqrt(x/(1+x)) ~ AgX), síla podle lokálního kontrastu, ořez do rozsahu 3×3 proti lemům.
  {
    let kexp = 0.2 * (1.03 - 2.0 / (2.0 + log(La + 1.0) / log(10.0))) / 0.66 / La;
    let ts = 1.0 / vec2f(textureDimensions(hist));
    var mn = 1.0;
    var mx = 0.0;
    var cross = 0.0;
    var e = 0.0;
    for (var y = -1; y <= 1; y++) {
      for (var x = -1; x <= 1; x++) {
        let l = luminance(textureSampleLevel(hist, samp, in.uv + vec2f(f32(x), f32(y)) * ts, 0.0).rgb) * kexp;
        let v = sqrt(max(l, 0.0) / (1.0 + max(l, 0.0)));
        mn = min(mn, v);
        mx = max(mx, v);
        if (x == 0 && y == 0) { e = v; } else if (x == 0 || y == 0) { cross += v * 0.25; }
      }
    }
    let amp = sqrt(clamp(min(mn, 1.0 - mx) / max(mx, 1e-4), 0.0, 1.0));
    let sharp = 0.6;
    var en = e + (e - cross) * 2.5 * sharp * amp;
    en = clamp(en, mn - (mx - mn) * 0.15, mx + (mx - mn) * 0.15);
    en = clamp(en, 0.0, 0.999);
    // zpět na jas: v = sqrt(x/(1+x)) -> x = v²/(1−v²)
    let xo = e * e / (1.0 - e * e);
    let xn = en * en / (1.0 - en * en);
    if (xo > 1e-6) { c *= xn / xo; }
  }

  // glare: rozptyl světla velmi jasných zdrojů v oku (zjednodušený kruhový kernel; F1: FFT model Ritschel 2009)
  var glare = vec3f(0.0);
  let aspect = g.cam_fwd.w;
  for (var i = 0; i < 16; i++) {
    let a = f32(i) * 2.39996;
    let r = 0.004 + 0.05 * sqrt(f32(i) / 16.0);
    let o = vec2f(cos(a) / aspect, sin(a)) * r;
    let s = textureSampleLevel(hist, samp, in.uv + o, 0.0).rgb;
    // jen extrémně jasné zdroje (sluneční disk, odlesky): práh absolutní i vůči adaptaci, jinak
    // by při západu zářila celá obloha a dělala bílé obruby kolem tmavých siluet
    glare += max(s - vec3f(max(La * 300.0, 15000.0)), vec3f(0.0)) / (1.0 + r * 120.0);
  }
  c += glare * 0.012 * (pupil / 4.0);

  // závojové oslnění od slunce (Stiles-Holladay: L = 10·E/θ², θ ve stupních) a koróna
  let tanf = g.cam_pos.w;
  let ndc = vec2f(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
  let rd = normalize(g.cam_fwd.xyz + g.cam_right.xyz * ndc.x * tanf * aspect + g.cam_up.xyz * ndc.y * tanf);
  let Ls = g.sun_dir.xyz;
  if (Ls.y > -0.02) {
    // viditelnost slunce: jas obrazu v místě slunce (zakrytí mraky, stromy, terénem)
    let z = dot(Ls, g.cam_fwd.xyz);
    var vis = 0.5 * (1.0 - 0.9 * g.sky_amb.w); // slunce mimo obraz: odhad podle oblačnosti
    if (z > 0.05) {
      let sx = dot(Ls, g.cam_right.xyz) / (z * tanf * aspect);
      let sy = dot(Ls, g.cam_up.xyz) / (z * tanf);
      let uvs = vec2f(sx * 0.5 + 0.5, 0.5 - sy * 0.5);
      if (all(uvs > vec2f(0.0)) && all(uvs < vec2f(1.0))) {
        var sl = 0.0;
        for (var k = 0; k < 5; k++) {
          let o = vec2f(f32(k % 3) - 1.0, f32(k / 3) - 0.5) * 0.0015;
          sl = max(sl, luminance(textureSampleLevel(hist, samp, uvs + o, 0.0).rgb));
        }
        vis = clamp(sl / 25000.0, 0.0, 1.0);
        // odlesky optiky od slunce: série zrcadlených obrázků clony (šestiúhelníky) na přímce slunce–střed
        if (vis > 0.01) {
          let Esun = luminance(g.sun_e.rgb) * vis;
          let ax = vec2f(0.5) - uvs;
          let ks = array<f32, 6>(0.45, 0.78, 1.15, 1.45, 1.75, 2.3);
          let rs = array<f32, 6>(0.035, 0.018, 0.06, 0.012, 0.09, 0.05);
          let tints = array<vec3f, 6>(vec3f(1.0, 0.7, 0.35), vec3f(0.4, 0.9, 0.6), vec3f(0.45, 0.6, 1.0),
                                      vec3f(1.0, 0.5, 0.7), vec3f(0.6, 0.8, 1.0), vec3f(1.0, 0.85, 0.6));
          for (var i = 0; i < 6; i++) {
            let gp = uvs + ax * ks[i];
            var q = (in.uv - gp) * vec2f(aspect, 1.0);
            // šestiúhelník (6 lamel clony)
            let an = atan2(q.y, q.x);
            let hexr = length(q) * cos(fract(an / 1.0472 + 0.5) * 1.0472 - 0.5236) / 0.866;
            let disk = smoothstep(rs[i], rs[i] * 0.8, hexr) * (0.6 + 0.4 * smoothstep(0.0, rs[i], hexr));
            c += tints[i] * disk * Esun * 0.03 * (pupil / 4.0);
          }
        }
      }
    }
    let cosA = dot(rd, Ls);
    let theta = max(degrees(acos(clamp(cosA, -1.0, 1.0))), 0.6);
    let E = luminance(g.sun_e.rgb) * vis * max(dot(g.cam_fwd.xyz, Ls), 0.0);
    // paprsky koróny (řasy a čočka) blízko slunce
    let side = normalize(cross(Ls, vec3f(0.0, 1.0, 0.0)));
    let upv = cross(side, Ls);
    let phi = atan2(dot(rd, upv), dot(rd, side));
    let rays = 1.0 + 0.8 * pow(abs(cos(phi * 9.0 + 0.7)), 60.0) * smoothstep(12.0, 1.0, theta);
    let veil = 10.0 * E / (theta * theta) * rays * (pupil / 4.0);
    c += normalize(g.sun_e.rgb + vec3f(1e-6)) * veil * 0.577 * min(1.0, 3.0 / max(theta, 1.0));
  }

  // bloom: slabý široký rozptyl (≈4 % energie), zachovává celkový jas
  let bl = textureSampleLevel(bloomTex, samp, in.uv, 0.0).rgb;
  c = mix(c, bl, 0.045);
  // odlesky jen od extrémně jasných zdrojů (slunce, odlesk slunce na vodě)
  c += flare(in.uv, 12000.0, aspect) * 0.01;

  // paobraz: lokálně vybělené čípky reagují slaběji (normováno průměrným vybělením, takže
  // rovnoměrné denní vybělení obraz neztmaví – to řeší adaptace); kanály zvlášť -> doplňkové barvy
  // rozmazaná mapa (mikropohyby oka): stav vybělení (rgb) i ustálené vybělení aktuálního obrazu (a)
  var pl = vec4f(0.0);
  let rt = 1.0 / vec2f(textureDimensions(retina));
  for (var k = 0; k < 9; k++) {
    let o = vec2f(f32(k % 3) - 1.0, f32(k / 3) - 1.0) * rt * 2.0;
    pl += textureSampleLevel(retina, samp, in.uv + o, 0.0);
  }
  pl /= 9.0;
  // paobraz = jen přebytek vybělení proti tomu, co vytváří aktuální obraz (při klidném pohledu nula,
  // takže žádné světlé lemy kolem siluet); projeví se po pohledu do slunce a pohybu očí
  let excess = max(pl.rgb - vec3f(pl.a), vec3f(0.0));
  // jen po extrémním vybělení (pohled do slunce); oblohu a světlé plochy oko mikropohyby „roztírá“,
  // takže viditelný paobraz po nich nevzniká (dřív se do obrazu „vypalovaly“ předchozí scény)
  c *= vec3f(1.0) - 0.6 * smoothstep(vec3f(0.6), vec3f(0.92), excess);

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
  // AgX má střední šedou 0,18 výš než ACES -> o něco nižší expozice
  var o = agx(x * 1.15);

  // jemná vinětace a zaměřovací bod
  let d = in.uv - 0.5;
  o *= 1.0 - dot(d, d) * 0.25;
  // přivřená víčka při oslnění: rozmazané tmavé okraje nahoře a dole
  let sq = eye[3];
  if (sq > 0.01) {
    let top = smoothstep(1.0 - 0.38 * sq, 1.0 - 0.38 * sq + 0.14, 1.0 - in.uv.y);
    let bot = smoothstep(1.0 - 0.30 * sq, 1.0 - 0.30 * sq + 0.14, in.uv.y);
    o *= 1.0 - 0.85 * max(top, bot);
  }
  let pc = (in.uv - 0.5) * vec2f(aspect, 1.0);
  if (length(pc) < 0.0022) { o = mix(o, vec3f(0.95), 0.8); }
  return vec4f(o, 1.0);
}
