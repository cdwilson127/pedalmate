"""The trailer's score, written from the edit (edit.py): a dark opening, a
riser into the title, a driving theme under the worlds, a lighter groove
under the screens and a big finish, with hits, risers and whooshes where
the picture asks for them. Synthesised here with numpy, so it is ours to
use; `make.py --music <file>` uses another instead.

    python3 music.py out.wav
"""

import sys
import wave
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import edit as E  # noqa: E402

SR = 48000
BEAT = E.BAR / 4
RNG = np.random.default_rng(20261206)


# --- notes --------------------------------------------------------------

NAMES = {"C": 0, "C#": 1, "Db": 1, "D": 2, "D#": 3, "Eb": 3, "E": 4, "F": 5, "F#": 6, "Gb": 6,
         "G": 7, "G#": 8, "Ab": 8, "A": 9, "A#": 10, "Bb": 10, "B": 11}


def hz(note):
    """'A4' -> 440."""
    name, octave = note[:-1], int(note[-1])
    midi = 12 * (octave + 1) + NAMES[name]
    return 440.0 * 2 ** ((midi - 69) / 12)


CHORDS = {
    "Am": ["A2", "E3", "A3", "C4", "E4"],
    "F": ["F2", "C3", "F3", "A3", "C4"],
    "C": ["C3", "G3", "C4", "E4", "G4"],
    "G": ["G2", "D3", "G3", "B3", "D4"],
    "E": ["E2", "B2", "E3", "G#3", "B3"],
    "Dm": ["D3", "A3", "D4", "F4", "A4"],
    "A": ["A2", "E3", "A3", "C#4", "E4", "A4"],
}
ROOT = {"Am": "A1", "F": "F1", "C": "C2", "G": "G1", "E": "E1", "Dm": "D2", "A": "A1"}


# --- sound sources -------------------------------------------------------

_tables = {}


def saw_table(partials, tilt=0.0):
    """One cycle of a band-limited sawtooth (no aliasing), `tilt` darkening
    the upper partials."""
    key = (partials, tilt)
    if key not in _tables:
        x = np.arange(4096) / 4096
        t = np.zeros(4096)
        for k in range(1, partials + 1):
            t += np.sin(2 * np.pi * k * x) / k * k ** -tilt
        _tables[key] = t / np.abs(t).max()
    return _tables[key]


def osc(f, n, detune=0.0, phase=None, bright=9000.0, tilt=0.0, vibrato=0.0):
    """A sawtooth at `f` Hz for `n` samples."""
    f = f * 2 ** (detune / 1200)
    partials = max(1, min(60, int(bright / f)))
    table = saw_table(partials, tilt)
    t = np.arange(n) / SR
    ph = f * t + (RNG.random() if phase is None else phase)
    if vibrato:
        ph += vibrato * f * np.sin(2 * np.pi * 5.2 * t) / (2 * np.pi * 5.2)
    idx = (ph % 1.0) * 4096
    return np.interp(idx, np.arange(4097), np.append(table, table[0]))


def sine(f0, n, f1=None, curve=0.05):
    """A sine, gliding from f0 to f1 (exponentially, time constant `curve`)."""
    t = np.arange(n) / SR
    if f1 is None:
        return np.sin(2 * np.pi * f0 * t)
    f = f1 + (f0 - f1) * np.exp(-t / curve)
    return np.sin(2 * np.pi * np.cumsum(f) / SR)


def noise(n):
    return RNG.standard_normal(n)


def env(n, a=0.01, d=0.0, s=1.0, r=0.1, hold=None):
    """Attack, decay, sustain level, release; `hold` seconds before release."""
    t = np.arange(n) / SR
    total = n / SR
    hold = total - r if hold is None else hold
    e = np.where(t < a, t / max(a, 1e-6), 1.0)
    if d > 0:
        e = np.where(t >= a, s + (1 - s) * np.exp(-(t - a) / d), e)
    else:
        e = np.where(t >= a, s * np.ones_like(t) + (1 - s) * (t < a), e)
    rel = np.clip(1 - (t - hold) / max(r, 1e-6), 0, 1)
    return e * np.where(t > hold, rel, 1.0)


def decay(n, secs):
    return np.exp(-np.arange(n) / SR / secs)


