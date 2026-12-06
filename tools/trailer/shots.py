"""The trailer's shots: what the app films for each (route, light, weather,
the camera's move) and how long. `edit.py` puts them in order."""

from dataclasses import dataclass, field

# The 3D world is filmed in cinema's wide frame (2.39:1), with bars above
# and below in the trailer; screens are filmed whole.
WIDE = (1920, 804)
FULL = (1920, 1080)


@dataclass
class Shot:
    name: str
    secs: float
    route: str = "valley-loop"
    time: str = "Day"
    weather: str = "Clear"
    # The app's arguments and the settings it starts with.
    args: list = field(default_factory=list)
    state: dict = field(default_factory=dict)
    # "world" (the 3D world alone), "ui" (a screen, moving), "still" (a
    # screen, one sharp frame) or "phone" (the ride and the phone remote).
    kind: str = "world"
    # Frames drawn for each frame of the film and blended into it: motion
    # blur, as a camera's shutter makes it.
    blur: int = 3


def cam(*keys):
    """`--film-cam` from keys (u, angle, dist, height, along, side, up, fov)."""
    return ["--film-cam", ";".join(f"{k[0]}:" + ",".join(str(x) for x in k[1:]) for k in keys)]


def world(name, secs, route, *keys, time="Day", weather="Clear", km=None, watts=260,
          preroll=15, extra=(), state=None):
    args = ["--demo", "--film-clean", "--film-preroll", str(preroll), "--film-watts", str(watts),
            *cam(*keys), *extra]
    if km is not None:
        args += ["--film-km", str(km)]
    return Shot(name, secs, route, time, weather, args=args, state=state or {})


