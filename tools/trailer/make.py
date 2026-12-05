#!/usr/bin/env python3
"""Films VeloForge's trailer, shot by shot, and puts it together.

    tools/trailer/make.py <out.mp4> [--work DIR] [--only a,b] [--scout]

Each shot is filmed by the app itself in its capture mode (`--film`, see
src/app/film.rs) under Xvfb, a frame at a time, from a made-up season of
riding (the `make_demo_data` test). Finished shots are kept in the work
folder (`--work`, else a new one in the system's temp folder), so a second
run films only what is missing: delete a shot's .mp4 to film it again.
`--scout` films each shot's first and last frame, small, into a contact
sheet, to check the framing quickly. See README.md.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass, field
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
BIN = REPO / "target" / "release" / "veloforge"
FONTS = REPO / "assets" / "fonts"
ICON = REPO / "packaging" / "icons" / "veloforge-256.png"
W, H, FPS = 1920, 1080, 30
# Seconds each shot dissolves into the next.
FADE = 0.5
URL = "github.com/hmaltawil/veloforge-1"
# Where the ride goes beside the phone.
RIDE_X, RIDE_Y, RIDE_W = 560, 90, 1300


@dataclass
class Shot:
    name: str
    secs: float
    # The ride: settings for state.json and the app's arguments.
    route: str = "valley-loop"
    time: str = "Day"
    weather: str = "Clear"
    state: dict = field(default_factory=dict)
    args: list = field(default_factory=list)
    # "world" (the 3D world alone), "ui" (a moving screen), "still" (one
    # frame of a screen, slowly zoomed), "phone" or "end".
    kind: str = "world"
    title: str = ""
    sub: str = ""


def cam(*keys):
    """`--film-cam` from keys (u, angle, dist, height, along, side, up[, fov])."""
    return ["--film-cam", ";".join(f"{k[0]}:" + ",".join(str(x) for x in k[1:]) for k in keys)]


def world(name, secs, route, *keys, time="Day", weather="Clear", km=None, extra=(), **kw):
    args = ["--demo", "--film-clean", "--film-preroll", "15", *cam(*keys), *extra]
    if km is not None:
        args += ["--film-km", str(km)]
    return Shot(name, secs, route, time, weather, args=args, **kw)


SHOTS = [
    # The worlds.
    world("valley", 5.0, "valley-loop", (0, 175, 30, 0.7, 0, 0, 1.2, 30), (1, 168, 10, 1.0, 0, 0, 1.0, 40),
          km=6.2, title="Ride somewhere beautiful", sub="Indoors, on your own trainer"),
    world("lake", 4.0, "lakeside", (0, -70, 10, 2, 0, 0, 1, 45), (1, -110, 10, 2, 0, 0, 1, 45),
          time="Evening", km=3, title="Lakeside Flats", sub="16 km along the water"),
    world("col", 4.0, "col-loop", (0, 10, 14, 7, 30, 0, 1, 50), (1, -15, 10, 5, 30, 0, 1, 50),
          km=3.4, title="Col Loop", sub="420 m of climbing in the Alps"),
    world("hairpins", 4.5, "hairpin-pass", (0, 0, 30, 20, 30, 0, 0, 50), (1, -60, 30, 20, 30, 0, 0, 50),
          km=3.13, title="Hairpin Pass", sub="Switchbacks up the mountainside"),
    world("coast", 4.0, "island-coast", (0, 60, 7, 2.0, 0, 0, 1, 45), (1, 115, 7, 2.0, 0, 0, 1, 45),
          km=4, title="Island Coast", sub="Sea air and rolling roads"),
    world("sakura", 5.0, "sakura-lake", (0, 120, 9, 1.6, 0, -8, 2, 45), (1, 80, 9, 1.4, 0, -8, 2, 45),
          km=4.16, title="Sakura Lake", sub="Cherry blossom, cedars and a pagoda"),
    # Light and weather.
    world("night", 3.5, "sakura-lake", (0, 30, 7, 2, 10, 0, 1, 50), (1, 10, 6, 1.8, 10, 0, 1, 50),
          time="Night", km=6.95, title="Day, sunset or night"),
    world("rain", 3.5, "col-loop", (0, -25, 7, 1.5, 6, 0, 1.2, 45), (1, -5, 6, 1.4, 6, 0, 1.2, 45),
          weather="Rain", km=3.5, title="Rain", sub="and fog"),
    world("fog", 3.0, "sakura-lake", (0, 150, 14, 1.2, 0, 0, 1, 35), (1, 170, 10, 1.0, 0, 0, 1, 35),
          weather="Fog", km=2.0),
    # You, and who you ride with.
    world("bike", 4.0, "valley-loop", (0, 60, 2.8, 0.9, 0.2, 0, 0.8, 40), (1, 130, 2.6, 0.8, 0.2, 0, 0.8, 40),
          km=3.0, title="Your rider, your bike", sub="An aero road bike in your colours"),
    Shot("ghost", 4.0, "col-loop",
         args=["--demo", "--ghost", "--film-gap", "-1.5", "--film-clean", "--film-preroll", "200",
               *cam((0, 115, 8, 1.5, 1, -0.5, 1, 45), (1, 80, 8, 1.5, 1.5, -0.5, 1, 45))],
         title="Race your own ghost", sub="Any earlier ride on the route"),
    Shot("pacer", 4.0, "lakeside", state={"drafting": True},
         args=["--demo", "--pacer", "--film-km", "2", "--film-gap", "5", "--film-clean",
               "--film-preroll", "30", *cam((0, -12, 9, 2.4, 3, -1, 1, 45), (1, -35, 8, 2.0, 3, -1, 1, 45))],
         title="Draft behind a pacer", sub="Tuck in and save watts"),
    # Training.
    Shot("workout", 4.5, "valley-loop", kind="ui",
         args=["--demo", "--workout", "ss-3x10", "--film-preroll", "20"],
         title="Structured workouts", sub="ERG holds the target for you"),
    Shot("dashboard", 3.5, "valley-loop", kind="ui", state={"view_3d": False},
         args=["--demo", "--workout", "ss-3x10", "--film-preroll", "20"],
         title="The dashboard", sub="Press V for the numbers alone"),
    Shot("phone", 5.5, "valley-loop", kind="phone",
         state={"remote_enabled": True, "remote_token": "trailer1", "remote_port": 8642},
         args=["--demo", "--gears", "--film-preroll", "20"],
         title="Virtual shifting", sub="from your phone or a Zwift Click"),
    Shot("home", 3.0, kind="still", args=["--film-tab", "home"],
         title="Your week at a glance"),
    Shot("builder", 3.0, kind="still", args=["--film-tab", "builder:vo2-5x3"],
         title="Build your own workouts"),
    Shot("calendar", 3.0, kind="still", args=["--film-tab", "plan"],
         title="Training plans on a calendar"),
    Shot("history", 3.0, kind="still", args=["--film-tab", "history"],
         title="Every ride in your history"),
    Shot("progress", 3.0, kind="still", args=["--film-tab", "progress:power"],
         title="Power curve, FTP and form"),
    # The end card, over the lake at sunset.
    world("end", 6.0, "lakeside", (0, -90, 12, 2, 0, 0, 1, 40), (1, -125, 30, 8, 0, 0, 1, 40),
          time="Evening", km=5),
]


def run(cmd, **kw):
    print("  $", " ".join(str(c) for c in cmd)[:240], flush=True)
    return subprocess.run([str(c) for c in cmd], check=True, **kw)


def demo_data(work):
    """The made-up season of riding the shots are filmed from."""
    demo = work / "demo"
    if not (demo / "state.json").exists():
        demo.mkdir(parents=True, exist_ok=True)
        env = dict(os.environ, VELOFORGE_DEMO_OUT=str(demo))
        run(["cargo", "test", "--release", "make_demo_data", "--", "--ignored"], cwd=REPO, env=env)
    return demo


def data_for(shot, work, demo):
    """A data folder of its own for a shot: the demo's, set for the shot."""
    data = work / "shots" / shot.name / "data"
    if data.exists():
        shutil.rmtree(data)
    data.mkdir(parents=True)
    state = json.loads((demo / "state.json").read_text())
    s = state["settings"]
    s.update(route_id=shot.route, time_of_day=shot.time, weather=shot.weather,
             ui_scale=1.25, check_updates=False, sounds=False, gfx_quality="High", resolution=0)
    s.update(shot.state)
    (data / "state.json").write_text(json.dumps(state))
    return data


