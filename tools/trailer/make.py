#!/usr/bin/env python3
"""Films VeloForge's trailer with the app itself and puts it together.

    tools/trailer/make.py <out.mp4> [--work DIR] [--only a,b] [--scout] [--music FILE]

Each shot (shots.py) is filmed by the app in its capture mode (`--film`,
src/app/film.rs) under Xvfb, a frame at a time, from a made-up season of
riding (the `make_demo_data` test). edit.py says what goes where; music.py
writes the score from the same edit; compose.py draws the trailer's frames
(titles, screens, grade) and they are put together with the score.
Finished shots are kept in the work folder (`--work`), so a second run films
only what is missing: delete a clip to film it again. `--scout` films each
shot's first and last frame, small, into a contact sheet. See README.md.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import shots as S  # noqa: E402

REPO = HERE.parents[1]
BIN = REPO / "target" / "release" / "veloforge"
FPS = 30


def run(cmd, **kw):
    print("  $", " ".join(str(c) for c in cmd)[:200], flush=True)
    return subprocess.run([str(c) for c in cmd], check=True, **kw)


def demo_data(work):
    """The made-up season of riding the shots are filmed from."""
    demo = work / "demo"
    if not (demo / "state.json").exists():
        demo.mkdir(parents=True, exist_ok=True)
        env = dict(os.environ, VELOFORGE_DEMO_OUT=str(demo))
        run(["cargo", "test", "--release", "make_demo_data", "--", "--ignored"], cwd=REPO, env=env)
    return demo


# Film on the screen and graphics card in use (`--display`) rather than in a
# virtual screen drawn in software.
DISPLAY = False


def film(shot, work, demo, size, frames, fps, scale=1.25):
    """Start the app filming `frames` frames of a shot into .ppm files."""
    data = work / "shots" / shot.name / "data"
    shutil.rmtree(data, ignore_errors=True)
    data.mkdir(parents=True)
    state = json.loads((demo / "state.json").read_text())
    s = state["settings"]
    s.update(route_id=shot.route, time_of_day=shot.time, weather=shot.weather, ui_scale=scale,
             check_updates=False, sounds=False, gfx_quality="High", resolution=0)
    s.update(shot.state)
    (data / "state.json").write_text(json.dumps(state))
    out = work / "shots" / shot.name / "frames"
    shutil.rmtree(out, ignore_errors=True)
    w, h = size
    env = dict(os.environ, VELOFORGE_DATA=str(data), WINIT_X11_SCALE_FACTOR="1")
    cmd = [BIN, *shot.args, "--film", out, "--film-size", f"{w}x{h}", "--film-frames", frames,
           "--film-fps", fps]
    if DISPLAY:
        # Through X (XWayland on a Wayland desktop) at scale 1, so the
        # window has exactly the pixels asked for.
        env.pop("WAYLAND_DISPLAY", None)
    else:
        cmd = ["xvfb-run", "-a", "-s", f"-screen 0 {max(w, 1920)}x{max(h, 1080)}x24", *cmd]
    proc = subprocess.Popen([str(c) for c in cmd], env=env, stdout=subprocess.DEVNULL,
                            stderr=subprocess.PIPE, text=True)
    return out, proc


def finish(proc, what):
    _, err = proc.communicate()
    if proc.returncode != 0:
        sys.exit(f"{what} failed:\n{err[-2000:]}")


def encode(frames, out, blur):
    """Frames to a clip at 30 frames a second, each blended from `blur`
    frames drawn (motion blur)."""
    vf = "null"
    if blur > 1:
        vf = f"tmix=frames={blur},select='eq(mod(n,{blur}),{blur - 1})',setpts=N/({FPS}*TB)"
    run(["ffmpeg", "-loglevel", "error", "-y", "-framerate", FPS * blur, "-i", frames / "%05d.ppm",
         "-vf", vf, "-r", FPS, "-c:v", "libx264", "-crf", "10", "-preset", "medium",
         "-pix_fmt", "yuv444p", out])


def shoot(shot, work, demo):
    """Film a shot: a clip (clips/<name>.mp4), a sharp still
    (stills/<name>.png), and for the phone the phone's pictures too."""
    clips, stills = work / "clips", work / "stills"
    clips.mkdir(exist_ok=True)
    stills.mkdir(exist_ok=True)
    done = stills / f"{shot.name}.png" if shot.kind == "still" else clips / f"{shot.name}.mp4"
    if done.exists():
        return
    started = time.time()
    n = round(shot.secs * FPS)
    print(f"{shot.name}: filming {n} frames x {shot.blur}", flush=True)
    if shot.kind == "still":
        # Shown at most 1400 pixels wide: 1080p is sharp enough, and fits
        # on a laptop's screen too (`--display`).
        frames, proc = film(shot, work, demo, S.FULL, 1, FPS)
        finish(proc, shot.name)
        run(["ffmpeg", "-loglevel", "error", "-y", "-i", frames / "00000.ppm", done])
    elif shot.kind == "phone":
        frames, proc = film(shot, work, demo, S.FULL, n, FPS)
        phone = work / "phone"
        shutil.rmtree(phone, ignore_errors=True)
        url = f"http://127.0.0.1:{shot.state['remote_port']}/?k={shot.state['remote_token']}"
        presses = [f"{round(n * f)}:shift_up" for f in (0.25, 0.5, 0.72)]
        node = subprocess.Popen([str(c) for c in ("node", HERE / "phone.js", url, frames, phone, n, *presses)])
        finish(proc, shot.name)
        if node.wait() != 0:
            sys.exit("the phone's pictures failed")
        encode(frames, done, 1)
    else:
        # The world alone at the interface's own size: a larger interface
        # would make the window larger than the frame asked for.
        world = shot.kind == "world"
        size = S.WIDE if world else S.FULL
        frames, proc = film(shot, work, demo, size, n * shot.blur, FPS * shot.blur,
                            scale=1.0 if world else 1.25)
        finish(proc, shot.name)
        encode(frames, done, shot.blur)
    shutil.rmtree(work / "shots" / shot.name)
    print(f"{shot.name}: {time.time() - started:.0f} s", flush=True)


