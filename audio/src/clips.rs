//! Recorded sounds: the animals and people that can't be made convincingly
//! from scratch. Each is a short CC0 or public-domain recording (see
//! `assets/MANIFEST.md` for where each came from), built into the program
//! as Ogg Vorbis and decoded once when the sound starts.

use std::io::Cursor;

use crate::dsp::Rng;

/// The kinds of recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clip {
    Cow,
    Sheep,
    Gull,
    Rooster,
    Hens,
    /// People at a café: half a minute that loops.
    Cafe,
    /// Frogs calling at night.
    Frogs,
    /// Toucans calling in the rainforest.
    Tropical,
    /// The rainforest all about: a minute that loops, its first recording
    /// for the left ear and its second for the right.
    Rainforest,
}

impl Clip {
    pub const ALL: [Clip; 9] = [
        Clip::Cow,
        Clip::Sheep,
        Clip::Gull,
        Clip::Rooster,
        Clip::Hens,
        Clip::Cafe,
        Clip::Frogs,
        Clip::Tropical,
        Clip::Rainforest,
    ];
}

/// The recordings built into the program, in the order they are added.
const BUILTIN: &[(Clip, &[u8])] = &[
    (Clip::Cow, include_bytes!("../assets/cow-1.ogg")),
    (Clip::Cow, include_bytes!("../assets/cow-2.ogg")),
    (Clip::Sheep, include_bytes!("../assets/sheep-1.ogg")),
    (Clip::Sheep, include_bytes!("../assets/sheep-2.ogg")),
    (Clip::Sheep, include_bytes!("../assets/sheep-3.ogg")),
    (Clip::Sheep, include_bytes!("../assets/sheep-4.ogg")),
    (Clip::Sheep, include_bytes!("../assets/sheep-5.ogg")),
    (Clip::Sheep, include_bytes!("../assets/sheep-6.ogg")),
    (Clip::Sheep, include_bytes!("../assets/sheep-7.ogg")),
    (Clip::Sheep, include_bytes!("../assets/sheep-8.ogg")),
    (Clip::Gull, include_bytes!("../assets/gull-1.ogg")),
    (Clip::Gull, include_bytes!("../assets/gull-2.ogg")),
    (Clip::Gull, include_bytes!("../assets/gull-3.ogg")),
    (Clip::Gull, include_bytes!("../assets/gull-4.ogg")),
    (Clip::Gull, include_bytes!("../assets/gull-5.ogg")),
    (Clip::Gull, include_bytes!("../assets/gull-6.ogg")),
    (Clip::Rooster, include_bytes!("../assets/rooster-1.ogg")),
    (Clip::Hens, include_bytes!("../assets/hens-1.ogg")),
    (Clip::Hens, include_bytes!("../assets/hens-2.ogg")),
    (Clip::Cafe, include_bytes!("../assets/cafe-1.ogg")),
    (Clip::Frogs, include_bytes!("../assets/frogs-1.ogg")),
    (Clip::Tropical, include_bytes!("../assets/tropical-1.ogg")),
    (Clip::Tropical, include_bytes!("../assets/tropical-2.ogg")),
    (Clip::Tropical, include_bytes!("../assets/tropical-3.ogg")),
    (Clip::Tropical, include_bytes!("../assets/tropical-4.ogg")),
    (
        Clip::Rainforest,
        include_bytes!("../assets/rainforest-l.ogg"),
    ),
    (
        Clip::Rainforest,
        include_bytes!("../assets/rainforest-r.ogg"),
    ),
];

/// One decoded recording: mono 16-bit samples at their own rate (half the
/// memory of floats, and all a recording holds).
#[derive(Debug, Clone)]
pub struct Sound {
    pub data: Vec<i16>,
    pub rate: f32,
}

impl Sound {
    /// Decodes an Ogg Vorbis recording, mixing any channels to one.
    pub fn vorbis(bytes: &[u8]) -> Result<Sound, String> {
        let mut r = lewton::inside_ogg::OggStreamReader::new(Cursor::new(bytes))
            .map_err(|e| e.to_string())?;
        let rate = r.ident_hdr.audio_sample_rate as f32;
        let ch = usize::from(r.ident_hdr.audio_channels).max(1);
        let mut data = Vec::new();
        while let Some(p) = r.read_dec_packet_itl().map_err(|e| e.to_string())? {
            if ch == 1 {
                data.extend_from_slice(&p);
            } else {
                data.extend(
                    p.chunks_exact(ch)
                        .map(|c| (c.iter().map(|&x| i32::from(x)).sum::<i32>() / ch as i32) as i16),
                );
            }
        }
        Ok(Sound { data, rate })
    }
}

/// Every recording, decoded.
#[derive(Debug, Default)]
pub struct Bank {
    sets: Vec<Vec<Sound>>,
}

impl Bank {
    /// No recordings: the world plays only what it makes itself.
    pub fn empty() -> Bank {
        Bank {
            sets: vec![Vec::new(); Clip::ALL.len()],
        }
    }

    /// Every recording built into the program, decoded: about 0.15 s of
    /// work in a release build and 18 MB held, so do it once, off the
    /// sound's own thread, and share the bank.
    pub fn builtin() -> Bank {
        let mut bank = Bank::empty();
        for (kind, bytes) in BUILTIN {
            // They are checked by a test; one that won't decode is left out.
            if let Ok(s) = Sound::vorbis(bytes) {
                bank.add(*kind, s);
            }
        }
        bank
    }

