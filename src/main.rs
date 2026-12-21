//! Terra engine, fáze F0: okno, pevný krok simulace, procedurální ostrov, oceán, atmosféra, oko.
//!
//! Spuštění:            cargo run --release
//! Snímek bez okna:     cargo run --release -- --shot out.png --w 1280 --h 720 --tod 9.5 --weather 0 \
//!                        --cam x,y,z,yaw,pitch --frames 24

mod atmo;
mod audio;
mod obstacles;
mod fauna;
mod sand;
mod sandgpu;
mod simtimer;
mod surf;
mod watergpu;
mod foamgpu;
mod body;
mod eco;
mod felling;
mod veg;
mod gen;
mod math;
mod ocean;
mod player;
mod render;
mod stones;
mod world;

use glam::Vec3;
use player::{Input, Player};
use render::{Camera, Renderer};
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};
use world::{Weather, World};

const SIM_HZ: f32 = 120.0;
const FOV_Y: f32 = 65.0;

struct Args {
    shot: Option<String>,
    w: u32,
    h: u32,
    tod: f32,
    weather: u32,
    seed: u32,
    cam: Option<[f32; 5]>,
    frames: u32,
    /// vykreslit tělo hráče (náhled pohledu z první osoby)
    body: bool,
    /// offline zvuk do WAV
    wav: Option<String>,
}

/// Limity zařízení: výchozí, ale větší buffery pro geometrii vegetace (až 1 GiB, pokud GPU dovolí).
fn limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
    let a = adapter.limits();
    wgpu::Limits {
        max_buffer_size: a.max_buffer_size.min(1 << 30),
        max_storage_buffer_binding_size: a.max_storage_buffer_binding_size.min(1 << 30),
        max_storage_buffers_per_shader_stage: a.max_storage_buffers_per_shader_stage.min(16).max(8),
        ..wgpu::Limits::default()
    }
}

fn parse_args() -> Args {
    let mut a = Args { shot: None, w: 1280, h: 720, tod: 9.0, weather: 0, seed: 7, cam: None, frames: 24, body: false, wav: None };
    let v: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < v.len() {
        let next = v.get(i + 1).cloned().unwrap_or_default();
        match v[i].as_str() {
            "--shot" => a.shot = Some(next),
            "--w" => a.w = next.parse().unwrap_or(a.w),
            "--h" => a.h = next.parse().unwrap_or(a.h),
            "--tod" => a.tod = next.parse().unwrap_or(a.tod),
            "--weather" => a.weather = next.parse().unwrap_or(a.weather),
            "--seed" => a.seed = next.parse().unwrap_or(a.seed),
            "--frames" => a.frames = next.parse().unwrap_or(a.frames),
            "--wav" => a.wav = Some(next),
            "--body" => {
                a.body = true;
                i += 1;
                continue;
            }
            "--cam" => {
                let p: Vec<f32> = next.split(',').filter_map(|s| s.parse().ok()).collect();
                if p.len() == 5 {
                    a.cam = Some([p[0], p[1], p[2], p[3], p[4]]);
                }
            }
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    a
}

/// Najde místo na pláži (výška 0.4-1.5 m) s výhledem na moře.
fn spawn_point(world: &World) -> (Vec3, f32) {
    for k in 0..64 {
        let ang = k as f32 * 0.7 + 2.2;
        let dir = Vec3::new(ang.cos(), 0.0, ang.sin());
        let mut r = 0.0;
        while r < 480.0 {
            let p = dir * r;
            let h = world.terrain.height_at(p.x, p.z);
            if h > 0.4 && h < 1.5 && world.terrain.height_at(p.x + dir.x * 25.0, p.z + dir.z * 25.0) < -0.3 {
                // pohled podél pláže, mírně k moři
                let yaw = (dir.x).atan2(-dir.z) + 0.9;
                return (Vec3::new(p.x, h, p.z), yaw);
            }
            r += 1.0;
        }
    }
    (Vec3::new(0.0, 30.0, 0.0), 0.0)
}

async fn gpu(compatible: Option<&wgpu::Surface<'_>>) -> (wgpu::Adapter, wgpu::Device, wgpu::Queue) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: compatible,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })
        .await
        .expect("zadny GPU adapter");
    log::info!("GPU: {:?}", adapter.get_info());
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("terra"),
            required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
            required_limits: limits(&adapter),
            ..Default::default()
        })
        .await
        .expect("nelze vytvorit zarizeni");
    (adapter, device, queue)
}

