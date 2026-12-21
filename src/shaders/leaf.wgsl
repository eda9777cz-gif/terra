// Listy stromů a keřů kreslené z popisu (vertex pulling): každý list = 2 × vec4 v `leaves`.
// a = báze řapíku (xyz, prostor prototypu) + délka; b = oct(směr), oct(normála čepele), šířka, balené
// parametry (tvar 4 b | variace 4 b | okluze 4 b | prověšení 8 b | prohnutí 4 b | podíl řapíku 4 b).
// Čepel je pás s 3 sloupci (okraj, žebro, okraj) a LEAF_SEGS úseky: první úsek je řapík, další čepel.
// Obrys čepele podle tvaru: 0 eliptický, 1 obvejčitý, 2 vejčitý, 3 srdčitý, 4 okrouhlý, 5 kopinatý,
// 6 lopatkovitý, 7 laločnatý, 8 jehlicovitá větévka (přesličník).

fn leafOct(e: u32) -> vec3f {
  let x = f32(i32(e << 16u) >> 16u) / 32767.0;
  let y = f32(i32(e) >> 16u) / 32767.0;
  var n = vec3f(x, y, 1.0 - abs(x) - abs(y));
  if (n.z < 0.0) {
    let xy = (1.0 - abs(n.yx)) * select(vec2f(-1.0), vec2f(1.0), n.xy >= vec2f(0.0));
    n = vec3f(xy, n.z);
  }
  return normalize(n);
}

// poloviční šířka čepele (podíl W/2) v poloze t (0 báze čepele .. 1 špička)
fn leafHalfWidth(shape: u32, t: f32) -> f32 {
  var c = 0.5;      // poloha největší šířky
  var pb = 2.0;     // zaoblení báze (2 = elipsa, 1 = klín)
  var pt = 2.0;     // zaoblení špičky
  switch shape {
    case 1u: { c = 0.66; pb = 1.15; pt = 2.2; }   // obvejčitý, klínovitá báze
    case 2u: { c = 0.36; pb = 2.4; pt = 1.4; }    // vejčitý, zašpičatělý
    case 3u: { c = 0.28; pb = 3.0; pt = 1.25; }   // srdčitý (laloky řeší tvar řady), zašpičatělý
    case 4u: { c = 0.48; pb = 2.6; pt = 2.4; }    // okrouhlý
    case 5u: { c = 0.32; pb = 1.6; pt = 1.15; }   // kopinatý
    case 6u: { c = 0.78; pb = 1.0; pt = 2.4; }    // lopatkovitý
    case 7u: { c = 0.5; pb = 2.0; pt = 1.8; }     // laločnatý
    default: {}
  }
  if (shape == 8u) { return 1.0; }
  var x = 0.0;
  var body = 0.0;
  if (t < c) {
    x = (c - t) / c;
    body = pow(max(1.0 - pow(x, pb), 0.0), 1.0 / pb);
  } else {
    x = (t - c) / (1.0 - c);
    body = pow(max(1.0 - pow(x, pt), 0.0), 1.0 / pt);
  }
  if (shape == 6u && t < c) { body = mix(0.12, 1.0, pow(1.0 - x, 1.6)); }
  if (shape == 1u && t < c) { body = mix(0.06, 1.0, pow(max(1.0 - x, 0.0), 0.9)); }
  if (shape == 7u) {
    // hluboké zpeřené laloky v horních dvou třetinách (chlebovník)
    let lob = 0.5 + 0.5 * cos(t * 6.2832 * 3.5);
    body *= mix(1.0, mix(0.35, 1.0, lob), smoothstep(0.15, 0.3, t));
  }
  return body;
}

struct LeafVert {
  pos: vec3f,
  nrm: vec3f,
  across: f32,  // 0..1 napříč čepelí
  t: f32,       // 0 báze .. 1 špička
  va: vec2f,    // variace, okluze
  shape: u32,
  sdir: vec3f,  // směr od žebra k tomuto vrcholu napříč čepelí (0 na žebru)
  hw: f32,      // poloviční šířka čepele v tomto místě (prostor prototypu)
};