    /// Adds a recording of a kind.
    pub fn add(&mut self, kind: Clip, sound: Sound) {
        if self.sets.len() < Clip::ALL.len() {
            self.sets.resize(Clip::ALL.len(), Vec::new());
        }
        self.sets[kind as usize].push(sound);
    }

    pub fn count(&self, kind: Clip) -> usize {
        self.sets.get(kind as usize).map_or(0, |s| s.len())
    }

    /// A random recording of a kind, if there is one.
    pub fn pick(&self, kind: Clip, rng: &mut Rng) -> Option<usize> {
        let n = self.count(kind);
        (n > 0).then(|| rng.pick(n))
    }

    pub fn get(&self, kind: Clip, i: usize) -> &Sound {
        &self.sets[kind as usize][i]
    }
}

/// Plays one recording, at any speed (for Doppler and a little variety),
/// with short fades at both ends so it never clicks.
#[derive(Debug, Clone, Copy)]
pub struct Play {
    pub kind: Clip,
    pub index: usize,
    pub pos: f32,
    /// Plays its samples this much faster than the output's rate.
    pub step: f32,
    /// Loops (with a crossfade), for a café's murmur.
    pub looped: bool,
}

const UNIT: f32 = 1.0 / 32768.0;

impl Play {
    pub fn new(kind: Clip, index: usize, bank: &Bank, out_rate: f32, pitch: f32) -> Play {
        let s = bank.get(kind, index);
        Play {
            kind,
            index,
            pos: 0.0,
            step: s.rate / out_rate * pitch,
            looped: false,
        }
    }

    pub fn done(&self, bank: &Bank) -> bool {
        !self.looped && self.pos as usize + 2 >= bank.get(self.kind, self.index).data.len()
    }

    /// One sample, `doppler` times faster than its own pitch.
    #[inline]
    pub fn tick(&mut self, bank: &Bank, doppler: f32) -> f32 {
        let d = &bank.get(self.kind, self.index).data;
        let len = d.len();
        if len < 4 {
            return 0.0;
        }
        let fade = (len / 8).clamp(2, 2400) as f32;
        if self.looped && self.pos >= (len - 1) as f32 {
            // The blend has already carried us `fade` samples into the
            // start: carry on from there.
            self.pos -= (len - 1) as f32 - fade;
        }
        let i = self.pos as usize;
        if i + 1 >= len {
            return 0.0;
        }
        let frac = self.pos - i as f32;
        let (a, b) = (f32::from(d[i]), f32::from(d[i + 1]));
        let mut s = (a + (b - a) * frac) * UNIT;
        let end = len as f32 - 1.0 - self.pos;
        if self.looped {
            // The end fades out while the start, already playing in, fades
            // up: blend the two over the last `fade` samples.
            if end < fade {
                let x = end / fade;
                let j = (fade - end) as usize;
                let head = f32::from(d[j.min(len - 1)]) * UNIT;
                s = s * x.sqrt() + head * (1.0 - x).sqrt();
            }
        } else {
            let g = (self.pos / 64.0).min(1.0) * (end / 256.0).min(1.0);
            s *= g;
        }
        self.pos += self.step * doppler;
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plays_to_the_end_without_clicks() {
        let mut bank = Bank::empty();
        bank.add(
            Clip::Cow,
            Sound {
                data: vec![16384; 4800],
                rate: 48_000.0,
            },
        );
        let mut p = Play::new(Clip::Cow, 0, &bank, 48_000.0, 1.0);
        let mut last = 0.0f32;
        let mut n = 0;
        while !p.done(&bank) {
            let s = p.tick(&bank, 1.0);
            assert!((s - last).abs() < 0.01, "jump at {n}");
            last = s;
            n += 1;
        }
        assert!(n > 4700 && last.abs() < 0.01);
    }

    #[test]
    fn a_loop_wraps_smoothly() {
        let mut bank = Bank::empty();
        // A slow ramp: any seam would show as a jump.
        let data: Vec<i16> = (0..9600)
            .map(|i| ((i as f32 / 9600.0 * std::f32::consts::TAU).sin() * 16384.0) as i16)
            .collect();
        bank.add(
            Clip::Cafe,
            Sound {
                data,
                rate: 48_000.0,
            },
        );
        let mut p = Play::new(Clip::Cafe, 0, &bank, 48_000.0, 1.0);
        p.looped = true;
        let mut last = p.tick(&bank, 1.0);
        for _ in 0..30_000 {
            let s = p.tick(&bank, 1.0);
            assert!((s - last).abs() < 0.02);
            last = s;
        }
    }

    #[test]
    fn every_built_in_recording_decodes() {
        for (i, (kind, bytes)) in BUILTIN.iter().enumerate() {
            let s =
                Sound::vorbis(bytes).unwrap_or_else(|e| panic!("recording {i} ({kind:?}): {e}"));
            let secs = s.data.len() as f32 / s.rate;
            assert!(
                (22_000.0..=48_000.0).contains(&s.rate),
                "{i}: {} Hz",
                s.rate
            );
            assert!((0.3..=61.0).contains(&secs), "{i}: {secs} s");
            let peak = s.data.iter().map(|x| x.unsigned_abs()).max().unwrap_or(0);
            // Normalised when cut: neither silent nor clipped.
            assert!((8_000..=32_767).contains(&peak), "{i}: peak {peak}");
        }
        let bank = Bank::builtin();
        for kind in Clip::ALL {
            assert!(bank.count(kind) > 0, "{kind:?}");
        }
        assert_eq!(bank.count(Clip::Rainforest), 2);
    }
}
