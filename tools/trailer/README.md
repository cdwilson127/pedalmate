# Trailer

Films VeloForge's trailer (about 70 seconds, 1080p, H.264) with the app
itself, and puts it together:

```bash
tools/trailer/make.py veloforge-trailer.mp4 --work ~/trailer-work
```

It needs `xvfb-run`, `ffmpeg` (with `drawtext`) and Python 3; the phone
shot also needs Node.js with Playwright and its Chromium
(`npm i playwright && npx playwright install chromium`).

Every shot is filmed by the app in its capture mode, under Xvfb, from a
made-up season of riding (the `make_demo_data` test, made once into the
work folder). The capture mode runs the ride on its own clock, a frame at a
time however slowly the frames draw (software OpenGL is fine, just slow:
about a second a frame at 1080p), and waits for the land to come in before
it films. Finished shots are kept in the work folder's `clips/`; run again
and only the missing ones are filmed, so delete a clip to film it again.

`--only valley,lake` films just those shots; `--scout` films each shot's
first and last frame, small, into one contact sheet, to check the framing
quickly. The shots, their cameras and titles are the list at the top of
`make.py`.

## The capture mode

Off unless asked for: `--film <dir>` writes each frame to `<dir>/00000.ppm`,
`00001.ppm`... and quits. With it:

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
| `--film-size <w>x<h>` | the window (1920x1080) |

A camera is keys `u:angle,dist,height,along,side,up[,fov]` joined by `;`,
`u` from 0 (first frame) to 1 (last): the eye `dist` metres from the rider,
`angle` degrees round from straight behind them (90 to their right, 180 in
front), `height` metres above the road; looking at the point `along` metres
ahead of the rider, `side` to their right, `up` above the road, through a
lens `fov` degrees high (55). It eases from key to key. For example, half
way round the rider in four seconds:

```bash
VELOFORGE_DATA=<dir> veloforge --demo --film frames --film-frames 120 \
  --film-clean --film-preroll 15 --film-cam "0:0,8,2,0,0,1;1:180,8,2,0,0,1"
```
