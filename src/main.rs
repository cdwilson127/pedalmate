// A windowed app: don't open a console window next to it on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod activity;
mod app;
mod awake;
mod awards;
mod brand;
mod builder;
mod catalogue;
mod challenges;
mod charts;
mod crash;
#[cfg(test)]
mod demo_data;
mod devices;
mod disk;
mod earn;
mod fit;
mod gears;
mod gfx;
mod goals;
mod group;
mod hr;
mod icu;
mod migrate;
mod plan;
mod platform;
mod progress;
mod protocol;
mod remote;
mod ride;
mod route;
mod routegen;
mod scenery;
mod segment;
mod sound;
mod store;
mod strava;
mod text;
mod theme;
mod units;
mod update;
mod window;
mod workout;
mod world;
mod xp;
mod zwift;

/// Window configurations to try: (MSAA samples, depth bits). Some GL drivers
/// lack depth buffers; winit cannot create a second event loop in-process,
/// so each fallback relaunches the program. The window itself is not
/// multisampled: the 3D view smooths its edges in its own buffers, egui
/// smooths its shapes itself, and a multisampled window would cost the
/// graphics card a large buffer to fill and resolve every frame. (Only the
/// rare fallback that draws the 3D view straight into the window has
/// jagged edges without it.)
const ATTEMPTS: [(u16, u8); 2] = [(0, 24), (0, 0)];

fn run(attempt: usize) -> eframe::Result {
    let (msaa, depth) = ATTEMPTS[attempt];
    // On Linux, a Wayland window or an X11 one through XWayland (`window`).
    #[cfg(target_os = "linux")]
    let x11 = {
        let (x11, how) = window::decide(window::saved_choice(), window::session());
        let _ = window::CHOSEN.set(how.to_string());
        x11
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(brand::NAME)
            .with_app_id(brand::ID)
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([900.0, 600.0])
            .with_icon(std::sync::Arc::new(eframe::egui::IconData {
                rgba: include_bytes!("../packaging/icons/pedalmate-64.rgba").to_vec(),
                width: 64,
                height: 64,
            })),
        // The benchmark measures as fast as it can draw, not the screen's rate.
        glow_options: eframe::egui_glow::GlowConfiguration {
            vsync: !std::env::args().any(|a| a == "--bench"),
            ..Default::default()
        },
        multisampling: msaa,
        depth_buffer: depth,
        #[cfg(target_os = "linux")]
        event_loop_builder: x11.then(|| -> eframe::EventLoopBuilderHook {
            Box::new(|builder| {
                use winit::platform::x11::EventLoopBuilderExtX11;
                builder.with_x11();
            })
        }),
        ..Default::default()
    };
    eframe::run_native(
        brand::NAME,
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, depth > 0)))),
    )
}

fn main() -> eframe::Result {
    crash::install();
    let attempt: usize = std::env::var("VELOFORGE_GL")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
        .min(ATTEMPTS.len() - 1);
    // The offer to copy VeloForge's settings and rides comes once, on a normal
    // start (not a test run, and not the retry with simpler graphics).
    if attempt == 0 && !std::env::args().any(|a| a == "--demo" || a == "--bench") {
        migrate::offer_import();
    }
    match run(attempt) {
        Err(e) if attempt + 1 < ATTEMPTS.len() => {
            eprintln!("pedalmate: {e}; retrying with simpler graphics settings");
            let exe = std::env::current_exe().expect("current executable");
            let status = std::process::Command::new(exe)
                .args(std::env::args_os().skip(1))
                .env("VELOFORGE_GL", (attempt + 1).to_string())
                .status()
                .expect("relaunch");
            std::process::exit(status.code().unwrap_or(1));
        }
        Err(e) => {
            crash::log_startup_error(&e);
            Err(e)
        }
        r => r,
    }
}
