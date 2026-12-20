// Sdílené definice pro všechny průchody (vkládá se na začátek každého shaderu).
struct G {
  cam_pos: vec4f,    // xyz, w = tan(fov_y/2)
  cam_fwd: vec4f,    // xyz, w = aspect
  cam_right: vec4f,
  cam_up: vec4f,
  prev_pos: vec4f,
  prev_fwd: vec4f,
  prev_right: vec4f,
  prev_up: vec4f,
  sun_dir: vec4f,
  sun_e: vec4f,      // ozáření od slunce u země (lux), rgb
  moon_dir: vec4f,   // w = osvětlená část disku
  moon_e: vec4f,
  sky_amb: vec4f,    // ambientní ozáření oblohou (lux), w = pokrytí mraky
  weather: vec4f,    // x = vítr m/s, y = směr větru (rad), z = amplituda vln (m), w = hustota oparu
  world: vec4f,      // x = velikost světa (m), y = rozlišení mapy, z = čas (s), w = číslo snímku
  res: vec4f,        // interní rozlišení w,h, jitter x,y (px)
  misc: vec4f,       // x = dt, y = déšť/vlhkost, z = reset historie (+2 = ladicí SDF rostliny), w = dlaždice oceánu
};

const PI: f32 = 3.14159265;

struct VSOut {
  @builtin(position) pos: vec4f,
  @location(0) uv: vec2f,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VSOut {
  var p = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
  var o: VSOut;
  o.pos = vec4f(p[i], 0.0, 1.0);
  o.uv = p[i] * vec2f(0.5, -0.5) + 0.5;
  return o;
}

fn luminance(c: vec3f) -> f32 {
  return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}
