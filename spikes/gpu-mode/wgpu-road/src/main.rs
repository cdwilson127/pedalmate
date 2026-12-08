//! GPU mode spike: one stretch of country road drawn straight on wgpu.
//!
//! wgpu-road                         window, riding along the road
//! wgpu-road --bench 30 --size 2560x1440 [--preset high]
//!                                   offscreen, prints frame times as JSON
//! wgpu-road --shot out.png --at 400 [--size WxH] [--wet 0.8]
//!                                   offscreen, one settled picture
//!
//! Every effect is a switch, as the app's Graphics settings would have them:
//! --off <bits> turns effects off (the F_ values in renderer.rs), --rt 1
//! turns on the three ray-traced ones (light, shadows, reflections) on a
//! card with ray queries, and in the window each key turns one on or off:
//! 1 shadows, 2 AO, 3 light shafts and mist, 4 reflections, 5 TAA,
//! 6 clouds, 7 grass, 8 trees, 9 bloom, 0 motion blur, - lens flare,
//! F1 traced light, F2 traced shadows, F3 traced reflections.
//! The window title lists what is off.
//!
//! Art: --art <dir> (default C:/dev/_scratch/gpu-spike-assets): the PNG
//! textures and glb/ models from tools/art.

mod assets;
mod renderer;
mod rt;
mod scene;
mod treegen;

use glam::Vec3;
use renderer::{Camera, Look, PARTS, Renderer, Settings};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

struct Args {
    bench: Option<f32>,
    shot: Option<PathBuf>,
    at: f32,
    size: (u32, u32),
    preset: String,
    art: PathBuf,
    look: Look,
    speed: f32,
    lane: f32,
    backend: Option<String>,
    features_off: u32,
    /// Ray-traced sky and bounce light (`--rt 1`), where the card has ray queries.
    rt: bool,
    frames: u32,
    up: f32,
    yaw: f32,
    pitch: f32,
}

fn parse() -> Args {
    let mut a = Args {
        bench: None,
        shot: None,
        at: 300.0,
        size: (2560, 1440),
        preset: "high".into(),
        art: PathBuf::from("C:/dev/_scratch/gpu-spike-assets"),
        look: Look::default(),
        speed: 9.0,
        lane: 1.6,
        backend: None,
        features_off: 0,
        rt: false,
        frames: 240,
        up: 0.0,
        yaw: 0.0,
        pitch: 0.0,
    };
    let v: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < v.len() {
        let next = |i: usize| v.get(i + 1).cloned().unwrap_or_default();
        match v[i].as_str() {
            "--bench" => a.bench = Some(next(i).parse().unwrap_or(30.0)),
            "--shot" => a.shot = Some(next(i).into()),
            "--at" => a.at = next(i).parse().unwrap(),
            "--size" => {
                let s = next(i);
                let (w, h) = s.split_once('x').expect("--size WxH");
                a.size = (w.parse().unwrap(), h.parse().unwrap());
            }
            "--preset" => a.preset = next(i),
            "--art" => a.art = next(i).into(),
            "--wet" => a.look.wetness = next(i).parse().unwrap(),
            "--sun" => a.look.sun_elev = next(i).parse().unwrap(),
            "--sun-az" => a.look.sun_az = next(i).parse().unwrap(),
            "--clouds" => a.look.clouds = next(i).parse().unwrap(),
            "--fog" => a.look.fog = next(i).parse().unwrap(),
            "--ev" => a.look.exposure_ev = next(i).parse().unwrap(),
            "--wind" => a.look.wind = next(i).parse().unwrap(),
            "--speed" => a.speed = next(i).parse().unwrap(),
            "--lane" => a.lane = next(i).parse().unwrap(),
            "--backend" => a.backend = Some(next(i)),
            "--off" => a.features_off = next(i).parse().unwrap(),
            "--rt" => a.rt = next(i) == "1",
            "--frames" => a.frames = next(i).parse().unwrap(),
            "--up" => a.up = next(i).parse().unwrap(),
            "--yaw" => a.yaw = next(i).parse().unwrap(),
            "--pitch" => a.pitch = next(i).parse().unwrap(),
            f => panic!("unknown argument {f}"),
        }
        i += 2;
    }
    a
}