def film(shot, work, demo, size, frames, fps, scale=1.25):
    """Film `frames` frames of a shot into a folder of .ppm files."""
    data = data_for(shot, work, demo)
    if scale != 1.25:
        state = json.loads((data / "state.json").read_text())
        state["settings"]["ui_scale"] = scale
        (data / "state.json").write_text(json.dumps(state))
    out = work / "shots" / shot.name / "frames"
    if out.exists():
        shutil.rmtree(out)
    w, h = size
    env = dict(os.environ, VELOFORGE_DATA=str(data), WINIT_X11_SCALE_FACTOR="1")
    cmd = ["xvfb-run", "-a", "-s", f"-screen 0 {max(w, 1920)}x{max(h, 1080)}x24", BIN, *shot.args,
           "--film", out, "--film-size", f"{w}x{h}", "--film-frames", frames, "--film-fps", fps]
    return out, subprocess.Popen([str(c) for c in cmd], env=env,
                                 stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)


def finish(proc, what):
    _, err = proc.communicate()
    if proc.returncode != 0:
        sys.exit(f"{what} failed:\n{err[-2000:]}")


def text(work, s):
    """A file holding `s`, for drawtext (no escaping needed)."""
    d = work / "text"
    d.mkdir(exist_ok=True)
    p = d / f"{abs(hash(s))}.txt"
    p.write_text(s)
    return p