fn headless(args: &Args) {
    let mut world = World::new(args.seed, args.tod, args.weather);
    let (pos, yaw, pitch) = match args.cam {
        Some(c) => (Vec3::new(c[0], c[1], c[2]), c[3], c[4]),
        None => {
            let (p, y) = spawn_point(&world);
            log::info!("spawn {:.1},{:.1},{:.1} yaw {:.2}", p.x, p.y, p.z, y);
            (p + Vec3::Y * 1.7, y, -0.08)
        }
    };
    // ladicí kamera u stromu: TERRA_CAM_TREE=druh[:vzdálenost_v_násobcích_výšky[:index[:výška_cíle]]]
    let (pos, yaw, pitch) = match std::env::var("TERRA_CAM_TREE").ok().zip(world.vegetation.as_ref().zip(world.flora.as_ref())) {
        Some((spec, (veg, flora))) => {
            let mut it = spec.split(':');
            let id = it.next().unwrap_or("");
            let k: f32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(1.1);
            let nth: usize = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let aim: f32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.45);
            let mut cand: Vec<_> = veg.instances.iter()
                .filter(|p| flora.species.get(p.species as usize).map_or(false, |s| s.id == id))
                .collect();
            // nejvyšší jedinci první (dospělý strom)
            cand.sort_by(|a, b| b.height.partial_cmp(&a.height).unwrap());
            match cand.get(nth.min(cand.len().saturating_sub(1))) {
                Some(p) => {
                    let base = Vec3::from(p.pos);
                    let d = (p.height * k).max(1.2);
                    // kamera z moře (na stranu nižšího terénu), aby výhled nezakryly jiné stromy
                    let mut best = (0.0f32, f32::MAX);
                    for i in 0..24 {
                        let a = i as f32 / 24.0 * std::f32::consts::TAU;
                        let e = Vec3::new(base.x + a.sin() * d, 0.0, base.z - a.cos() * d);
                        let h = world.terrain.height_at(e.x, e.z);
                        if h < 0.2 { continue; } // ne ve vodě
                        // penalizace: jiné rostliny mezi kamerou a stromem (koruna protíná zorný paprsek)
                        let mut pen = 0.0;
                        for q in &veg.instances {
                            if std::ptr::eq(q, *p) || q.height < 1.0 { continue; }
                            let qp = Vec3::new(q.pos[0], 0.0, q.pos[2]);
                            let ab = Vec3::new(base.x, 0.0, base.z) - e;
                            let f = ((qp - e).dot(ab) / ab.length_squared()).clamp(0.0, 0.85);
                            let dd = (e + ab * f - qp).length();
                            if dd < q.crown_radius.max(0.5) + 0.5 { pen += q.height.min(8.0); }
                        }
                        let score = pen + h * 0.3;
                        if score < best.1 { best = (a, score); }
                    }
                    let a = best.0;
                    let eye_y = world.terrain.height_at(base.x + a.sin() * d, base.z - a.cos() * d).max(0.3) + 1.7;
                    let eye = Vec3::new(base.x + a.sin() * d, eye_y, base.z - a.cos() * d);
                    let tgt = base + Vec3::Y * (p.height * aim).max(0.3);
                    let dir = (tgt - eye).normalize();
                    log::info!("kamera u {id}: vyska {:.1} m, oko {:.1},{:.1},{:.1}", p.height, eye.x, eye.y, eye.z);
                    (eye, dir.x.atan2(-dir.z), dir.y.asin())
                }
                None => (pos, yaw, pitch),
            }
        }
        None => (pos, yaw, pitch),
    };
    // náhled těla: kamera v očích hráče stojícího na terénu
    let pos = if args.body { Vec3::new(pos.x, world.terrain.height_at(pos.x, pos.z).max(0.0) + 1.685, pos.z) } else { pos };
    let (_a, device, queue) = pollster::block_on(gpu(None));
    let fmt = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut r = Renderer::new(device, queue, fmt, &world);
    // náhled kácení: nejbližší strom před kamerou porazit kamenem a nechat dopadnout
    if std::env::var("TERRA_FELL").is_ok() {
        let fwd = Vec3::new(yaw.sin(), 0.0, -yaw.cos());
        let best = world.obstacles.trunks.iter().enumerate()
            .filter(|(_, t)| t.radius > 0.05 && (t.base - pos).dot(fwd) > 3.0)
            .min_by(|a, b| (a.1.base - pos).length().partial_cmp(&(b.1.base - pos).length()).unwrap())
            .map(|(i, t)| (i, *t));
        if let Some((_, t)) = best {
            let eye = t.base + Vec3::new(-fwd.x * 0.8, 1.2, -fwd.z * 0.8);
            let aim = (t.base + Vec3::new(t.lean[0] * 1.2, 1.2, t.lean[1] * 1.2) - eye).normalize();
            let mut fl = felling::Felling::default();
            let mut n = 0;
            while fl.falling.is_empty() && n < 2000 {
                fl.strike(&mut world.obstacles, &world.terrain, eye, aim, 0.06);
                fl.step(0.5);
                n += 1;
            }
            for _ in 0..600 {
                fl.step(1.0 / 120.0);
            }
            for f in &fl.falling {
                log::info!("kaceni: {} uderu, uhel {:.2} rad (klid {:.2}), delka {:.1} m", n, f.angle, f.rest, f.length);
                r.veg.set_plant_rotation(&r.queue, f.plant, f.rotation(), f.pivot);
            }
        }
    }
    // náhled stop: hráč ušel ~4 m směrem ke kameře (stopy vedou pod kamerou dopředu)
    if args.body {
        let fwd = Vec3::new(yaw.sin(), 0.0, -yaw.cos());
        let start = pos - Vec3::Y * 1.685 + fwd * 1.0;
        let mut pl = Player::new(start, yaw);
        pl.on_ground = true;
        pl.vel = fwd * 1.4;
        world.sand.recenter(start);
        let dt = 1.0 / 60.0;
        for _ in 0..200 {
            let ph0 = pl.step_phase;
            pl.pos += pl.vel * dt;
            pl.pos.y = world.terrain.height_at(pl.pos.x, pl.pos.z);
            pl.step_phase += dt * std::f32::consts::TAU * (0.45 + 0.17 * 1.4);
            for (left, at) in [(true, std::f32::consts::FRAC_PI_2), (false, 3.0 * std::f32::consts::FRAC_PI_2)] {
                let tau = std::f32::consts::TAU;
                if ((pl.step_phase - at) / tau).floor() > ((ph0 - at) / tau).floor() {
                    let (p, d) = body::foot_strike(&pl, left);
                    world.sand.footprint(&world.terrain, p, d, left, 1.17, 0.0);
                }
            }
        }
    }
    // krabi: 40 s simulace (jako v noci) s hráčem opodál, aby vylezli z nor
    for _ in 0..1200 {
        world.fauna.step(1.0 / 30.0, &world.terrain, pos + Vec3::new(18.0, 0.0, 18.0), 0.0, -0.3);
    }
    for _ in 0..300 {
        world.birds.step(1.0 / 30.0, &world.terrain, Vec3::new(2.0, 0.0, 1.0));
    }
    world.sand.recenter(pos);
    world.fauna.stamp_burrows(&mut world.sand, &world.terrain, pos);
    // příboj a písek: 12 s náběh simulací (GPU) před snímkem
    {
        let w = &mut world;
        let sun_y = w.sky.sun_dir.y;
        w.surf.step(&w.terrain, pos);
        log::info!("prilboj: aktivni {}, pisek: {} razitek", w.surf.active, w.sand.stamps.len());
        for k in 0..360 {
            r.step_water(&mut w.surf, &w.sand, 88.0 + k as f32 / 30.0, w.weather.wave_amp, 1.0 / 30.0, w.sky.sun_dir, w.weather.wind);
            r.step_sand(&mut w.sand, &w.surf, &w.terrain, &w.weather, sun_y, 1.0 / 30.0);
            if k % 60 == 0 {
                let _ = r.device.poll(wgpu::PollType::wait_indefinitely());
            }
        }
        if std::env::var("TERRA_SURF_DEBUG").is_ok() {
            log::info!("voda: {:?}", r.surf_stats());
        }
        let (lo, hi, m) = r.sand_gpu.debug_stats(&r.device, &r.queue);
        log::info!("pisek GPU: vyska {:.3}..{:.3} m, prumerna vlhkost {:.2}", lo, hi, m);
    }
    let near: Vec<_> = world.fauna.crabs.iter().filter(|c| c.state != fauna::CrabState::InBurrow).map(|c| ((c.pos - pos).length(), c.pos)).collect();
    if let Some(n) = near.iter().min_by(|a, b| a.0.partial_cmp(&b.0).unwrap()) {
        log::info!("nejblizsi krab {:.1} m: {:?}", n.0, n.1);
    }
    if let Some(c) = world.fauna.crabs.iter().filter(|c| c.stamped).min_by(|a, b| (a.burrow - pos).length().partial_cmp(&(b.burrow - pos).length()).unwrap()) {
        log::info!("nejblizsi nora: {:?}", c.burrow);
    }
    let tex = r.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shot"),
        size: wgpu::Extent3d { width: args.w, height: args.h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: fmt,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = tex.create_view(&Default::default());
    let fwd = Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos());
    let cam = Camera { pos, fwd, fov_y: FOV_Y.to_radians() };
    let t0 = Instant::now();
    for i in 0..args.frames {
        world.step(1.0 / 30.0);
        let mut body = if args.body {
            // náhled těla: hráč stojí na místě kamery (oči v její výšce) uprostřed kroku
            let mut pl = Player::new(pos - Vec3::Y * 1.685, yaw);
            pl.pitch = pitch;
            pl.on_ground = true;
            pl.vel = Vec3::new(yaw.sin(), 0.0, -yaw.cos()) * 1.4;
            pl.step_phase = 1.1;
            Some(body::build(&pl, &world.terrain, None, 0.0))
        } else {
            None
        };
        let mut crabs = world.fauna.mesh(&world.terrain, pos);
        crabs.append(&world.birds.mesh(pos, world.sky.sun_dir.y < -0.05));
        if !crabs.idx.is_empty() {
            body.get_or_insert_with(Default::default).append(&crabs);
        }
        {
            let w = &mut world;
            w.surf.step(&w.terrain, pos);
            r.step_water(&mut w.surf, &w.sand, 100.0 + i as f32 / 30.0, w.weather.wave_amp, 1.0 / 30.0, w.sky.sun_dir, w.weather.wind);
            let sun_y = w.sky.sun_dir.y;
            r.step_sand(&mut w.sand, &w.surf, &w.terrain, &w.weather, sun_y, 1.0 / 30.0);
        }
        r.render(&view, args.w, args.h, cam, &world, 100.0 + i as f32 / 30.0, 1.0 / 30.0, body.as_ref());
    }
    let bpr = (args.w * 4 + 255) / 256 * 256;
    let buf = r.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (bpr * args.h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = r.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(args.h) },
        },
        wgpu::Extent3d { width: args.w, height: args.h, depth_or_array_layers: 1 },
    );
    r.queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    r.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = buf.slice(..).get_mapped_range().unwrap();
    let mut img = image::RgbaImage::new(args.w, args.h);
    for y in 0..args.h {
        let row = &data[(y * bpr) as usize..(y * bpr + args.w * 4) as usize];
        for x in 0..args.w {
            let p = &row[(x * 4) as usize..(x * 4 + 4) as usize];
            img.put_pixel(x, y, image::Rgba([p[0], p[1], p[2], 255]));
        }
    }
    img.save(args.shot.as_ref().unwrap()).unwrap();
    println!(
        "ulozeno {} ({} snimku za {:.1} s, GPU {:.1} ms/snimek)",
        args.shot.as_ref().unwrap(),
        args.frames,
        t0.elapsed().as_secs_f32(),
        r.gpu_ms
    );
    let p = r.pass_ms;
    println!("  ocean {:.1} | obloha {:.1} | vegetace {:.1} | scena {:.1} | TAA {:.1} | vystup {:.1} ms", p[0], p[1], p[5], p[2], p[3], p[4]);
}

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
}