// Vrchol `lv` (0 .. 12·LEAF_SEGS) listu `li`.
fn leafVertex(li: u32, lv: u32, segs: u32) -> LeafVert {
  let a = leaves[li * 2u];
  let b = bitcast<vec4u>(leaves[li * 2u + 1u]);
  var base = a.xyz;
  var len = a.w;
  let dir = leafOct(b.x);
  var up = leafOct(b.y);
  let width = bitcast<f32>(b.z);
  let misc = b.w;
  let shape = misc & 15u;
  let vr = f32((misc >> 4u) & 15u) / 15.0;
  let ao = f32((misc >> 8u) & 15u) / 15.0;
  let droop = f32((misc >> 12u) & 255u) / 255.0;
  let fold = f32((misc >> 20u) & 15u) / 30.0;
  var pet = f32((misc >> 24u) & 15u) / 30.0;
  // hrubý list (vzdálený LOD, stín): bez řapíku, všechny úseky pro čepel
  if (segs < 4u && pet > 0.0) {
    base += dir * (len * pet);
    len *= 1.0 - pet;
    pet = 0.0;
  }
  // trojúhelníky úseku: (r0L r1L r0M) (r0M r1L r1M) (r0M r1M r0R) (r0R r1M r1R)
  let seg = lv / 12u;
  let k = lv % 12u;
  var rowOff = array<u32, 12>(0u, 1u, 0u, 0u, 1u, 1u, 0u, 1u, 0u, 0u, 1u, 1u);
  var colIdx = array<u32, 12>(0u, 0u, 1u, 1u, 0u, 1u, 1u, 1u, 2u, 2u, 1u, 2u);
  let row = seg + rowOff[k];
  let col = colIdx[k];
  // řada 0 = báze řapíku, řada 1 = báze čepele, dál čepel s hustším dělením u báze a špičky
  var tl = 0.0;      // poloha podél celého listu (0..1 délky)
  var tb = 0.0;      // poloha podél čepele
  var halfw = 0.0;
  let bladeSegs = max(f32(segs) - 1.0, 1.0);
  if (pet < 0.01 || shape == 8u) {
    let s = f32(row) / f32(segs);
    tb = select(0.5 - 0.5 * cos(3.14159 * s), s, shape == 8u);
    tl = tb;
  } else if (row == 0u) {
    tl = 0.0;
    tb = -1.0;
  } else {
    let s = f32(row - 1u) / bladeSegs;
    tb = 0.5 - 0.5 * cos(3.14159 * s);
    tl = pet + (1.0 - pet) * tb;
  }
  var mid = tl;
  if (tb < 0.0) {
    halfw = 0.0024 / max(width, 1e-4); // řapík ~2,4 mm
  } else {
    var tt = tb;
    if (shape == 3u || shape == 4u) {
      // srdčitá / okrouhlá báze: laloky sahají za úpon řapíku, žebro začíná v zářezu
      let lobe = select(0.06, 0.16, shape == 3u);
      tt = mix(-lobe, 1.0, tb);
      if (tt < 0.0) {
        halfw = sqrt(max(1.0 - pow(tt / lobe, 2.0), 0.0)) * 0.7;
      } else {
        halfw = leafHalfWidth(shape, tt);
      }
      mid = pet + (1.0 - pet) * max(tt, 0.0);
      tl = pet + (1.0 - pet) * tt;
    } else {
      halfw = leafHalfWidth(shape, tt);
    }
    halfw = max(halfw, 0.01);
  }
  let side = select(select(-1.0, 0.0, col == 1u), 1.0, col == 0u);
  let along = select(tl, mid, col == 1u);
  // prověšení: list se ohýbá dolů úměrně t² (v prostoru prototypu je Y nahoru)
  let center = base + dir * (len * along) - vec3f(0.0, 1.0, 0.0) * (droop * len * along * along);
  let tang = normalize(dir * len - vec3f(0.0, 1.0, 0.0) * (2.0 * droop * len * along) + vec3f(1e-6));
  let s2 = normalize(cross(tang, up) + vec3f(1e-6, 0.0, 0.0));
  let nup = normalize(cross(s2, tang));
  let w = width * 0.5 * halfw;
  let lift = nup * (w * fold) * abs(side);
  var o: LeafVert;
  o.pos = center + s2 * (w * side) + lift;
  o.nrm = normalize(nup - s2 * (fold * side));
  o.across = 0.5 - 0.5 * side;
  o.t = clamp(max(tb, 0.0), 0.0, 1.0);
  o.va = vec2f(vr, ao);
  o.shape = shape;
  o.sdir = s2 * side;
  o.hw = w;
  return o;
}