def fade_alpha(t0, t1, d=0.4):
    return f"if(lt(t,{t0}),0,if(lt(t,{t0 + d}),(t-{t0})/{d},if(lt(t,{t1 - d}),1,if(lt(t,{t1}),({t1}-t)/{d},0))))"


def titles(shot, work):
    """drawtext filters for a shot's title, as a lower third (worlds) or a
    caption under the screen (screens)."""
    if not shot.title:
        return []
    t0, t1 = 0.5, shot.secs - 0.35
    a = fade_alpha(t0, t1)
    bold, medium = FONTS / "Inter-Bold.otf", FONTS / "Inter-Medium.otf"
    if shot.kind == "world":
        y = H - 210 if shot.sub else H - 170
        f = [f"drawtext=fontfile={bold}:textfile={text(work, shot.title)}:fontsize=68:fontcolor=white:"
             f"x=110:y={y}:shadowcolor=black@0.55:shadowx=0:shadowy=3:alpha='{a}'"]
        if shot.sub:
            f.append(f"drawtext=fontfile={medium}:textfile={text(work, shot.sub)}:fontsize=34:"
                     f"fontcolor=white@0.9:x=112:y={y + 88}:shadowcolor=black@0.6:shadowx=0:shadowy=2:"
                     f"alpha='{a}'")
        return f
    # Screens: a dark pill near the bottom, the title and the line under it
    # (beside the phone, under the ride).
    line = shot.title + (f"  ·  {shot.sub}" if shot.sub else "")
    x, y = "(w-text_w)/2", H - 120
    if shot.kind == "ui":
        y = H - 150
    if shot.kind == "phone":
        x, y = f"{RIDE_X}+({RIDE_W}-text_w)/2", RIDE_Y + RIDE_W * 9 // 16 + 75
    return [f"drawtext=fontfile={bold}:textfile={text(work, line)}:fontsize=44:fontcolor=white:"
            f"x={x}:y={y}:box=1:boxcolor=0x0b0d12@0.88:boxborderw=26:alpha='{a}'"]


def scrim(work):
    """A shade over the bottom left, for a world shot's title to stand on."""
    png = work / "scrim.png"
    if not png.exists():
        a = "255*0.5*pow(max(0,(Y/H-0.5)/0.5),1.5)*max(0,1-X/W*0.85)"
        run(["ffmpeg", "-loglevel", "error", "-y", "-f", "lavfi", "-i", f"color=black:s={W}x{H}",
             "-vf", f"format=rgba,geq=r=0:g=0:b=0:a='{a}'", "-frames:v", "1", png])
    return png


def encode(frames, filters, out, inputs=None):
    """Frames (or `inputs`, through a filter graph) to an H.264 clip."""
    vf = ",".join(filters) if filters else "null"
    if inputs:
        src, how = inputs, "-filter_complex"
    else:
        src, how = ["-framerate", FPS, "-i", frames / "%05d.ppm"], "-vf"
    run(["ffmpeg", "-loglevel", "error", "-y", *src, how, vf, "-r", FPS, "-c:v", "libx264",
         "-crf", "12", "-preset", "medium", "-pix_fmt", "yuv420p", out])