struct World {
    road: scene::Road,
    land: scene::Land,
    things: Vec<scene::Thing>,
}

fn build_world() -> World {
    let t = Instant::now();
    let road = scene::Road::new();
    let land = scene::Land::new(&road);
    let mut things = scene::place_trees(&land, 1000.0);
    let trees = things.len();
    things.extend(scene::place_walls(&land, &road));
    let under = scene::place_undergrowth(&land, 1000.0);
    eprintln!("undergrowth: {} shrubs, ferns and boulders", under.len());
    things.extend(under);
    eprintln!(
        "world built in {:.2} s: road {:.0} m, {} trees, {} wall pieces",
        t.elapsed().as_secs_f32(),
        road.len(),
        trees,
        things.len() - trees
    );
    World { road, land, things }
}

fn backends(name: &Option<String>) -> wgpu::Backends {
    match name.as_deref() {
        Some("vulkan") => wgpu::Backends::VULKAN,
        Some("dx12") => wgpu::Backends::DX12,
        Some("metal") => wgpu::Backends::METAL,
        Some("gl") => wgpu::Backends::GL,
        _ => wgpu::Backends::PRIMARY,
    }
}

fn make_device(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface>,
) -> (wgpu::Adapter, wgpu::Device, wgpu::Queue, bool) {
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: surface,
        apply_limit_buckets: false,
    }))
    .expect("no graphics adapter");
    let info = adapter.get_info();
    eprintln!(
        "adapter: {} ({:?}, driver {})",
        info.name, info.backend, info.driver_info
    );
    let want = wgpu::Features::TIMESTAMP_QUERY
        | wgpu::Features::FLOAT32_FILTERABLE
        | wgpu::Features::DEPTH_CLIP_CONTROL
        | wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        | wgpu::Features::EXPERIMENTAL_RAY_QUERY;
    let features = adapter.features() & want;
    eprintln!(
        "ray queries: {}",
        if features.contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY) {
            "yes"
        } else {
            "no"
        }
    );
    let timestamps = features.contains(wgpu::Features::TIMESTAMP_QUERY);
    let mut limits = wgpu::Limits::default().using_resolution(adapter.limits());
    let al = adapter.limits();
    limits.max_storage_buffer_binding_size = al.max_storage_buffer_binding_size;
    limits.max_buffer_size = al.max_buffer_size;
    limits.max_storage_buffers_per_shader_stage = al.max_storage_buffers_per_shader_stage.min(16);
    limits.max_storage_textures_per_shader_stage = al.max_storage_textures_per_shader_stage.min(8);
    limits.max_sampled_textures_per_shader_stage = al.max_sampled_textures_per_shader_stage.min(32);
    limits.max_texture_array_layers = al.max_texture_array_layers;
    limits.max_compute_invocations_per_workgroup = 256;
    if features.contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY) {
        limits.max_blas_primitive_count = al.max_blas_primitive_count;
        limits.max_blas_geometry_count = al.max_blas_geometry_count;
        limits.max_tlas_instance_count = al.max_tlas_instance_count;
        limits.max_acceleration_structures_per_shader_stage =
            al.max_acceleration_structures_per_shader_stage;
    }
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("spike"),
        required_features: features,
        required_limits: limits,
        // Ray queries are still marked experimental in wgpu.
        experimental_features: unsafe { wgpu::ExperimentalFeatures::enabled() },
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
    }))
    .expect("device");
    device.on_uncaptured_error(Arc::new(|e| {
        eprintln!("wgpu error: {e:?}");
        std::process::exit(2);
    }));
    (adapter, device, queue, timestamps)
}