def band(x, lo=20.0, hi=20000.0, slope=4):
    """Band-limit `x` with gentle edges (in the frequency domain)."""
    spec = np.fft.rfft(x)
    f = np.fft.rfftfreq(len(x), 1 / SR) + 1e-9
    g = 1 / np.sqrt(1 + (f / hi) ** (2 * slope))
    if lo > 20:
        g *= 1 / np.sqrt(1 + (lo / f) ** (2 * slope))
    return np.fft.irfft(spec * g, len(x))


def sweep_noise(n, f0, f1, width=0.6, curve=2.0):
    """Noise through a band moving from f0 to f1 Hz (a riser or whoosh),
    shaped frame by frame."""
    hop, win = 512, 2048
    x = noise(n + win)
    w = np.hanning(win)
    out = np.zeros(n + win)
    norm = np.zeros(n + win)
    freqs = np.fft.rfftfreq(win, 1 / SR) + 1e-9
    frames = (n + win - win) // hop + 1
    for i in range(frames):
        s = i * hop
        u = min(1.0, s / max(n, 1)) ** curve
        c = f0 * (f1 / f0) ** u
        g = np.exp(-0.5 * (np.log2(freqs / c) / width) ** 2)
        seg = np.fft.irfft(np.fft.rfft(x[s:s + win] * w) * g, win)
        out[s:s + win] += seg * w
        norm[s:s + win] += w * w
    return (out / np.maximum(norm, 1e-6))[:n]


# --- the mix --------------------------------------------------------------

# The mixing desk: each stem's level, in dB.
DESK = {
    "drone": 0, "strings": -5, "melody": -3, "bell": 4, "pluck": 10, "bass": 0, "kick": 1,
    "drums": 1, "snare": 9, "hats": 12, "sub": -1, "braam": 2, "impact": 5, "cymbal": 6,
    "riser": 13, "whoosh": 14,
}


class Mix:
    """Stereo stems, each with its own reverb send."""

    def __init__(self, secs):
        self.n = int(secs * SR)
        self.stems = {}

    def add(self, stem, t, x, gain=1.0, pan=0.0, verb=0.2):
        if stem not in self.stems:
            self.stems[stem] = [np.zeros((2, self.n)), np.zeros((2, self.n)), verb]
        dry, wet, _ = self.stems[stem]
        i = int(t * SR)
        if i >= self.n or i + len(x) <= 0:
            return
        x = x[max(0, -i):]
        i = max(i, 0)
        x = x[: self.n - i] * gain
        lg, rg = np.cos((pan + 1) * np.pi / 4), np.sin((pan + 1) * np.pi / 4)
        dry[0, i:i + len(x)] += x * lg * 1.414
        dry[1, i:i + len(x)] += x * rg * 1.414

    def render(self):
        out = np.zeros((2, self.n))
        ir = impulse(3.2)
        for name, (dry, _, verb) in self.stems.items():
            g = 10 ** (DESK.get(name, 0) / 20)
            out += g * dry
            if verb > 0:
                out += g * verb * reverb(dry, ir)
        return out


def impulse(secs):
    """A hall's reverberation: decaying noise, darker as it fades, a little
    different in each ear."""
    n = int(secs * SR)
    t = np.arange(n) / SR
    ir = np.zeros((2, n))
    for ch in range(2):
        x = noise(n) * np.exp(-t / (secs / 6.5))
        early = int(0.012 * SR)
        x[:early] *= np.linspace(0, 1, early)
        # Darker later: blend a low-passed copy in as it fades.
        dark = band(x, hi=2500, slope=2)
        mix = np.clip(t / secs * 2.5, 0, 1)
        ir[ch] = x * (1 - mix) + dark * mix
        ir[ch] /= np.sqrt((ir[ch] ** 2).sum())
    return ir


def reverb(dry, ir):
    n = dry.shape[1] + ir.shape[1]
    size = 1 << (n - 1).bit_length()
    out = np.zeros_like(dry)
    for ch in range(2):
        y = np.fft.irfft(np.fft.rfft(dry[ch], size) * np.fft.rfft(ir[ch], size), size)
        out[ch] = y[: dry.shape[1]]
    return out


# --- instruments ----------------------------------------------------------

