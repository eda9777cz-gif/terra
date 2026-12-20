// Rozptyl světla (bloom): pyramida zmenšenin (13 vzorků, Jimenez 2014) a zpětné skládání stanovým filtrem.
// Ve skutečném oku jde o rozptyl v rohovce, čočce a sklivci – široké, slabé halo kolem jasných ploch.
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var low: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

fn tap(uv: vec2f, o: vec2f) -> vec3f {
  return textureSampleLevel(src, samp, uv + o, 0.0).rgb;
}

// zmenšení: vážená kombinace 13 vzorků (bez blikání jednotlivých jasných pixelů)
@fragment
fn fs_down(in: VSOut) -> @location(0) vec4f {
  let t = 1.0 / vec2f(textureDimensions(src));
  let uv = in.uv;
  let a = tap(uv, t * vec2f(-2.0, -2.0)); let b = tap(uv, t * vec2f(0.0, -2.0)); let c = tap(uv, t * vec2f(2.0, -2.0));
  let d = tap(uv, t * vec2f(-2.0, 0.0));  let e = tap(uv, vec2f(0.0));            let f = tap(uv, t * vec2f(2.0, 0.0));
  let g2 = tap(uv, t * vec2f(-2.0, 2.0)); let h = tap(uv, t * vec2f(0.0, 2.0));   let i = tap(uv, t * vec2f(2.0, 2.0));
  let j = tap(uv, t * vec2f(-1.0, -1.0)); let k = tap(uv, t * vec2f(1.0, -1.0));
  let l = tap(uv, t * vec2f(-1.0, 1.0));  let m = tap(uv, t * vec2f(1.0, 1.0));
  var o = e * 0.125 + (a + c + g2 + i) * 0.03125 + (b + d + f + h) * 0.0625 + (j + k + l + m) * 0.125;
  // ochrana proti NaN/Inf ze scény
  o = select(vec3f(0.0), min(o, vec3f(6.0e4)), o == o);
  return vec4f(o, 1.0);
}

// skládání: aktuální úroveň + zvětšená nižší úroveň (stanový filtr 3x3)
@fragment
fn fs_up(in: VSOut) -> @location(0) vec4f {
  let t = 1.0 / vec2f(textureDimensions(low));
  var u = vec3f(0.0);
  for (var y = -1; y <= 1; y++) {
    for (var x = -1; x <= 1; x++) {
      let w = (2.0 - abs(f32(x))) * (2.0 - abs(f32(y))) / 16.0;
      u += textureSampleLevel(low, samp, in.uv + vec2f(f32(x), f32(y)) * t, 0.0).rgb * w;
    }
  }
  let s = textureSampleLevel(src, samp, in.uv, 0.0).rgb;
  // širší úrovně mají větší váhu (rozptyl v oku má dlouhý „ocas“, Vos 1984)
  return vec4f(mix(s, u, 0.62), 1.0);
}