/// The camera `metres` along the road, eased so turns don't jerk.
fn camera(world: &World, s: f32, lane: f32, up: f32) -> Camera {
    let (mut eye, mut look) = scene::camera_at(&world.road, s, lane);
    look.y += up * 0.8;
    let yaw = YAW.with(|y| y.get()).to_radians();
    let d = look - eye;
    let (c, sn) = (yaw.cos(), yaw.sin());
    look = eye + Vec3::new(d.x * c + d.z * sn, d.y, -d.x * sn + d.z * c);
    // Tilt the view up (for looking at the sky).
    let pitch = PITCH.with(|p| p.get()).to_radians();
    if pitch != 0.0 {
        let d = look - eye;
        let flat = Vec3::new(d.x, 0.0, d.z).normalize() * d.length();
        look = eye + flat * pitch.cos() + Vec3::Y * d.length() * pitch.sin();
    }
    eye.y += up;
    Camera {
        eye,
        look,
        fov_y: 62f32.to_radians(),
    }
}

thread_local!(static YAW: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) });
thread_local!(static PITCH: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) });

/// What is on and off, for the window title.
fn switches(f: u32) -> String {
    use renderer::*;
    let names = [
        (F_SHADOWS, "shadows"),
        (F_AO, "AO"),
        (F_VOLUMETRIC, "shafts"),
        (F_SSR, "reflections"),
        (F_TAA, "TAA"),
        (F_CLOUDS, "clouds"),
        (F_GRASS, "grass"),
        (F_TREES, "trees"),
        (F_BLOOM, "bloom"),
        (F_MOTION_BLUR, "blur"),
        (F_FLARE, "flare"),
    ];
    let off: Vec<&str> = names
        .iter()
        .filter(|(b, _)| f & b == 0)
        .map(|(_, n)| *n)
        .collect();
    let rt: Vec<&str> = [
        (F_RT_LIGHT, "light"),
        (F_RT_SHADOWS, "shadows"),
        (F_RT_REFLECT, "reflections"),
    ]
    .iter()
    .filter(|(b, _)| f & b != 0)
    .map(|(_, n)| *n)
    .collect();
    let rt = if rt.is_empty() {
        "off".to_string()
    } else {
        rt.join("+")
    };
    let off = if off.is_empty() {
        "none".to_string()
    } else {
        off.join(", ")
    };
    format!("traced: {rt}  off: {off}")
}

fn settings_for(a: &Args) -> Settings {
    let mut s = Settings::preset(&a.preset);
    if a.rt {
        s.features |= renderer::F_RT;
    }
    s.features &= !a.features_off;
    s
}

