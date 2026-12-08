# render-gpu: PedalMate's Ultra renderer

The 3D world drawn with wgpu, for riders with a capable graphics card. The app's OpenGL
renderer (`src/gfx`) stays as **Light mode** for everything else; this crate doesn't touch
it, and no new work goes into it for Ultra.

Status: the foundation. What is here and tested:

| Module | What |
|---|---|
| `settings` | Every effect a switch the rider can flip (14, ray tracing included), presets Low to Epic that fill them, the quality knobs each preset sets, and what the card allows (`Caps`). Saved as the preset plus only the flipped switches. |
| `device` | What to ask the card for, as the function eframe's wgpu setup takes. Asks for ray queries and GPU timers where the card has them, never more, so the device always opens. |
| `space` | The renderer's world: right-handed, x east, y up, z south. `from_app` turns the app's positions (z north) into it. |
| `assets` | Loading kit pieces (`.glb` levels, card, materials, image headers, sidecar) and checking them against `ASSETS.md`. `asset-check` runs the check from the command line. |

The drawing itself (terrain, road, trees, grass, sky, the lighting passes) is in the spike,
`spikes/gpu-mode/wgpu-road` on the `claude/gpu-mode-spike` branch, and moves here next.

```bash
cargo test -p render-gpu                       # one test opens a real device; it skips without a GPU
cargo run -p render-gpu --bin asset-check -- <kit>/glb
cargo run -p render-gpu --bin asset-check -- --kind palm palm-nikau.glb   # no sidecar yet
```

## Why wgpu, not an engine

The same scene (Valley Loop's land, road, trees, grass, shadows) was built twice:

| 2560x1440, High, RTX 5080 | Frames/s | Processor ms a frame |
|---|---|---|
| wgpu, hand-written | 201 | 0.4 to 0.7 |
| Bevy 0.20.1 | 108 | 4.4 |

Bevy needed its own code for grass, terrain and trees anyway, and it wants to own the main
loop, where the app's loop is eframe's. Its ray tracer sits on the same wgpu. So: wgpu
directly, borrowing ideas, not the engine.

The spike, 2560x1440, ms on the graphics card (mean, 99th percentile):

| Preset | RTX 5080 | RX 9070 XT |
|---|---|---|
| Low | 1.7 (2.1) | 3.6 (4.0) |
| Medium | 4.3 (4.9) | 8.0 (8.8) |
| High | 5.1 (5.9) | 8.9 (10.1) |
| Ultra, ray-traced light, shadows and reflections | 7.9 (9.2) | 14.1 (16.5) |
| Epic | 13.0 (13.7) | 19.8 (21.4) |

On Ultra the traced effects cost nothing net (5080 8.5 to 7.9 ms; 9070 XT 14.1 to 14.1):
they replace the first shadow cascade and the screen-space occlusion. On High they would add
1.25 ms on the 9070 XT, so High leaves them off. The reference, golden-hour-ride (three.js),
draws 7.67M triangles in 47 draws with unculled grass; Ultra beats it on look, with cascaded
and traced shadows, volumetric light and clouds, wet reflections, TAA and wind.

## How it plugs into the app

eframe 0.37 has a wgpu 30 renderer beside its glow one, and egui-wgpu uses the same wgpu as
this crate. The app keeps one window, one device and egui for every screen and HUD panel.

1. **Cargo.** The app's eframe line gains the `wgpu` feature beside `glow`, and the app depends
   on `render-gpu`. Both renderers are compiled in.
2. **Choosing at startup.** The saved graphics mode picks eframe's renderer before the window
   opens: Light is `eframe::Renderer::Glow` (today's path, unchanged), Ultra is
   `eframe::Renderer::Wgpu` with
   ```rust
   wgpu_options: egui_wgpu::WgpuConfiguration {
       wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(egui_wgpu::WgpuSetupCreateNew {
           device_descriptor: Arc::new(render_gpu::device::device_descriptor),
           ..egui_wgpu::WgpuSetupCreateNew::without_display_handle()
       }),
       ..Default::default()
   }
   ```
   Changing mode in Settings says "applies when PedalMate restarts". If the wgpu window can't
   open (no Vulkan, Metal or DX12 device), the app starts again in Light mode and says why.
3. **Each frame.** The ride screen asks the renderer to draw into its own HDR targets and
   tone-map into one texture, registered once with egui (`register_native_texture`) and shown
   as an `egui::Image` filling the 3D area. The drawing is recorded in an
   `egui_wgpu::CallbackTrait::prepare` on the same queue, so it lands before egui's pass; the
   glass HUD panels draw over it as they do over Light mode's picture today.
4. **What the app hands over.** Route, land and corridor (as `src/gfx` gets them today, turned
   with `space::from_app`), riders' poses from the `Riders` store, the sun and weather, and the
   graphics `Settings`. The renderer owns its GPU memory and its terrain windows (built off the
   UI thread, as Light mode's are).
5. **Settings screen.** Lists `Effect::ALL` with `label` and `help`, greys out what
   `Effect::unavailable(caps)` names, and shows "Custom" when `Settings::is_custom`.

Linux: the app's window choice (`src/window.rs`, XWayland under NVIDIA offload) stays; wgpu
draws through Vulkan on either. macOS: Metal has no ray queries in wgpu 30, so the traced
switches are greyed out there.

## Port roadmap

1. Headless bench and screenshot binary in this crate, reading the spike's numbers back (the
   5080 rule: lock file, under 15 minutes, 4 GB VRAM free).
2. Terrain, road bed and land from the app's own `Land` and corridor, not the spike's copy;
   Alpe d'Huez first (`tests/data/alpe_d_huez.gpx`).
3. Kit pieces placed from the asset spec, with the cards baked where a kit has none.
4. The passes: G-buffer, cascaded shadows, GTAO, clouds and sky, volumetric light and mist,
   wet reflections, TAA, motion blur, bloom, flare; then the ray-traced ones.
5. Riders and bikes (the app's own meshes), then the app integration above, with the lead
   session's go.

Open items carried from the spike: the processor cost of rebuilding the ray-tracing instance
list (41,607 instances, about 1.3 ms a frame), and the RX 9070 XT's G-buffer cost with cut-out
leaves (a foliage depth pre-pass is the first thing to try).