struct App {
    world: World,
    player: Player,
    input: Input,
    keys: std::collections::HashSet<KeyCode>,
    gfx: Option<Gfx>,
    last: Instant,
    acc: f32,
    time_s: f32,
    fps_t: f32,
    fps_n: u32,
    grabbed: bool,
    fast_time: bool,
    /// dynamické rozlišení řízené časem GPU (cíl: snímek pod 15 ms)
    auto_res: bool,
    max_scale: f32,
    log_t: f32,
    /// procedurální zvuk (stream musí žít)
    audio: Option<(cpal::Stream, audio::Shared)>,
    listener: audio::Listener,
    felling: felling::Felling,
    /// hlasitost 0..1 (M ztlumit, - a = upravit)
    volume: f32,
    muted: bool,
}

impl App {
    /// zvuky událostí kácení do zvukového vlákna (směr a zpoždění podle polohy)
    fn sound_events(&mut self, ev: Vec<felling::Event>) {
        let Some((_, sh)) = &self.audio else { return };
        let eye = self.player.eye();
        let right = Vec3::new(self.player.yaw.cos(), 0.0, self.player.yaw.sin());
        if let Ok(mut p) = sh.lock() {
            for e in ev {
                let (kind, g, at) = match e {
                    felling::Event::Chop(g, at) => (0u8, 0.35 + 0.5 * g, at),
                    felling::Event::Crack(at) => (1u8, 0.8, at),
                    felling::Event::Thud(g, at) => (2u8, 0.4 + 0.6 * g, at),
                };
                let d = at - eye;
                let dist = d.length().max(1.0);
                p.impacts.push(audio::Impact { kind, gain: g * (3.0 / dist).min(1.0), pan: (d.normalize_or_zero().dot(right)).clamp(-1.0, 1.0), delay: dist / 343.0 });
            }
        }
    }

