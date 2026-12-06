# Trailer

Films VeloForge's trailer (84 seconds, 1080p, H.264 with AAC sound) with
the app itself, scores it and puts it together:

```bash
tools/trailer/make.py veloforge-trailer.mp4 --work ~/trailer-work
```

It needs `xvfb-run`, `ffmpeg`, Python 3 with numpy and Pillow, and for the
phone shot Node.js with Playwright and its Chromium
(`npm i playwright && npx playwright install chromium`).

With a graphics card, film on your own screen instead of in Xvfb (a few
minutes instead of an hour; leave the window be while it films):

```bash
__NV_PRIME_RENDER_OFFLOAD=1 __GLX_VENDOR_LIBRARY_NAME=nvidia \
  tools/trailer/make.py veloforge-trailer.mp4 --work ~/trailer-work --display
```

- `shots.py`: every shot: its route, light and weather, how hard the rider
  pushes, and the camera's move.
- `edit.py`: what goes where: the shots in order, the words over them, the
  screens, and the moments the music hits. Change the edit here.
- `music.py`: the score, written from the edit with numpy (our own, so
  free to use). `--music <file>` uses another track instead.
- `compose.py`: draws every frame: the world in a 2.39:1 frame between bars
  with a filmic grade, the animated titles in Inter, the screens floating
  over the world, flashes on the hits; then puts in the score at -14 LUFS.
- `phone.js`: presses the gear buttons on the phone remote's real page
  while the ride is filmed, and takes the phone's picture each frame.

Every shot is filmed by the app in its capture mode, under Xvfb, from a
made-up season of riding (the `make_demo_data` test, made once into the work
folder). The capture mode runs the ride on its own clock, a frame at a time
however slowly the frames draw (software OpenGL is fine, just slow: about
half a second a frame), and waits for the land to come in before it films.
World shots draw three frames for each one kept and blend them: motion blur,
as a camera's shutter gives, so wheels, legs and the grass going by are
smooth rather than stepping. A full run films about 6,000 frames.

Finished shots are kept in the work folder's `clips/` and `stills/`; run
again and only the missing ones are filmed (delete one to film it again).
`--only valley,lake` films just those; `--film-only` stops after filming;
`--scout` films each world shot's first and last frame, small, into one
contact sheet, to check the framing quickly.

## The capture mode

Off unless asked for: `--film <dir>` writes each frame to `<dir>/00000.ppm`,
`00001.ppm`... and quits. Nothing is saved to the data folder. With it:

| Argument | |
|---|---|
| `--film-frames <n>` | frames to write (1) |
| `--film-fps <n>` | frames to a second of the ride (30) |
| `--film-cam <keys>` | a camera moved by hand (below) |
| `--film-fixed` | the camera stays where the rider was at the first frame |
| `--film-clean` | the 3D world alone, without the panels over it |
| `--film-tab <screen>` | `home`, `workouts`, `builder[:workout id]`, `plan`, `history`, `progress[:power or :records]`, `devices` or `settings` |
| `--film-preroll <s>` | ride this long before filming (at speed by then) |
| `--film-km <km>` | then be here |
| `--film-gap <m>` | with your pacer or ghost this far ahead |
| `--film-watts <W>` | the simulated rider pushes this hard (past 1.5 × FTP they sprint out of the saddle) |
| `--film-size <w>x<h>` | the window (1920x1080) |

A camera is keys `u:angle,dist,height,along,side,up[,fov]` joined by `;`,
`u` from 0 (first frame) to 1 (last): the eye `dist` metres from the rider,
`angle` degrees round from straight behind them (90 to their right, 180 in
front), `height` metres above the road there; looking at the point `along`
metres ahead of the rider, `side` to their right, `up` above the road,
through a lens `fov` degrees high (55). It eases from key to key, and the
road is drawn behind the rider too, for cameras looking back. For example,
half way round the rider in four seconds:

```bash
VELOFORGE_DATA=<dir> veloforge --demo --film frames --film-frames 120 \
  --film-clean --film-preroll 15 --film-cam "0:0,8,2,0,0,1;1:180,8,2,0,0,1"
```