def strings(m, t, secs, notes, gain=0.12, attack=0.6, release=1.2, bright=6500.0, stem="strings"):
    """A string section holding `notes`: several detuned saws a note, slow
    to swell, soft at the top."""
    n = int((secs + release) * SR)
    e = env(n, a=attack, r=release, hold=secs)
    for k, note in enumerate(notes):
        f = hz(note)
        for v in range(5):
            det = (v - 2) * 7 + RNG.uniform(-2, 2)
            x = osc(f, n, detune=det, bright=bright, tilt=0.35, vibrato=0.002) * e
            m.add(stem, t, x, gain / np.sqrt(len(notes)), pan=(v - 2) * 0.35, verb=0.35)


def bass(m, t, secs, note, gain=0.22, pulse=None, stem="bass"):
    """A low saw and sine under the chord; `pulse` (seconds) chops it into
    notes on the beat."""
    n = int((secs + 0.15) * SR)
    f = hz(note)
    x = 0.6 * osc(f, n, bright=900, tilt=0.4) + 0.8 * sine(f, n)
    if pulse:
        tt = np.arange(n) / SR
        x *= np.clip(1 - (tt % pulse) / pulse * 1.1, 0, 1) ** 0.7
    x *= env(n, a=0.01, r=0.15, hold=secs)
    m.add(stem, t, np.tanh(x * 1.3), gain, verb=0.05)


def pluck(m, t, note, gain=0.08, length=0.22, pan=0.0):
    """One short, bright-then-dark note of the ostinato."""
    n = int(length * SR)
    f = hz(note)
    bright = osc(f, n, bright=6000, phase=0.0)
    dark = osc(f, n, bright=900, phase=0.0)
    k = decay(n, 0.05)
    x = (bright * k + dark * (1 - k)) * decay(n, length / 3)
    m.add("pluck", t, x, gain, pan=pan, verb=0.25)


def bell(m, t, note, gain=0.12):
    n = int(4 * SR)
    f = hz(note)
    x = (sine(f, n) + 0.4 * sine(f * 2.76, n) * decay(n, 0.6) + 0.25 * sine(f * 5.4, n) * decay(n, 0.25))
    m.add("bell", t, x * decay(n, 1.6) * env(n, a=0.004, r=0.5), gain, verb=0.6)


def braam(m, t, chord="Am", gain=0.5, secs=3.5):
    """The trailer horn: low brassy saws opening up, then closing."""
    n = int(secs * SR)
    tt = np.arange(n) / SR
    open_ = np.clip(tt / 0.08, 0, 1) * np.exp(-tt / 1.2)
    notes = {"Am": ["A1", "E2", "A2", "E3"], "A": ["A1", "E2", "A2", "C#3", "E3"],
             "F": ["F1", "C2", "F2", "C3"]}[chord]
    for note in notes:
        f = hz(note)
        for det in (-9, 0, 8):
            dark = osc(f, n, detune=det, bright=500)
            bright = osc(f, n, detune=det, bright=4000, phase=0.0)
            x = dark * (1 - open_) + bright * open_
            x = np.tanh(2.2 * x) * env(n, a=0.02, r=1.2, hold=secs - 1.2)
            m.add("braam", t, x, gain / len(notes) / 1.5, pan=det / 12, verb=0.45)


def sub_hit(m, t, gain=0.9, secs=2.2):
    n = int(secs * SR)
    x = sine(70, n, 28, curve=0.45) * decay(n, 0.9) * env(n, a=0.003, r=0.3)
    m.add("sub", t, np.tanh(1.5 * x), gain, verb=0.0)


def impact(m, t, gain=0.5):
    """The crack of a hit: a burst of low noise with a long tail."""
    n = int(2.5 * SR)
    x = band(noise(n), lo=40, hi=1800, slope=2) * decay(n, 0.35)
    x += 0.5 * band(noise(n), lo=2500, hi=12000) * decay(n, 0.9)
    m.add("impact", t, x / np.abs(x).max(), gain, verb=0.6)


def crash(m, t, gain=0.18, secs=3.0):
    n = int(secs * SR)
    x = band(noise(n), lo=4000, hi=16000, slope=2) * decay(n, 0.9) * env(n, a=0.002, r=0.3)
    m.add("cymbal", t, x / np.abs(x).max(), gain, pan=0.2, verb=0.4)