def shoot(shot, work, demo):
    """Film a shot and make it a clip with its titles."""
    clip = work / "clips" / f"{shot.name}.mp4"
    if clip.exists():
        print(f"{shot.name}: kept", flush=True)
        return clip
    clip.parent.mkdir(exist_ok=True)
    n = round(shot.secs * FPS)
    started = time.time()
    print(f"{shot.name}: filming {n} frames", flush=True)
    if shot.kind == "still":
        # One frame at twice the size (the same layout, sharper), zoomed in
        # slowly.
        frames, proc = film(shot, work, demo, (W * 2, H * 2), 1, FPS, scale=2.5)
        finish(proc, shot.name)
        zoom = (f"zoompan=z='1+0.055*on/{n}':x='(iw-iw/zoom)/2':y='(ih-ih/zoom)*0.35':"
                f"d={n}:s={W}x{H}:fps={FPS}")
        encode(frames, [zoom, *titles(shot, work)], clip, inputs=["-i", frames / "00000.ppm"])
    elif shot.kind == "phone":
        frames, proc = film(shot, work, demo, (W, H), n, FPS)
        phone_dir = work / "shots" / shot.name / "phone"
        url = f"http://127.0.0.1:{shot.state['remote_port']}/?k={shot.state['remote_token']}"
        presses = [f"{round(n * 0.3)}:shift_up", f"{round(n * 0.55)}:shift_up", f"{round(n * 0.75)}:shift_up"]
        node = subprocess.Popen(["node", str(HERE / "phone.js"), url, str(frames), str(phone_dir), str(n), *presses])
        finish(proc, shot.name)
        if node.wait() != 0:
            sys.exit("the phone's pictures failed")
        # The ride on the right, the phone on the left, on the app's dark.
        graph = (
            f"color=c=0x0d0f14:s={W}x{H}:r={FPS}:d={shot.secs}[bg];"
            f"[0:v]scale={RIDE_W}:-2,pad=iw+4:ih+4:2:2:color=0x2a2f3a[ride];"
            f"[1:v]scale=-2:960[ph];"
            f"[bg][ride]overlay=x={RIDE_X - 2}:y={RIDE_Y - 2}[a];[a][ph]overlay=x=40:y=(H-h)/2:shortest=1"
        )
        if t := titles(shot, work):
            graph += "," + ",".join(t)
        encode(None, [graph], clip, inputs=["-framerate", FPS, "-i", frames / "%05d.ppm",
                                            "-framerate", FPS, "-i", phone_dir / "%05d.png"])
    elif shot.kind == "end":
        raise ValueError("the end card is made by end_card()")
    else:
        frames, proc = film(shot, work, demo, (W, H), n, FPS)
        finish(proc, shot.name)
        if shot.title:
            graph = "[0:v][1:v]overlay=0:0," + ",".join(titles(shot, work))
            encode(None, [graph], clip, inputs=["-framerate", FPS, "-i", frames / "%05d.ppm",
                                                "-i", scrim(work)])
        else:
            encode(frames, [], clip)
    shutil.rmtree(work / "shots" / shot.name)
    print(f"{shot.name}: {time.time() - started:.0f} s", flush=True)
    return clip


def end_card(work, background):
    """The icon, the name, and where to get it, over the last world shot."""
    clip = work / "clips" / "end-card.mp4"
    if clip.exists():
        return clip
    secs = SHOTS[-1].secs
    bold, medium = FONTS / "Inter-Bold.otf", FONTS / "Inter-Medium.otf"
    a1, a2, a3 = (fade_alpha(t, secs + 1, 0.6) for t in (0.5, 1.1, 1.6))
    graph = (
        f"[0:v]gblur=sigma=6,eq=brightness=-0.16:saturation=0.85[bg];"
        f"[1:v]scale=200:200,format=rgba,fade=t=in:st=0.3:d=0.7:alpha=1[icon];"
        f"[bg][icon]overlay=x=(W-w)/2:y=250[a];"
        f"[a]drawtext=fontfile={bold}:textfile={text(work, 'VeloForge')}:fontsize=120:fontcolor=white:"
        f"x=(w-text_w)/2:y=490:shadowcolor=black@0.5:shadowy=4:alpha='{a1}',"
        f"drawtext=fontfile={medium}:textfile={text(work, 'Free and open source indoor cycling')}:"
        f"fontsize=44:fontcolor=white@0.92:x=(w-text_w)/2:y=650:alpha='{a2}',"
        f"drawtext=fontfile={medium}:textfile={text(work, URL)}:fontsize=40:fontcolor=0xffa25a:"
        f"x=(w-text_w)/2:y=730:alpha='{a3}',"
        f"drawtext=fontfile={medium}:textfile={text(work, 'Linux · Windows · macOS')}:fontsize=30:"
        f"fontcolor=white@0.7:x=(w-text_w)/2:y=800:alpha='{a3}'"
    )
    encode(None, [graph], clip, inputs=["-i", background, "-loop", "1", "-framerate", FPS, "-t", secs,
                                        "-i", ICON])
    return clip