SHOTS = [
    # Act one: the weather that keeps you in.
    world("night", 4.2, "sakura-lake", (0, 30, 8, 2.2, 10, 0, 1, 42), (1, 12, 5.5, 1.7, 10, 0, 1, 42),
          time="Night", km=6.93, watts=210),
    world("rain", 3.6, "col-loop", (0, 165, 11, 1.0, 0, 0, 1.0, 30), (1, 150, 6.5, 0.8, 0, 0, 1.0, 34),
          weather="Rain", km=3.5, watts=260),
    world("fog", 3.2, "sakura-lake", (0, 100, 9, 1.2, 0, 0, 1, 34), (1, 75, 9, 1.2, 0, 0, 1, 34),
          weather="Fog", km=2.0, watts=220),
    # The title, over the lake at sunset.
    world("hero", 5.8, "lakeside", (0, -40, 6, 0.8, 2, 0, 1.0, 40), (0.5, -80, 11, 2.2, 0, 0, 1, 40),
          (1, -100, 13, 3.2, 0, 0, 1, 40), time="Evening", km=3, watts=280),
    # The worlds, two seconds each.
    world("hairpins", 2.3, "hairpin-pass", (0, 0, 30, 20, 30, 0, 0, 45), (1, -45, 30, 20, 30, 0, 0, 45),
          km=3.10, watts=300),
    world("col", 2.3, "col-loop", (0, 150, 14, 0.9, 0, 0, 1.0, 24), (1, 132, 11, 0.9, 0, 0, 1.0, 24),
          km=2.84, watts=380),
    world("coast", 2.3, "island-coast", (0, 70, 5.5, 0.6, 0, 0, 1.0, 38), (1, 105, 5.5, 0.6, 0, 0, 1.0, 38),
          km=4, watts=300),
    world("sakura", 2.3, "sakura-lake", (0, 100, 9, 1.5, 0, -8, 2, 40), (1, 78, 9, 1.4, 0, -8, 2, 40),
          km=4.19, watts=240),
    world("sprint", 2.3, "valley-loop", (0, 175, 9, 1.1, 0, 0, 0.9, 30), (1, 160, 6, 0.8, 0, 0, 0.9, 32),
          km=6.0, watts=520),
    world("bike", 2.3, "valley-loop", (0, 60, 2.6, 0.9, 0.2, 0, 0.8, 36), (1, 115, 2.4, 0.8, 0.2, 0, 0.8, 36),
          km=3.0, watts=300),
    world("lakeday", 2.3, "lakeside", (0, -10, 8, 3, 10, 0, 1, 40), (1, -30, 24, 13, 30, 0, 0, 40),
          km=6, watts=300),
    world("overhead", 2.3, "hairpin-pass", (0, 180, 60, 85, 40, 0, 0, 45), (1, 192, 60, 92, 40, 0, 0, 45),
          km=3.12, watts=300, extra=["--film-fixed"]),
    # Riding with others.
    Shot("ghost", 2.8, "col-loop", args=[
        "--demo", "--ghost", "--film-gap", "-1.5", "--film-clean", "--film-preroll", "200",
        *cam((0, 115, 8, 1.5, 1, -0.5, 1, 40), (1, 85, 8, 1.5, 1.5, -0.5, 1, 40))]),
    Shot("pacer", 2.8, "lakeside", state={"drafting": True}, args=[
        "--demo", "--pacer", "--film-km", "2", "--film-gap", "5", "--film-clean", "--film-preroll", "30",
        *cam((0, -12, 9, 2.4, 3, -1, 1, 40), (1, -32, 8, 2.0, 3, -1, 1, 40))]),
    world("climb", 3.3, "col-loop", (0, 95, 7, 0.7, 0, 0, 1.1, 34), (1, 68, 6, 0.7, 0, 0, 1.1, 34),
          km=2.84, watts=400),
    # The finale's quick cuts.
    world("f-coast", 1.3, "island-coast", (0, 55, 8, 1.6, 0, 0, 1, 38), (1, 80, 7, 1.4, 0, 0, 1, 38),
          km=4.3, watts=320),
    world("f-night", 1.3, "valley-loop", (0, 170, 6, 0.6, 0, 0, 1, 36), (1, 160, 5, 0.6, 0, 0, 1, 36),
          time="Night", km=4, watts=300),
    world("f-rain", 1.3, "sakura-lake", (0, -15, 4, 0.5, 6, 0, 1, 40), (1, -5, 4, 0.5, 6, 0, 1, 40),
          weather="Rain", km=3, watts=300),
    world("f-descent", 1.3, "col-loop", (0, 175, 10, 0.7, 0, 0, 0.9, 30), (1, 165, 7, 0.7, 0, 0, 0.9, 30),
          km=10.0, watts=150),
    world("f-pagoda", 1.3, "sakura-lake", (0, 110, 10, 1.6, 0, -10, 3, 40), (1, 95, 10, 1.6, 0, -10, 3, 40),
          time="Evening", km=7.05, watts=260),
    world("f-hairpin", 1.3, "hairpin-pass", (0, -30, 25, 18, 25, 0, 0, 45), (1, -55, 25, 18, 25, 0, 0, 45),
          km=4.5, watts=320),
    world("f-bike", 1.3, "valley-loop", (0, 150, 2.8, 1.0, 0.3, 0, 0.9, 34), (1, 125, 2.8, 1.0, 0.3, 0, 0.9, 34),
          time="Evening", km=5, watts=320),
    world("f-lake", 1.3, "lakeside", (0, -60, 5, 0.4, 0, 0, 1, 40), (1, -80, 5, 0.4, 0, 0, 1, 40),
          time="Evening", km=8, watts=320),
    # The end: rising away from the rider over the lake at sunset.
    world("finale", 14.5, "lakeside", (0, -50, 5, 1.0, 1, 0, 1, 40), (0.4, -30, 14, 4, 10, 0, 1, 40),
          (1, -15, 45, 18, 60, 0, 0, 40), time="Evening", km=5, watts=280),
    # The screens.
    Shot("workout", 4.4, kind="ui", blur=1, args=["--demo", "--workout", "ss-3x10", "--film-preroll", "20"]),
    Shot("dashboard", 3.4, kind="ui", blur=1, state={"view_3d": False},
         args=["--demo", "--workout", "ss-3x10", "--film-preroll", "20"]),
    Shot("phone", 4.4, kind="phone", blur=1,
         state={"remote_enabled": True, "remote_token": "trailer1", "remote_port": 8642},
         args=["--demo", "--gears", "--film-preroll", "20"]),
    Shot("builder", 1, kind="still", blur=1, args=["--film-tab", "builder:vo2-5x3"]),
    Shot("calendar", 1, kind="still", blur=1, args=["--film-tab", "plan"]),
    Shot("progress", 1, kind="still", blur=1, args=["--film-tab", "progress:power"]),
    Shot("home", 1, kind="still", blur=1, args=["--film-tab", "home"]),
]

BY_NAME = {s.name: s for s in SHOTS}