def reverse_cymbal(m, t_end, secs=2.0, gain=0.2):
    n = int(secs * SR)
    x = band(noise(n), lo=3000, hi=14000, slope=2) * np.exp((np.arange(n) / SR - secs) / 0.5)
    x /= np.abs(x).max()
    m.add("cymbal", t_end - secs, x, gain, verb=0.3)


def riser(m, t0, t1, gain=0.22):
    """Noise sweeping up and a chord gliding up an octave, swelling into
    the hit at `t1` and stopping just before it."""
    secs = t1 - t0 - 0.03
    n = int(secs * SR)
    tt = np.arange(n) / SR
    swell = (tt / secs) ** 2.2
    x = sweep_noise(n, 250, 9000, width=0.7, curve=1.4)
    m.add("riser", t0, x / np.abs(x).max() * swell, gain, verb=0.4)
    for note in ("A3", "E4", "A4"):
        f0 = hz(note)
        ph = np.cumsum(f0 * 2 ** (tt / secs)) / SR
        y = np.interp((ph % 1) * 4096, np.arange(4097), np.append(saw_table(12, 0.8), 0))
        m.add("riser", t0, y * swell, gain * 0.25, verb=0.5)


def whoosh(m, t, gain=0.18, secs=0.7):
    n = int(secs * SR)
    up = sweep_noise(n, 300, 5000, width=0.5, curve=0.7)
    shape = np.sin(np.pi * np.arange(n) / n) ** 2
    x = up / np.abs(up).max() * shape
    half = n // 2
    m.add("whoosh", t - secs / 2, x[:half], gain, pan=-0.6, verb=0.3)
    m.add("whoosh", t - secs / 2 + half / SR, x[half:], gain, pan=0.6, verb=0.3)


def taiko(m, t, gain=0.45, pitch=1.0):
    n = int(1.2 * SR)
    body = sine(95 * pitch, n, 55 * pitch, curve=0.06) * decay(n, 0.32)
    skin = band(noise(n), lo=150, hi=900) * decay(n, 0.04)
    x = body + 0.35 * skin / np.abs(skin).max()
    m.add("drums", t, np.tanh(1.4 * x), gain, verb=0.45)


def kick(m, t, gain=0.55):
    n = int(0.5 * SR)
    x = sine(140, n, 46, curve=0.035) * decay(n, 0.22)
    click = band(noise(n), lo=2000, hi=8000) * decay(n, 0.004)
    m.add("kick", t, np.tanh(1.6 * (x + 0.15 * click / np.abs(click).max())), gain, verb=0.05)


def snare(m, t, gain=0.3):
    n = int(0.6 * SR)
    tone = sine(190, n) * decay(n, 0.07)
    rattle = band(noise(n), lo=1200, hi=9000) * decay(n, 0.16)
    x = 0.6 * tone + rattle / np.abs(rattle).max()
    m.add("snare", t, x, gain, pan=0.05, verb=0.5)


def hat(m, t, gain=0.06, pan=0.3):
    n = int(0.08 * SR)
    x = band(noise(n), lo=7000, hi=16000) * decay(n, 0.018)
    m.add("hats", t, x / (np.abs(x).max() + 1e-9), gain, pan=pan, verb=0.1)


def roll(m, t0, t1, gain=0.25):
    """A snare roll speeding up and swelling into t1."""
    t = t0
    while t < t1 - 0.02:
        u = (t - t0) / (t1 - t0)
        snare(m, t, gain * (0.25 + 0.75 * u ** 1.5))
        t += 0.125 * (1 - 0.6 * u)


# --- the score -----------------------------------------------------------

def bars(t0, chords):
    return [(t0 + i * E.BAR, c) for i, c in enumerate(chords)]


def theme_drums(m, t0, nbars, full=True):
    for b in range(nbars):
        t = t0 + b * E.BAR
        kick(m, t)
        taiko(m, t, 0.4)
        taiko(m, t + 2 * BEAT, 0.32, 1.05)
        if full:
            taiko(m, t + 2.5 * BEAT, 0.18, 1.2)
            kick(m, t + 1.5 * BEAT, 0.35)
        snare(m, t + BEAT, 0.22 if full else 0.15)
        snare(m, t + 3 * BEAT, 0.26 if full else 0.18)
        for k in range(8):
            hat(m, t + k * BEAT / 2, 0.05 if k % 2 else 0.07, pan=0.35 if k % 2 else -0.2)
        if full and b % 4 == 3:
            for k, p in enumerate((1.4, 1.25, 1.1, 0.95)):
                taiko(m, t + 3 * BEAT + k * BEAT / 4, 0.25, p)


