// terra-water: FFT oceán (Tessendorf). Spektrum h(k,t) -> 2D inverzní FFT (Stockham radix-2) -> textura
// rgba = (výška, dh/dx, dh/dz, 0). Výška i sklony v jednom průchodu: F1 = h + i*dh/dx, F2 = dh/dz.

struct OP {
  time: f32,
  n: u32,
  p: u32,
  dir: u32,
  size: f32,
  pad0: f32,
  pad1: f32,
  pad2: f32,
};
@group(0) @binding(0) var<uniform> op: OP;
@group(0) @binding(1) var<storage, read> src: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> dst: array<vec4f>;
@group(0) @binding(3) var outTex: texture_storage_2d<rgba16float, write>;

const PI: f32 = 3.14159265;

fn cmul(a: vec2f, b: vec2f) -> vec2f {
  return vec2f(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

// h(k,t) = h0(k) e^{iwt} + conj(h0(-k)) e^{-iwt}, disperze hluboké vody w = sqrt(g|k|)
@compute @workgroup_size(16, 16)
fn spectrum(@builtin(global_invocation_id) gid: vec3u) {
  let n = op.n;
  if (gid.x >= n || gid.y >= n) { return; }
  let idx = gid.y * n + gid.x;
  var mx = i32(gid.x);
  var mz = i32(gid.y);
  if (mx >= i32(n / 2u)) { mx -= i32(n); }
  if (mz >= i32(n / 2u)) { mz -= i32(n); }
  let k = vec2f(f32(mx), f32(mz)) * (2.0 * PI / op.size);
  let w = sqrt(9.81 * length(k));
  let e = vec2f(cos(w * op.time), sin(w * op.time));
  let s = src[idx];
  let h = cmul(s.xy, e) + cmul(s.zw, vec2f(e.x, -e.y));
  let sx = vec2f(-k.x * h.y, k.x * h.x); // i kx h
  let sz = vec2f(-k.y * h.y, k.y * h.x); // i kz h
  dst[idx] = vec4f(h.x - sx.y, h.y + sx.x, sz.x, sz.y);
}

// jeden stupeň inverzní FFT po řádcích (dir 0) nebo sloupcích (dir 1), dvě komplexní pole najednou
@compute @workgroup_size(64)
fn fft(@builtin(global_invocation_id) gid: vec3u) {
  let n = op.n;
  let half = n / 2u;
  if (gid.x >= half * n) { return; }
  let line = gid.x / half;
  let j = gid.x % half;
  let p = op.p;
  let k = j & (p - 1u);
  var i0 = line * n + j;
  var i1 = line * n + j + half;
  var o0 = line * n + (j - k) * 2u + k;
  var o1 = o0 + p;
  if (op.dir == 1u) {
    i0 = j * n + line;
    i1 = (j + half) * n + line;
    o0 = ((j - k) * 2u + k) * n + line;
    o1 = ((j - k) * 2u + k + p) * n + line;
  }
  let ang = PI * f32(k) / f32(p);
  let w = vec2f(cos(ang), sin(ang));
  let u = src[i0];
  let v = src[i1];
  let wv = vec4f(cmul(w, v.xy), cmul(w, v.zw));
  dst[o0] = u + wv;
  dst[o1] = u - wv;
}

@compute @workgroup_size(16, 16)
fn finish(@builtin(global_invocation_id) gid: vec3u) {
  let n = op.n;
  if (gid.x >= n || gid.y >= n) { return; }
  let v = src[gid.y * n + gid.x];
  textureStore(outTex, vec2i(gid.xy), vec4f(v.x, v.y, v.z, 0.0));
}
