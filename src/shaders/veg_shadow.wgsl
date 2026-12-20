// Stínová mapa vegetace z pohledu slunce (jen hloubka).
struct ShadowU {
  vp: mat4x4f,
  params: vec4f,
};
@group(0) @binding(0) var<storage, read> vinst: array<vec4f>;
@group(0) @binding(1) var<storage, read> vis: array<u32>;
@group(0) @binding(2) var<uniform> su: ShadowU;

@vertex
fn vs_shadow(@location(0) pos: vec3f, @builtin(instance_index) ii: u32) -> @builtin(position) vec4f {
  let i = vis[ii];
  let c0 = vinst[i * 5u];
  let c1 = vinst[i * 5u + 1u];
  let c2 = vinst[i * 5u + 2u];
  let wp = c0.xyz * pos.x + c1.xyz * pos.y + c2.xyz * pos.z + vec3f(c0.w, c1.w, c2.w);
  return su.vp * vec4f(wp, 1.0);
}