def ostinato(m, t0, chords, step=BEAT / 4, gain=0.07):
    """Sixteenth notes walking the chord: root, fifth, octave, fifth."""
    for t, c in chords:
        notes = CHORDS[c]
        pattern = [notes[1], notes[2], notes[3], notes[2]]
        k = 0
        while k * step < E.BAR - 1e-6:
            pluck(m, t + k * step, pattern[k % 4], gain * (1.15 if k % 4 == 0 else 1.0),
                  pan=-0.3 if k % 2 else 0.3)
            k += 1


def pads(m, chords, gain=0.11, bright=6500.0):
    for t, c in chords:
        strings(m, t, E.BAR, CHORDS[c], gain=gain, attack=0.25, release=0.6, bright=bright)


def basses(m, chords, pulse=None, gain=0.2):
    for t, c in chords:
        bass(m, t, E.BAR, ROOT[c], gain=gain, pulse=pulse)


def melody(m, t0, notes, gain=0.07):
    """High strings singing over the theme: (note, beats) in turn."""
    t = t0
    for note, beats in notes:
        secs = beats * BEAT
        strings(m, t, secs * 0.95, [note], gain=gain, attack=0.12, release=0.5, bright=5000,
                stem="melody")
        t += secs


def score():
    m = Mix(E.LENGTH + 1)
    # The opening: a low drone and a cold high pad, a bell and a soft hit
    # under each line.
    drone = int(9.4 * SR)
    for note, g in (("A1", 0.09), ("E2", 0.05)):
        x = osc(hz(note), drone, bright=700, tilt=0.5) * env(drone, a=3.0, r=1.5)
        m.add("drone", 0, x, g, verb=0.3)
    strings(m, 0.0, 8.2, ["A4", "C5", "E5"], gain=0.025, attack=3.5, release=1.6, bright=6000)
    for t, note in zip(E.SOFT_HITS, ("E5", "C5", "A4")):
        bell(m, t, note, 0.1)
        taiko(m, t, 0.12, 0.8)
        sub_hit(m, t, 0.1, 1.5)
    # "Ride anyway": a heartbeat quickening into the title.
    for k, t in enumerate((9.5, 9.95, 10.35, 10.65, 10.85)):
        taiko(m, t, 0.2 + 0.06 * k, 0.9)
    riser(m, *E.RISERS[0])
    reverse_cymbal(m, 11.0, 2.5)
    # The title: a hit and a held chord, the pulse starting under it.
    pads(m, bars(11.0, ["Am", "Am", "F"]), gain=0.12)
    bass(m, 11.0, 5.0, "A1", 0.2)
    ostinato(m, 13.0, bars(13.0, ["Am", "F"])[:1] + [(15.0, "F")], gain=0.05)
    for k in range(8):
        taiko(m, 15.0 + k * BEAT / 2, 0.12 + 0.03 * k, 1.1)
    # The worlds: the theme.
    theme = bars(16.0, ["Am", "F", "C", "G", "Am", "F", "C", "E"])
    pads(m, theme, 0.11)
    basses(m, theme, pulse=BEAT / 2)
    ostinato(m, 16.0, theme)
    theme_drums(m, 16.0, 8)
    melody(m, 16.0, [("A4", 2), ("E5", 2), ("F5", 2), ("C5", 2), ("G5", 2), ("E5", 2), ("D5", 2), ("B4", 2),
                     ("A5", 2), ("E5", 2), ("F5", 2), ("A5", 2), ("G5", 2), ("E5", 2), ("G#5", 4)])
    crash(m, 16.0, 0.22)
    crash(m, 24.0, 0.16)
    # Riding together: lighter, then building into the stop.
    together = bars(32.0, ["Am", "F", "C", "G"])
    pads(m, together, 0.1)
    basses(m, together, pulse=BEAT)
    ostinato(m, 32.0, together, gain=0.06)
    theme_drums(m, 32.0, 3, full=False)
    roll(m, 38.0, 40.0)
    riser(m, *E.RISERS[1], gain=0.16)
    # "Train with purpose": a stop, a held chord, a short riser.
    strings(m, 40.0, 1.9, CHORDS["F"], gain=0.1, attack=0.05, release=0.4)
    riser(m, *E.RISERS[2], gain=0.14)
    # The screens: a lighter groove.
    groove = bars(42.0, ["Am", "F", "C", "G"] * 2 + ["Am", "F"])
    pads(m, groove, 0.09, bright=5000)
    basses(m, groove, pulse=BEAT / 2, gain=0.17)
    ostinato(m, 42.0, groove, gain=0.06)
    for b in range(10):
        t = 42.0 + b * E.BAR
        for k in range(4):
            kick(m, t + k * BEAT, 0.28 if k % 2 else 0.34)
        snare(m, t + BEAT, 0.13)
        snare(m, t + 3 * BEAT, 0.15)
        for k in range(16):
            hat(m, t + k * BEAT / 4, 0.04 if k % 4 else 0.06, pan=0.3 if k % 2 else -0.3)
    # The finale: everything, rising.
    fin = bars(62.0, ["Am", "F", "C", "E"])
    pads(m, fin, 0.13, bright=8000)
    basses(m, fin, pulse=BEAT / 4, gain=0.22)
    ostinato(m, 62.0, fin, gain=0.07)
    theme_drums(m, 62.0, 4)
    for k in range(32):
        taiko(m, 62.0 + k * BEAT / 2, 0.14 + 0.004 * k, 1.15)
    melody(m, 62.0, [("A5", 4), ("F5", 4), ("G5", 4), ("G#5", 4)], gain=0.08)
    crash(m, 62.0, 0.2)
    roll(m, 68.0, 70.0, 0.3)
    riser(m, *E.RISERS[3], gain=0.2)
    reverse_cymbal(m, 70.0, 2.0, 0.22)
    # The end: A major, big, then fading under the card.
    strings(m, 70.0, 11.0, CHORDS["A"], gain=0.15, attack=0.08, release=3.0, bright=4500)
    strings(m, 70.0, 11.0, ["A4", "C#5", "E5"], gain=0.06, attack=1.5, release=3.0, bright=6000,
            stem="melody")
    bass(m, 70.0, 11.5, "A1", 0.2)
    bell(m, 72.0, "A5", 0.12)
    bell(m, 72.0, "E5", 0.07)
    # Every hit.
    for t in E.HITS:
        big = t in (11.0, 70.0)
        braam(m, t, "A" if t >= 70 else ("F" if t == 40.0 else "Am"), 0.55 if big else 0.3,
              secs=4.0 if big else 2.0)
        sub_hit(m, t, 0.9 if big else 0.55)
        impact(m, t, 0.5 if big else 0.3)
        crash(m, t, 0.2 if big else 0.12)
    for t in E.WHOOSHES:
        whoosh(m, t)
    out = m.render()[:, : int(E.LENGTH * SR)]
    # The ending fades with the picture.
    t = np.arange(out.shape[1]) / SR
    out *= np.clip((E.LENGTH - t) / (E.LENGTH - E.FADE_OUT[0] + 0.6), 0, 1) ** 1.5
    out = master_eq(out)
    # Glue: the loudest moments (the hits) just touch a soft limit.
    out = np.tanh(out / np.percentile(np.abs(out), 99.95)) 
    return out / np.abs(out).max() * 10 ** (-1 / 20)


def master_eq(x):
    """Less rumble and mud, more presence: heard on a laptop's speakers as
    well as on headphones."""
    f = np.fft.rfftfreq(x.shape[1], 1 / SR) + 1e-9
    db = (-7 / (1 + (f / 45) ** 4)                                # rumble
          - 2.5 * np.exp(-0.5 * (np.log2(f / 300) / 0.6) ** 2)   # mud
          + 5 * np.exp(-0.5 * (np.log2(f / 3500) / 1.0) ** 2)   # presence
          + 3 / (1 + (9000 / f) ** 2))                         # air
    g = 10 ** (db / 20)
    return np.stack([np.fft.irfft(np.fft.rfft(ch) * g, x.shape[1]) for ch in x])


def write(path):
    x = score()
    pcm = (np.clip(x, -1, 1) * 32767).astype("<i2").T.copy()
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(pcm.tobytes())


if __name__ == "__main__":
    write(Path(sys.argv[1] if len(sys.argv) > 1 else "score.wav"))
