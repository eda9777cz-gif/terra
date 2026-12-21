// Stínová mapa vegetace z pohledu slunce (jen hloubka), jedna kaskáda na průchod.
struct PassU {
  vp: mat4x4f,
};
@group(0) @binding(0) var<storage, read> vinst: array<vec4f>;
@group(0) @binding(1) var<storage, read> vis: array<u32>;
@group(0) @binding(2) var<uniform> pu: PassU;
@group(0) @binding(3) var<storage, read> leaves: array<vec4f>;
override LEAF_SEGS: u32 = 3u;

fn instPos(pos: vec3f, ii: u32) -> vec4f {
  let i = vis[ii] & 0x3FFFFFFFu;
  let c0 = vinst[i * 7u];
  let c1 = vinst[i * 7u + 1u];
  let c2 = vinst[i * 7u + 2u];
  var wp = c0.xyz * pos.x + c1.xyz * pos.y + c2.xyz * pos.z + vec3f(c0.w, c1.w, c2.w);
  let e = vinst[i * 7u + 5u];
  if (e.w > 0.5 && e.w < 1.5) {
    let hy = max(wp.y - c1.w, 0.0);
    wp += vec3f(e.x, 0.0, e.y) * hy * hy / e.z;
  }
  return pu.vp * vec4f(wp, 1.0);
}

@vertex
fn vs_shadow_leaf(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> @builtin(position) vec4f {
  let per = 12u * LEAF_SEGS;
  return instPos(leafVertex(vi / per, vi % per, LEAF_SEGS).pos, ii);
}

@vertex
fn vs_shadow(@location(0) pos: vec3f, @builtin(instance_index) ii: u32) -> @builtin(position) vec4f {
  let i = vis[ii] & 0x3FFFFFFFu;
  let c0 = vinst[i * 7u];
  let c1 = vinst[i * 7u + 1u];
  let c2 = vinst[i * 7u + 2u];
  var wp = c0.xyz * pos.x + c1.xyz * pos.y + c2.xyz * pos.z + vec3f(c0.w, c1.w, c2.w);
  let e = vinst[i * 7u + 5u];
  if (e.w > 0.5 && e.w < 1.5) {
    let hy = max(wp.y - c1.w, 0.0);
    wp += vec3f(e.x, 0.0, e.y) * hy * hy / e.z;
  }
  return pu.vp * vec4f(wp, 1.0);
}
