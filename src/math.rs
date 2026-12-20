//! terra-math: šum a pomocné funkce sdílené CPU stranou.

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn hash2(x: f32, y: f32) -> f32 {
    let mut h = (x * 127.1 + y * 311.7).sin() * 43758.547;
    h -= h.floor();
    h
}

pub fn vnoise2(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(ix, iy);
    let b = hash2(ix + 1.0, iy);
    let c = hash2(ix, iy + 1.0);
    let d = hash2(ix + 1.0, iy + 1.0);
    a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy
}

/// fBm v rozsahu přibližně 0..1.
pub fn fbm2(x: f32, y: f32, oct: u32) -> f32 {
    let (mut sum, mut amp, mut norm) = (0.0, 0.5, 0.0);
    let (mut px, mut py) = (x, y);
    for _ in 0..oct {
        sum += vnoise2(px, py) * amp;
        norm += amp;
        amp *= 0.5;
        let nx = px * 1.6 - py * 1.2;
        let ny = px * 1.2 + py * 1.6;
        px = nx + 3.1;
        py = ny - 1.7;
    }
    sum / norm
}