def scout(shots, work, demo, out):
    """Each world shot's first and last frame, small, a row each."""
    rows = []
    for shot in shots:
        if shot.kind != "world":
            continue
        frames, proc = film(shot, work, demo, (640, 268), 2, 1 / shot.secs, scale=1.0)
        finish(proc, shot.name)
        row = work / "scout" / f"{shot.name}.png"
        row.parent.mkdir(exist_ok=True)
        run(["ffmpeg", "-loglevel", "error", "-y", "-i", frames / "00000.ppm", "-i", frames / "00001.ppm",
             "-filter_complex", f"[0][1]hstack,drawtext=fontfile={REPO / 'assets/fonts/Inter-Bold.otf'}:"
             f"text={shot.name}:fontsize=18:fontcolor=white:x=8:y=8:box=1:boxcolor=black@0.6", row])
        rows.append(row)
    if len(rows) == 1:
        shutil.copy(rows[0], out)
    else:
        ins = [x for r in rows for x in ("-i", r)]
        run(["ffmpeg", "-loglevel", "error", "-y", *ins, "-filter_complex",
             f"vstack=inputs={len(rows)}", out])


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("out", type=Path)
    p.add_argument("--work", type=Path)
    p.add_argument("--only", help="film only these shots (names, comma separated)")
    p.add_argument("--scout", action="store_true")
    p.add_argument("--film-only", action="store_true", help="film the shots and stop")
    p.add_argument("--music", type=Path, help="a music file to use instead of the score")
    p.add_argument("--display", action="store_true",
                   help="film on this screen with its graphics card (much faster) instead of Xvfb")
    a = p.parse_args()
    global DISPLAY
    DISPLAY = a.display
    for tool in (("ffmpeg", "cargo") if a.display else ("xvfb-run", "ffmpeg", "cargo")):
        if not shutil.which(tool):
            sys.exit(f"{tool} is needed")
    work = (a.work or Path(tempfile.mkdtemp(prefix="veloforge-trailer-"))).resolve()
    work.mkdir(parents=True, exist_ok=True)
    print(f"work folder: {work}", flush=True)
    run(["cargo", "build", "--release"], cwd=REPO)
    demo = demo_data(work)
    shots = S.SHOTS
    if a.only:
        want = a.only.split(",")
        shots = [s for s in shots if s.name in want]
    if a.scout:
        scout(shots, work, demo, a.out.resolve())
        return
    for shot in shots:
        shoot(shot, work, demo)
    if a.film_only or a.only:
        return
    import compose
    import music
    score = a.music or work / "score.wav"
    if not a.music:
        music.write(score)
    compose.render(work, a.out.resolve(), score)


if __name__ == "__main__":
    main()