def assemble(clips, out):
    """The clips one after the other, each dissolving into the next, from
    and to black."""
    inputs, graph, last = [], [], "[0:v]"
    for c in clips:
        inputs += ["-i", c[0]]
    t = clips[0][1]
    for i, (_, secs) in enumerate(clips[1:], start=1):
        offset = t - FADE
        graph.append(f"{last}[{i}:v]xfade=transition=fade:duration={FADE}:offset={offset:.3f}[x{i}]")
        last = f"[x{i}]"
        t = offset + secs
    graph.append(f"{last}fade=t=in:st=0:d=0.8,fade=t=out:st={t - 1.0:.3f}:d=1.0,format=yuv420p[out]")
    run(["ffmpeg", "-loglevel", "error", "-y", *inputs, "-filter_complex", ";".join(graph),
         "-map", "[out]", "-r", FPS, "-c:v", "libx264", "-crf", "18", "-preset", "slow",
         "-profile:v", "high", "-pix_fmt", "yuv420p", "-movflags", "+faststart", out])
    return t


def scout(shots, work, demo, out):
    """Each shot's first and last frame (the ride moving the whole shot
    between them), small, side by side, one shot to a row."""
    rows = []
    for shot in shots:
        if shot.kind in ("still", "phone"):
            continue
        frames, proc = film(shot, work, demo, (640, 360), 2, 1 / shot.secs)
        finish(proc, shot.name)
        row = work / "scout" / f"{shot.name}.png"
        row.parent.mkdir(exist_ok=True)
        run(["ffmpeg", "-loglevel", "error", "-y", "-i", frames / "00000.ppm", "-i", frames / "00001.ppm",
             "-filter_complex", f"[0][1]hstack,drawtext=fontfile={FONTS / 'Inter-Bold.otf'}:"
             f"text={shot.name}:fontsize=22:fontcolor=white:x=10:y=10:box=1:boxcolor=black@0.6", row])
        rows.append(row)
    ins = [x for r in rows for x in ("-i", r)]
    run(["ffmpeg", "-loglevel", "error", "-y", *ins, "-filter_complex", f"vstack=inputs={len(rows)}", out]
        if len(rows) > 1 else ["cp", rows[0], out])


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("out", type=Path)
    p.add_argument("--work", type=Path)
    p.add_argument("--only", help="film only these shots (names, comma separated)")
    p.add_argument("--scout", action="store_true")
    a = p.parse_args()
    for tool in ("xvfb-run", "ffmpeg", "cargo"):
        if not shutil.which(tool):
            sys.exit(f"{tool} is needed")
    work = (a.work or Path(tempfile.mkdtemp(prefix="veloforge-trailer-"))).resolve()
    work.mkdir(parents=True, exist_ok=True)
    print(f"work folder: {work}", flush=True)
    run(["cargo", "build", "--release"], cwd=REPO)
    demo = demo_data(work)
    shots = SHOTS
    if a.only:
        want = a.only.split(",")
        shots = [s for s in SHOTS if s.name in want]
    if a.scout:
        scout(shots, work, demo, a.out.resolve())
        return
    clips = []
    for shot in shots:
        clip = shoot(shot, work, demo)
        if shot is SHOTS[-1]:
            clip = end_card(work, clip)
        clips.append((clip, shot.secs))
    length = assemble(clips, a.out.resolve())
    print(f"{a.out}: {length:.1f} s", flush=True)


if __name__ == "__main__":
    main()
