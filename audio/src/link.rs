//! Handing frames from the app's thread to the sound's. The sound thread
//! never waits: if the app is busy handing over a frame, it plays on with
//! the last one and picks the new one up next block. Spent frames go back
//! to the app to be dropped (or refilled) there, so the sound thread never
//! frees memory.

use std::sync::{Arc, Mutex};

use crate::{Engine, Frame, Layers, Levels};

#[derive(Default)]
struct Shared {
    frame: Mutex<Option<Frame>>,
    levels: Mutex<Option<Levels>>,
    layers: Mutex<Option<Layers>>,
    spent: Mutex<Vec<Frame>>,
}

/// The app's end: send frames and settings.
#[derive(Clone)]
pub struct Controller {
    shared: Arc<Shared>,
}

/// The sound thread's end: renders with the latest frame.
pub struct Player {
    shared: Arc<Shared>,
    engine: Engine,
}

/// Splits an engine into the app's end and the sound thread's end.
pub fn link(engine: Engine) -> (Controller, Player) {
    let shared = Arc::new(Shared {
        spent: Mutex::new(Vec::with_capacity(4)),
        ..Shared::default()
    });
    (
        Controller {
            shared: shared.clone(),
        },
        Player { shared, engine },
    )
}

impl Controller {
    /// The latest frame. A frame not yet played is replaced (and dropped
    /// here).
    pub fn send(&self, frame: Frame) {
        let old = match self.shared.frame.lock() {
            Ok(mut slot) => slot.replace(frame),
            Err(_) => None,
        };
        drop(old);
        // Drop what the sound thread has finished with.
        if let Ok(mut spent) = self.shared.spent.try_lock() {
            spent.clear();
        }
    }

    /// A finished frame to fill again (its lists keep their room), or a
    /// new one.
    pub fn recycled(&self) -> Frame {
        self.shared
            .spent
            .try_lock()
            .ok()
            .and_then(|mut s| s.pop())
            .unwrap_or_default()
    }

    pub fn set_levels(&self, levels: Levels) {
        if let Ok(mut l) = self.shared.levels.lock() {
            *l = Some(levels);
        }
    }

    pub fn set_layers(&self, layers: Layers) {
        if let Ok(mut l) = self.shared.layers.lock() {
            *l = Some(layers);
        }
    }
}

impl Player {
    /// Fills interleaved stereo with the latest frame and settings.
    pub fn render(&mut self, out: &mut [f32]) {
        let new = self.shared.frame.try_lock().ok().and_then(|mut s| s.take());
        if let Some(frame) = new {
            let old = self.engine.set(frame);
            if let Ok(mut spent) = self.shared.spent.try_lock() {
                if spent.len() < spent.capacity() {
                    spent.push(old);
                }
            }
        }
        if let Some(l) = self
            .shared
            .levels
            .try_lock()
            .ok()
            .and_then(|mut s| s.take())
        {
            self.engine.set_levels(l);
        }
        if let Some(l) = self
            .shared
            .layers
            .try_lock()
            .ok()
            .and_then(|mut s| s.take())
        {
            self.engine.set_layers(l);
        }
        self.engine.render(out);
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Bank;

    #[test]
    fn frames_cross_threads() {
        let e = Engine::with_bank(48_000, 1, Arc::new(Bank::empty()));
        let (ctl, mut player) = link(e);
        let t = std::thread::spawn(move || {
            let mut buf = vec![0.0f32; 512];
            for _ in 0..400 {
                player.render(&mut buf);
            }
            player.engine().frame().speed
        });
        for i in 0..200 {
            let mut f = ctl.recycled();
            f.speed = i as f32 * 0.05;
            ctl.send(f);
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
        let speed = t.join().unwrap();
        assert!(speed > 0.0);
    }
}