    /// zvuk kroku podle podložky (voda, mokrý / suchý písek, porost)
    fn step_sound(&mut self, at: Vec3, load: f32) {
        let Some((_, sh)) = &self.audio else { return };
        let y = self.world.terrain.height_at(at.x, at.z);
        let near_trunks = self.world.obstacles.trunks.iter().any(|t| (t.base.x - at.x).hypot(t.base.z - at.z) < 4.0);
        let kind = if y < 0.02 {
            5
        } else if y < 0.8 || self.world.weather.wetness > 0.5 {
            4
        } else if y > 2.5 || near_trunks {
            6
        } else {
            3
        };
        if let Ok(mut p) = sh.lock() {
            p.impacts.push(audio::Impact { kind, gain: (0.25 + 0.15 * load).min(0.7), pan: if self.player.step_phase.sin() > 0.0 { -0.15 } else { 0.15 }, delay: 0.0 });
        }
    }

    fn grab(&mut self, on: bool) {
        if let Some(g) = &self.gfx {
            let ok = if on {
                g.window.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| g.window.set_cursor_grab(CursorGrabMode::Confined))
            } else {
                g.window.set_cursor_grab(CursorGrabMode::None)
            };
            if ok.is_ok() {
                g.window.set_cursor_visible(!on);
                self.grabbed = on;
            }
        }
    }

    fn key(&mut self, code: KeyCode, pressed: bool) {
        if pressed {
            self.keys.insert(code);
        } else {
            self.keys.remove(&code);
        }
        if pressed {
            match code {
                KeyCode::Escape => self.grab(false),
                KeyCode::KeyF => self.player.fly = !self.player.fly,
                KeyCode::F11 => {
                    if let Some(g) = &self.gfx {
                        let full = g.window.fullscreen().is_some();
                        g.window.set_fullscreen(if full { None } else { Some(winit::window::Fullscreen::Borderless(None)) });
                    }
                }
                KeyCode::KeyT => self.fast_time = !self.fast_time,
                KeyCode::Digit1 => self.world.weather_target = 0,
                KeyCode::Digit2 => self.world.weather_target = 1,
                KeyCode::Digit3 => self.world.weather_target = 2,
                KeyCode::Digit4 => self.world.weather_target = 3,
                KeyCode::KeyR => self.auto_res = !self.auto_res,
                KeyCode::KeyM => self.muted = !self.muted,
                KeyCode::Minus => self.volume = (self.volume - 0.05).max(0.0),
                KeyCode::Equal => self.volume = (self.volume + 0.05).min(1.0),
                KeyCode::KeyG => {
                    if let Some(g) = &mut self.gfx {
                        g.renderer.veg.enabled = !g.renderer.veg.enabled;
                    }
                }
                KeyCode::KeyV => {
                    if let Some(g) = &mut self.gfx {
                        g.renderer.debug_plants = !g.renderer.debug_plants;
                    }
                }
                KeyCode::KeyE => {
                    let (eye, fwd) = (self.player.eye(), self.player.forward());
                    self.world.stones.try_pick(eye, fwd);
                }
                KeyCode::BracketLeft | KeyCode::BracketRight => {
                    let d = if code == KeyCode::BracketLeft { -0.1 } else { 0.1 };
                    self.max_scale = (self.max_scale + d).clamp(0.3, 1.0);
                    if let Some(g) = &mut self.gfx {
                        g.renderer.internal_scale = self.max_scale;
                    }
                }
                _ => {}
            }
        }
        let k = |c: KeyCode| self.keys.contains(&c);
        self.input.forward = (k(KeyCode::KeyW) as i32 - k(KeyCode::KeyS) as i32) as f32;
        self.input.right = (k(KeyCode::KeyD) as i32 - k(KeyCode::KeyA) as i32) as f32;
        self.input.sprint = k(KeyCode::ShiftLeft);
        self.input.jump = k(KeyCode::Space);
        self.input.up = k(KeyCode::Space);
        self.input.down = k(KeyCode::ControlLeft) || k(KeyCode::KeyC);
    }

    fn frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.1);
        self.last = now;
        self.acc += dt;
        self.time_s += dt;
        let step = 1.0 / SIM_HZ;
        self.world.time_scale = if self.fast_time { 0.5 } else { 24.0 / (48.0 * 60.0) };
        while self.acc >= step {
            let ph0 = self.player.step_phase;
            let air0 = !self.player.on_ground;
            let vy0 = self.player.vel.y;
            self.player.step(step, &self.input, &self.world.terrain, &self.world.palms, &self.world.obstacles);
            // stopy v písku: došlap levé nohy při fázi π/2, pravé při 3π/2 (shodně s body.rs)
            if !self.player.fly && self.player.on_ground {
                let ph1 = self.player.step_phase;
                let speed = Vec3::new(self.player.vel.x, 0.0, self.player.vel.z).length();
                let load = 1.0 + 0.12 * speed; // dopad při běhu zatíží chodidlo víc
                let crossed = |a: f32, b: f32, at: f32| {
                    let tau = std::f32::consts::TAU;
                    ((b - at) / tau).floor() > ((a - at) / tau).floor()
                };
                let wet = self.world.weather.wetness;
                for (left, at) in [(true, std::f32::consts::FRAC_PI_2), (false, 3.0 * std::f32::consts::FRAC_PI_2)] {
                    if crossed(ph0, ph1, at) {
                        let (p, d) = body::foot_strike(&self.player, left);
                        self.world.sand.footprint(&self.world.terrain, p, d, left, load, wet);
                        self.step_sound(p, load);
                    }
                }
                // doskok: obě chodidla, zatížení podle rychlosti dopadu
                if air0 && vy0 < -2.0 {
                    let load = 1.5 + (-vy0 - 2.0) * 0.4;
                    for left in [true, false] {
                        let mut pl = self.player.clone();
                        pl.vel = Vec3::ZERO;
                        let (p, d) = body::foot_strike(&pl, left);
                        self.world.sand.footprint(&self.world.terrain, p, d, left, load, wet);
                    }
                }
            }
            self.world.step(step);
            let (eye, fwd) = (self.player.eye(), self.player.forward());
            let impacts = self.world.stones.step(step, &self.world.terrain, eye, fwd, self.time_s);
            for (p, r, e) in impacts {
                self.world.sand.crater(&self.world.terrain, p, r, e, self.world.weather.wetness);
            }
            let fev = self.felling.step(step);
            if !fev.is_empty() {
                self.sound_events(fev);
            }
            {
                let w = &mut self.world;
                w.surf.step(&w.terrain, self.player.pos);
            }
            let ps = Vec3::new(self.player.vel.x, 0.0, self.player.vel.z).length();
            let sun_y = self.world.sky.sun_dir.y;
            self.world.fauna.step(step, &self.world.terrain, self.player.pos, ps, sun_y);
            self.world.fauna.stamp_burrows(&mut self.world.sand, &self.world.terrain, self.player.pos);
            if let Some((_, sh)) = &self.audio {
                let pos = self.player.eye();
                let right = (self.player.yaw.cos(), self.player.yaw.sin());
                // hustota korun v okolí: kmeny do 15 m
                let near = self.world.obstacles.trunks.iter().filter(|t| (t.base.x - pos.x).hypot(t.base.z - pos.z) < 15.0).count();
                let leaves = (near as f32 / 6.0).min(1.0);
                if let Ok(mut p) = sh.lock() {
                    p.master = if self.muted { 0.0 } else { self.volume };
                    let w = &self.world.weather;
                    self.listener.step(&self.world.terrain, pos, right, self.time_s, step, w.wave_amp, w.wind, leaves, &mut p);
                }
            }
            let wv = Vec3::new(self.world.weather.wind_dir.cos(), 0.0, self.world.weather.wind_dir.sin()) * self.world.weather.wind;
            self.world.birds.step(step, &self.world.terrain, wv);
            self.acc -= step;
        }
        self.world.sand.recenter(self.player.pos);
        let Some(g) = &mut self.gfx else { return };
        let frame = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => {
                g.surface.configure(&g.renderer.device, &g.config);
                return;
            }
        };
        let view = frame.texture.create_view(&Default::default());
        let cam = Camera { pos: self.player.eye(), fwd: self.player.forward(), fov_y: FOV_Y.to_radians() };
        // tělo hráče v pohledu z první osoby (ve volném letu se nekreslí)
        let mut body = if self.player.fly {
            eco::shape::PlantMesh::default()
        } else {
            let st = &self.world.stones;
            let held = st.held.map(|i| (st.list[i].pos, st.list[i].radius));
            body::build(&self.player, &self.world.terrain, held, st.charge.unwrap_or(0.0))
        };
        // živočichové se kreslí stejnou cestou jako tělo (dynamická síť ve světových souřadnicích)
        let crabs = self.world.fauna.mesh(&self.world.terrain, cam.pos);
        body.append(&crabs);
        let night = self.world.sky.sun_dir.y < -0.05;
        body.append(&self.world.birds.mesh(cam.pos, night));
        let body = if body.idx.is_empty() { None } else { Some(body) };
        {
            let w = &mut self.world;
            let sun_y = w.sky.sun_dir.y;
            g.renderer.step_water(&mut w.surf, &w.sand, self.time_s, w.weather.wave_amp, dt, w.sky.sun_dir, w.weather.wind);
            g.renderer.step_sand(&mut w.sand, &w.surf, &w.terrain, &w.weather, sun_y, dt);
        }
        for f in self.felling.falling.iter_mut() {
            if !f.done || f.bounces < 99 {
                g.renderer.veg.set_plant_rotation(&g.renderer.queue, f.plant, f.rotation(), f.pivot);
                if f.done {
                    f.bounces = 99; // ležící kmen: poslední zápis
                }
            }
        }
        g.renderer.render(&view, g.config.width, g.config.height, cam, &self.world, self.time_s, dt, body.as_ref());
        g.renderer.queue.present(frame);
        self.fps_t += dt;
        self.fps_n += 1;
        if self.fps_t > 0.5 {
            if self.auto_res && g.renderer.gpu_ms > 0.0 {
                let gpu = g.renderer.gpu_ms;
                let veg_ms = g.renderer.pass_ms[5];
                // vegetace je omezená trojúhelníky, ne pixely: když tvoří velkou část snímku,
                // nejdřív se zkrátí vzdálenosti LOD, teprve pak klesá rozlišení
                let ls = &mut g.renderer.veg.lod_scale;
                if gpu > 15.0 && veg_ms > gpu * 0.3 && *ls > 0.45 {
                    *ls = (*ls - 0.05).max(0.45);
                } else {
                    let sc = &mut g.renderer.internal_scale;
                    if gpu > 15.0 {
                        *sc = (*sc - 0.05).max(0.55); // pod ~55 % jsou hrany listů zubaté
                    } else if gpu < 11.5 && *sc < self.max_scale {
                        *sc = (*sc + 0.05).min(self.max_scale);
                    } else if gpu < 11.5 && *ls < 1.0 {
                        *ls = (*ls + 0.05).min(1.0);
                    }
                }
            }
            self.log_t += self.fps_t;
            if self.log_t > 3.0 && g.renderer.gpu_ms > 0.0 {
                let p = g.renderer.pass_ms;
                log::info!(
                    "GPU {:.2} ms | ocean {:.2} | obloha {:.2} | vegetace {:.2} ({} rostlin, {:.1} M troj., LOD {:.0} %) | scena {:.2} | TAA {:.2} | vystup {:.2} | voda {:.2} | pisek {:.2} | interni {}x{}",
                    g.renderer.gpu_ms, p[0], p[1], p[5], g.renderer.veg.stats.0, g.renderer.veg.stats.1 as f32 / 1.0e6, g.renderer.veg.lod_scale * 100.0, p[2], p[3], p[4],
                    g.renderer.water_gpu.timer.as_ref().map_or(0.0, |t| t.ms), g.renderer.sand_gpu.timer.as_ref().map_or(0.0, |t| t.ms),
                    (g.config.width as f32 * g.renderer.internal_scale) as u32,
                    (g.config.height as f32 * g.renderer.internal_scale) as u32
                );
                self.log_t = 0.0;
            }
            let s = &self.world.sky;
            let h = s.time_of_day as u32;
            let m = ((s.time_of_day - h as f32) * 60.0) as u32;
            g.window.set_title(&format!(
                "Terra F0 | {:.0} fps ({:.1} ms) | GPU {:.1} ms | {:02}:{:02} | {} | interni {:.0}%{} | {} | zabky {}",
                self.fps_n as f32 / self.fps_t,
                self.fps_t / self.fps_n as f32 * 1000.0,
                g.renderer.gpu_ms,
                h,
                m,
                Weather::name(self.world.weather_target),
                g.renderer.internal_scale * 100.0,
                if self.auto_res { " auto" } else { "" },
                if self.player.fly { "let" } else { "chuze" },
                self.world.stones.last_skips
            ));
            self.fps_t = 0.0;
            self.fps_n = 0;
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let window = Arc::new(
            el.create_window(
                Window::default_attributes()
                    .with_title("Terra F0")
                    .with_inner_size(winit::dpi::LogicalSize::new(1600, 900))
                    // okno přes celou obrazovku bez rámečku (F11 přepne do okna)
                    .with_fullscreen(Some(winit::window::Fullscreen::Borderless(None))),
            )
                .unwrap(),
        );
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(el.owned_display_handle())));
        let surface = instance.create_surface(window.clone()).unwrap();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("zadny GPU adapter");
        log::info!("GPU: {:?}", adapter.get_info());
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("terra"),
            required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
            required_limits: limits(&adapter),
            ..Default::default()
        }))
        .unwrap();
        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| f.has_srgb_suffix()).unwrap_or(caps.formats[0]);
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        // načítání trvá (růst stromů, pečení pěny, překlad shaderů): hned ukázat tmavou obrazovku
        // s titulkem, ať okno není bílé
        window.set_title("Terra – načítání… (průběh v konzoli a v terra.log)");
        if let wgpu::CurrentSurfaceTexture::Success(fr) | wgpu::CurrentSurfaceTexture::Suboptimal(fr) = surface.get_current_texture() {
            let v = fr.texture.create_view(&Default::default());
            let mut enc = device.create_command_encoder(&Default::default());
            {
                let _p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &v,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.03, b: 0.04, a: 1.0 }), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            }
            queue.submit([enc.finish()]);
            queue.present(fr);
        }
        let t0 = std::time::Instant::now();
        log::info!("nacitani: priprava GPU (rostliny, pena, shadery)...");
        let renderer = Renderer::new(device, queue, format, &self.world);
        log::info!("nacitani: hotovo za {:.1} s", t0.elapsed().as_secs_f32());
        window.set_title("Terra F0");
        self.gfx = Some(Gfx { window, surface, config, renderer });
        self.grab(true);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                if let Some(g) = &mut self.gfx {
                    g.config.width = s.width.max(1);
                    g.config.height = s.height.max(1);
                    g.surface.configure(&g.renderer.device, &g.config);
                    g.renderer.reset_history();
                }
            }
            WindowEvent::KeyboardInput { event: KeyEvent { physical_key: PhysicalKey::Code(c), state, repeat, .. }, .. } => {
                if !repeat || state == ElementState::Released {
                    self.key(c, state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseInput { state, button: winit::event::MouseButton::Left, .. } => {
                if !self.grabbed {
                    if state == ElementState::Pressed {
                        self.grab(true);
                    }
                } else if self.world.stones.held.is_some() {
                    let (eye, fwd) = (self.player.eye(), self.player.forward());
                    let aim_trunk = self.world.obstacles.trunk_hit(eye, fwd, 1.5).is_some();
                    if state == ElementState::Pressed && aim_trunk {
                        // úder kamenem do kmene (kácení) místo hodu
                        let r = self.world.stones.held.map(|i| self.world.stones.list[i].radius).unwrap_or(0.05);
                        let ev = self.felling.strike(&mut self.world.obstacles, &self.world.terrain, eye, fwd, r);
                        self.sound_events(ev);
                    } else if state == ElementState::Pressed {
                        self.world.stones.charge = Some(0.0);
                    } else if self.world.stones.charge.is_some() {
                        self.world.stones.throw(self.player.forward(), self.player.vel);
                    }
                }
            }
            WindowEvent::Focused(false) => self.keys.clear(),
            WindowEvent::RedrawRequested => {
                self.frame();
                if let Some(g) = &self.gfx {
                    g.window.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _id: winit::event::DeviceId, ev: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = ev {
            if self.grabbed {
                self.player.yaw += delta.0 as f32 * 0.0022;
                self.player.pitch = (self.player.pitch - delta.1 as f32 * 0.0022).clamp(-1.5, 1.5);
            }
        }
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(g) = &self.gfx {
            g.window.request_redraw();
        }
    }
}

fn main() {
    // Windows: přednostně Vulkan (DX12 překládá velké shadery přes FXC/DXC velmi dlouho); lze přepsat
    // proměnnou WGPU_BACKEND=dx12
    #[cfg(windows)]
    if std::env::var("WGPU_BACKEND").is_err() {
        unsafe { std::env::set_var("WGPU_BACKEND", "vulkan") };
    }
    // log do konzole i do souboru terra.log (uživatel ho může poslat při potížích)
    struct Tee(Option<std::fs::File>);
    impl std::io::Write for Tee {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            let _ = std::io::stderr().write_all(b);
            if let Some(f) = &mut self.0 {
                let _ = f.write_all(b);
            }
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            if let Some(f) = &mut self.0 {
                let _ = f.flush();
            }
            std::io::stderr().flush()
        }
    }
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,wgpu_core=warn,wgpu_hal=warn,naga=warn"))
        .target(env_logger::Target::Pipe(Box::new(Tee(std::fs::File::create("terra.log").ok()))))
        .init();
    // pád: zapsat do logu (okno se jinak jen zavře nebo zamrzne)
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("PAD: {info}");
        prev(info);
    }));
    let args = parse_args();
    if let Some(path) = &args.wav {
        let world = World::new(args.seed, args.tod, args.weather);
        let pos = args.cam.map(|c| Vec3::new(c[0], c[1], c[2])).unwrap_or(Vec3::new(-150.0, 0.0, -70.0));
        let pos = Vec3::new(pos.x, world.terrain.height_at(pos.x, pos.z).max(0.0) + 1.6, pos.z);
        let w = &world.weather;
        audio::render_wav(path, 20.0, &world.terrain, pos, w.wave_amp, w.wind, 0.5);
        return;
    }
    if args.shot.is_some() {
        headless(&args);
        return;
    }
    println!("Terra F0 - ovladani: WASD pohyb, Shift beh, Mezernik skok/plavani nahoru, C/Ctrl dolu,");
    println!("  E zvednout kamen, leve tlacitko (drzet = sila) hodit / u kmene sekat, F volny let, T zrychleny cas, 1-4 pocasi, [ ] max. interni rozliseni, R auto rozliseni, M ztlumit zvuk, -/= hlasitost, Esc uvolnit mys");
    let world = World::new(args.seed, args.tod, args.weather);
    let (pos, yaw) = spawn_point(&world);
    let el = EventLoop::new().unwrap();
    el.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        world,
        player: Player::new(pos, yaw),
        input: Input::default(),
        keys: Default::default(),
        gfx: None,
        last: Instant::now(),
        acc: 0.0,
        time_s: 0.0,
        fps_t: 0.0,
        fps_n: 0,
        grabbed: false,
        fast_time: false,
        auto_res: true,
        max_scale: 0.67,
        log_t: 0.0,
        audio: audio::start(),
        listener: audio::Listener::new(),
        felling: felling::Felling::default(),
        volume: 0.2,
        muted: false,
    };
    el.run_app(&mut app).unwrap();
}
