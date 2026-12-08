//! Plays the demo ride live on the computer's speakers, the way the app
//! will: a frame every 1/60 s from this thread, the sound on its own.
//!
//! cargo run --release -p pedalmate-audio --features device --example live

use std::time::{Duration, Instant};

use pedalmate_audio::{demo, device, Engine};

fn main() {
    let (out, ctl) = match device::start(|rate| Engine::new(rate, 7)) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("no sound: {e}");
            std::process::exit(1);
        }
    };
    println!("playing on {} at {} Hz", out.name, out.rate);
    let mut ride = demo::Ride::new();
    let start = Instant::now();
    let mut frames = 0u32;
    while ride.t < demo::LENGTH + 1.0 {
        ctl.send(ride.frame(1.0 / 60.0));
        frames += 1;
        let due = start + Duration::from_secs_f64(frames as f64 / 60.0);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
    }
    drop(out);
}