fn offscreen(a: Args) {
    let world = build_world();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: backends(&a.backend),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let (adapter, device, queue, timestamps) = make_device(&instance, None);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut r = Renderer::new(
        &device,
        &queue,
        format,
        &a.art,
        settings_for(&a),
        a.look.clone(),
        &world.road,
        &world.land,
        &world.things,
        timestamps,
    );
    r.timestamp_period = queue.get_timestamp_period();
    let (w, h) = a.size;
    r.resize(&device, w, h);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("output"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let dt = 1.0 / 60.0;

    if let Some(path) = &a.shot {
        // Hold still so the history and the exposure settle.
        let cam = camera(&world, a.at, a.lane, a.up);
        let t = Instant::now();
        for _ in 0..a.frames {
            let idx = r.render(&device, &queue, &view, &cam, &world.road, dt);
            let _ = device.poll(wgpu::PollType::Wait {
                submission_index: Some(idx),
                timeout: None,
            });
        }
        eprintln!("{} frames in {:.2} s", a.frames, t.elapsed().as_secs_f32());
        let counts = r.count_blades(&device, &queue);
        eprintln!(
            "grass blades drawn: {}, tree instances (camera): {}",
            counts[0], counts[1]
        );
        if let Some(t) = r.last_times {
            print_times(&t);
        }
        save(&device, &queue, &target, w, h, path);
        return;
    }

    let secs = a.bench.unwrap();
    let frames = (secs * 60.0) as u32;
    let warm = 90;
    let mut sums = [0f64; PARTS.len()];
    let mut worst_gpu = 0f64;
    let mut gpu_frames: Vec<f64> = Vec::new();
    let mut prev: Option<wgpu::SubmissionIndex> = None;
    let mut cpu_ms: Vec<f64> = Vec::new();
    let mut t_start = Instant::now();
    let mut blades = 0;
    for f in 0..warm + frames {
        if f == warm {
            t_start = Instant::now();
            blades = r.count_blades(&device, &queue)[0];
        }
        let s = a.at + f as f32 * dt * a.speed;
        let cam = camera(&world, s, a.lane, a.up);
        let tc = Instant::now();
        let idx = r.render(&device, &queue, &view, &cam, &world.road, dt);
        if f >= warm {
            cpu_ms.push(tc.elapsed().as_secs_f64() * 1000.0);
        }
        // Two frames in flight.
        if let Some(p) = prev.take() {
            let _ = device.poll(wgpu::PollType::Wait {
                submission_index: Some(p),
                timeout: None,
            });
        }
        prev = Some(idx);
        if f >= warm
            && let Some(t) = r.last_times.take()
        {
            let total: f64 = t.iter().sum();
            for (s, v) in sums.iter_mut().zip(t.iter()) {
                *s += v;
            }
            worst_gpu = worst_gpu.max(total);
            gpu_frames.push(total);
        }
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let wall = t_start.elapsed().as_secs_f64();
    let n = gpu_frames.len().max(1) as f64;
    let mut sorted = gpu_frames.clone();
    sorted.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let p99 = sorted
        .get(((sorted.len() as f64) * 0.99) as usize)
        .copied()
        .unwrap_or(0.0);
    let info = adapter.get_info();
    let mut parts = String::new();
    for (i, name) in PARTS.iter().enumerate() {
        parts.push_str(&format!(
            "{}\"{}\": {:.3}",
            if i > 0 { ", " } else { "" },
            name,
            sums[i] / n
        ));
    }
    println!(
        "{{\"adapter\": \"{}\", \"backend\": \"{:?}\", \"preset\": \"{}\", \"size\": [{}, {}], \"frames\": {}, \
         \"fps_uncapped\": {:.1}, \"gpu_ms_mean\": {:.3}, \"gpu_ms_p99\": {:.3}, \"gpu_ms_worst\": {:.3}, \
         \"cpu_record_ms_mean\": {:.3}, \"grass_blades\": {}, \"parts_ms\": {{{}}}}}",
        info.name,
        info.backend,
        r.settings.name,
        w,
        h,
        frames,
        frames as f64 / wall,
        sorted.iter().sum::<f64>() / n,
        p99,
        worst_gpu,
        cpu_ms.iter().sum::<f64>() / cpu_ms.len().max(1) as f64,
        blades,
        parts
    );
}

fn print_times(t: &[f64; PARTS.len()]) {
    let total: f64 = t.iter().sum();
    let mut s = format!("GPU {total:.2} ms:");
    for (n, v) in PARTS.iter().zip(t.iter()) {
        s.push_str(&format!(" {n} {v:.2}"));
    }
    eprintln!("{s}");
}

fn save(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    w: u32,
    h: u32,
    path: &PathBuf,
) {
    let row = (w * 4).div_ceil(256) * 256;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = buf.slice(..).get_mapped_range().unwrap();
    let mut img = image::RgbaImage::new(w, h);
    for y in 0..h {
        let src = &data[(y * row) as usize..(y * row + w * 4) as usize];
        img.as_mut()[(y * w * 4) as usize..((y + 1) * w * 4) as usize].copy_from_slice(src);
    }
    for p in img.pixels_mut() {
        p[3] = 255;
    }
    if path.extension().is_some_and(|e| e == "jpg" || e == "jpeg") {
        image::DynamicImage::ImageRgba8(img)
            .to_rgb8()
            .save(path)
            .unwrap();
    } else {
        img.save(path).unwrap();
    }
    eprintln!("saved {}", path.display());
}

// ------------------------------------------------------------------ window

mod window {
    use super::*;
    use winit::application::ApplicationHandler;
    use winit::event::{ElementState, KeyEvent, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::keyboard::{KeyCode, PhysicalKey};
    use winit::window::{Window, WindowId};

    struct Gfx {
        window: Arc<Window>,
        surface: wgpu::Surface<'static>,
        device: wgpu::Device,
        queue: wgpu::Queue,
        config: wgpu::SurfaceConfiguration,
        r: Renderer,
    }

    struct App {
        args: Args,
        world: World,
        gfx: Option<Gfx>,
        s: f32,
        paused: bool,
        last: Instant,
        title_at: Instant,
        frames: u32,
        speed_mul: f32,
    }

    impl ApplicationHandler for App {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            if self.gfx.is_some() {
                return;
            }
            let window = Arc::new(
                el.create_window(
                    Window::default_attributes()
                        .with_title("wgpu road")
                        .with_inner_size(winit::dpi::PhysicalSize::new(
                            self.args.size.0,
                            self.args.size.1,
                        )),
                )
                .unwrap(),
            );
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: backends(&self.args.backend),
                ..wgpu::InstanceDescriptor::new_without_display_handle()
            });
            let surface = instance.create_surface(window.clone()).unwrap();
            let (adapter, device, queue, ts) = make_device(&instance, Some(&surface));
            let caps = surface.get_capabilities(&adapter);
            let format = caps
                .formats
                .iter()
                .copied()
                .find(|f| f.is_srgb())
                .unwrap_or(caps.formats[0]);
            let size = window.inner_size();
            let config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width: size.width.max(1),
                height: size.height.max(1),
                present_mode: if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
                    wgpu::PresentMode::Mailbox
                } else {
                    wgpu::PresentMode::Fifo
                },
                desired_maximum_frame_latency: 2,
                alpha_mode: caps.alpha_modes[0],
                view_formats: vec![],
                color_space: wgpu::SurfaceColorSpace::Auto,
            };
            surface.configure(&device, &config);
            let mut r = Renderer::new(
                &device,
                &queue,
                format,
                &self.args.art,
                settings_for(&self.args),
                self.args.look.clone(),
                &self.world.road,
                &self.world.land,
                &self.world.things,
                ts,
            );
            r.timestamp_period = queue.get_timestamp_period();
            r.resize(&device, config.width, config.height);
            self.gfx = Some(Gfx {
                window,
                surface,
                device,
                queue,
                config,
                r,
            });
            self.last = Instant::now();
        }

        fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, ev: WindowEvent) {
            let Some(g) = self.gfx.as_mut() else { return };
            match ev {
                WindowEvent::CloseRequested => el.exit(),
                WindowEvent::Resized(sz) => {
                    g.config.width = sz.width.max(1);
                    g.config.height = sz.height.max(1);
                    g.surface.configure(&g.device, &g.config);
                    g.r.resize(&g.device, g.config.width, g.config.height);
                }
                WindowEvent::KeyboardInput {
                    event:
                        KeyEvent {
                            physical_key: PhysicalKey::Code(k),
                            state: ElementState::Pressed,
                            ..
                        },
                    ..
                } => {
                    let bit = match k {
                        KeyCode::Digit1 => renderer::F_SHADOWS,
                        KeyCode::Digit2 => renderer::F_AO,
                        KeyCode::Digit3 => renderer::F_VOLUMETRIC,
                        KeyCode::Digit4 => renderer::F_SSR,
                        KeyCode::Digit5 => renderer::F_TAA,
                        KeyCode::Digit6 => renderer::F_CLOUDS,
                        KeyCode::Digit7 => renderer::F_GRASS,
                        KeyCode::Digit8 => renderer::F_TREES,
                        KeyCode::Digit9 => renderer::F_BLOOM,
                        KeyCode::Digit0 => renderer::F_MOTION_BLUR,
                        KeyCode::Minus => renderer::F_FLARE,
                        KeyCode::F1 => renderer::F_RT_LIGHT,
                        KeyCode::F2 => renderer::F_RT_SHADOWS,
                        KeyCode::F3 => renderer::F_RT_REFLECT,
                        _ => 0,
                    };
                    g.r.settings.features ^= bit;
                    match k {
                        KeyCode::Escape => el.exit(),
                        KeyCode::Space => self.paused = !self.paused,
                        KeyCode::KeyW => {
                            g.r.look.wetness = if g.r.look.wetness > 0.0 { 0.0 } else { 0.85 }
                        }
                        KeyCode::BracketLeft => {
                            g.r.look.sun_elev = (g.r.look.sun_elev - 1.0).max(-4.0)
                        }
                        KeyCode::BracketRight => {
                            g.r.look.sun_elev = (g.r.look.sun_elev + 1.0).min(80.0)
                        }
                        KeyCode::Comma => g.r.look.sun_az -= 5.0,
                        KeyCode::Period => g.r.look.sun_az += 5.0,
                        KeyCode::KeyC => g.r.look.clouds = (g.r.look.clouds + 0.15) % 1.05,
                        KeyCode::ArrowUp => self.speed_mul *= 1.5,
                        KeyCode::ArrowDown => self.speed_mul /= 1.5,
                        KeyCode::KeyR => self.s = self.args.at,
                        _ => {}
                    }
                }
                WindowEvent::RedrawRequested => {
                    let now = Instant::now();
                    let dt = (now - self.last).as_secs_f32().min(0.1);
                    self.last = now;
                    if !self.paused {
                        self.s += dt * self.args.speed * self.speed_mul;
                        if self.s > self.world.road.len() - 60.0 {
                            self.s = 30.0;
                        }
                    }
                    let frame = match g.surface.get_current_texture() {
                        wgpu::CurrentSurfaceTexture::Success(f)
                        | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                        _ => {
                            g.surface.configure(&g.device, &g.config);
                            g.window.request_redraw();
                            return;
                        }
                    };
                    let view = frame.texture.create_view(&Default::default());
                    let cam = camera(&self.world, self.s, self.args.lane, self.args.up);
                    g.r.render(
                        &g.device,
                        &g.queue,
                        &view,
                        &cam,
                        &self.world.road,
                        dt.max(1e-3),
                    );
                    g.window.pre_present_notify();
                    g.queue.present(frame);
                    self.frames += 1;
                    if self.title_at.elapsed().as_secs_f32() > 0.5 {
                        let fps = self.frames as f32 / self.title_at.elapsed().as_secs_f32();
                        let gpu = g.r.last_times.map(|t| t.iter().sum::<f64>()).unwrap_or(0.0);
                        g.window.set_title(&format!(
                            "wgpu road  {fps:.0} fps  GPU {gpu:.2} ms  {} m  [{}]  {}",
                            self.s as i32,
                            g.r.settings.name,
                            switches(g.r.settings.features)
                        ));
                        if let Some(t) = g.r.last_times {
                            print_times(&t);
                        }
                        self.title_at = Instant::now();
                        self.frames = 0;
                    }
                    g.window.request_redraw();
                }
                _ => {}
            }
        }
    }

    pub fn run(args: Args) {
        let world = build_world();
        let el = EventLoop::new().unwrap();
        let s = args.at;
        let mut app = App {
            args,
            world,
            gfx: None,
            s,
            paused: false,
            last: Instant::now(),
            title_at: Instant::now(),
            frames: 0,
            speed_mul: 1.0,
        };
        el.run_app(&mut app).unwrap();
    }
}

fn main() {
    let a = parse();
    YAW.with(|y| y.set(a.yaw));
    PITCH.with(|p| p.set(a.pitch));
    let _ = Vec3::ZERO;
    if a.bench.is_some() || a.shot.is_some() {
        offscreen(a);
    } else {
        window::run(a);
    }
}
