// Časová akumulace s reprojekcí (TAA). Jitter + historie = antialiasing a odšumění mraků a hran.
@group(0) @binding(0) var<uniform> g: G;
@group(0) @binding(1) var cur: texture_2d<f32>;
@group(0) @binding(2) var hist: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

fn tm(c: vec3f) -> vec3f { return c / (1.0 + luminance(c)); }
fn itm(c: vec3f) -> vec3f { return c / max(1.0 - luminance(c), 1e-4); }

@fragment
fn fs(in: VSOut) -> @location(0) vec4f {
  let ip = vec2i(in.pos.xy);
  let dims = vec2i(textureDimensions(cur));
  let c0 = textureLoad(cur, ip, 0);
  // záporná vzdálenost: pohyblivá pěna – bez vektorů pohybu jen krátká historie
  let moving = c0.a < 0.0;
  let c = vec4f(c0.rgb, abs(c0.a));
  // relativní tonemapping před ořezem okolí: stabilní i pro velký HDR rozsah
  let scale = 1.0 / max(luminance(textureLoad(cur, dims / 2, 0).rgb), 1e-3);
  var mn = vec3f(1e9);
  var mx = vec3f(-1e9);
  for (var y = -1; y <= 1; y++) {
    for (var x = -1; x <= 1; x++) {
      let s = tm(textureLoad(cur, clamp(ip + vec2i(x, y), vec2i(0), dims - 1), 0).rgb * scale);
      mn = min(mn, s);
      mx = max(mx, s);
    }
  }
  let ndc = vec2f(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
  let tanf = g.cam_pos.w;
  let rd = normalize(g.cam_fwd.xyz + g.cam_right.xyz * ndc.x * tanf * g.cam_fwd.w + g.cam_up.xyz * ndc.y * tanf);
  let wp = g.cam_pos.xyz + rd * c.a;
  let v = wp - g.prev_pos.xyz;
  let z = dot(v, g.prev_fwd.xyz);
  var alpha = 1.0;
  var outc = c.rgb;
  if (z > 0.01 && fract(g.misc.z * 0.5) < 0.25) {
    let sx = dot(v, g.prev_right.xyz) / (z * tanf * g.cam_fwd.w);
    let sy = dot(v, g.prev_up.xyz) / (z * tanf);
    let uvp = vec2f(sx * 0.5 + 0.5, 0.5 - sy * 0.5);
    if (all(uvp > vec2f(0.0)) && all(uvp < vec2f(1.0))) {
      let h = textureSampleLevel(hist, samp, uvp, 0.0);
      let hc = clamp(tm(h.rgb * scale), mn, mx);
      outc = itm(mix(hc, tm(c.rgb * scale), select(0.1, 0.55, moving))) / scale;
      alpha = 0.1;
    }
  }
  return vec4f(outc, c.a);
}
