# Art pipeline (look-dev)

Scripts that make PedalMate's scenery art with Blender and a local image
model, so the look can be chosen before the renderer is rebuilt. Nothing
here is used by the app yet.

## What it makes

- `textures/make_textures.py`: material textures from **FLUX.2 [klein] 4B**
  (Apache-2.0), run locally in ComfyUI. Prompts and seeds are in
  `textures/materials.json`, one set per style (`real` and `stylised`):
  ground, rock, asphalt and bark are made to tile, with height, normal and
  roughness maps worked out from the picture; leaves get their white
  background turned into transparency. Each texture gets a manifest
  (`<name>-<style>.json`: prompt, seed, model, licence, time taken).
- `blender/lookdev.py` (Blender 5.2, headless):
  - `--what assets`: three broadleaf trees (full, lighter, and a two-quad
    card with a rendered picture of the tree), a 4 m dry-stone wall at three
    levels of detail and a grass tuft. Each is exported as `.glb` and its
    triangles counted (`assets-<style>.json`).
  - `--what scene`: a Valley-Loop-like stretch: road with centre line,
    verges and grass, dry-stone walls along the road, fields with clumps
    of trees, hills rising far off, sky and haze. `--time day|sunset`,
    `--view road|wide`.

Generated pictures, models and renders stay out of git.

## Biome kits (round 2, near-real)

Two kits of models for real-road scenery, made in Blender from code so
towns can be built from map data rather than modelled by hand.

- `textures/kits.json`: the kits' textures (wall boards, corrugated iron,
  roof tiles, slate, brick, stone, concrete, timber, hedge; palm, fern,
  banana, rainforest and vine leaves; palm, tree-fern and rainforest bark;
  forest floor), made for the GPU renderer: 2048 px, and 4096 px for the
  hero materials (`"hero": true`: weatherboard, corrugated iron, brick,
  stone, rainforest bark, palm frond, banana leaf), which the image model
  makes at 2048 and **Real-ESRGAN x2plus** (BSD-3-Clause) doubles. Run
  `make_textures.py --config kits.json`. Each gives `-albedo` (sRGB),
  `-normal` (+Y, OpenGL), `-height`, `-rough` and `-orm` (red occlusion,
  green roughness, blue metal). A material's `strength` sets how strongly
  its normal map is worked out, `rough` the middle of its roughness and
  `metal` its metal (corrugated iron). `"turn": true` gives the finished
  picture a quarter turn, for when the model drew it lying the wrong way
  (the fence post's grain ran across). `--only name,name` makes just those.
- Tiling: the picture's far edges are laid over its near ones and joined
  along the path where the two differ least (as in image quilting), so
  every part of the picture is used once and nothing repeats inside a
  tile. (Until this round the edges were blended with a copy moved by half
  the picture, which made every tile repeat itself two by two: a 2048 px
  tile held 1024 px of picture.) `--from-raw` works over the saved
  pictures (`-raw.png`) again without the image model.
- `blender/kits.py --what town|town-close|jungle|farm|town-scene|jungle-scene|town-map`
  (add `--quick` for a small, fast test): builds a kit, exports every piece
  to `<out>/<kit>/glb/<piece>.glb` with its sidecar `<piece>.json` and its
  pictures stored once in `<out>/<kit>/textures` (`town`, `jungle` or `farm`; see
  `shared_textures.py` below), writes
  `<out>/<kit>-kit.json` (triangles for
  each level) and renders the kit's sheets; `town-close` renders three
  houses and the kerb at full detail from the road, the `-scene` ones a
  stretch of road at golden hour. `town-map --map <folder> --area
  arrowtown` builds a stretch of a real town from the map corridor's
  footprint dumps (`<area>-*.json`, and `<area>-roads.json` if there) and
  renders it from the air. The town kit also exports its parts (`town-parts.json`):
  each style's window and door unit and 2.4 m runs of each garden boundary,
  for a renderer that fits them to footprints itself.
- The format the Ultra renderer reads (its asset spec v1.1,
  `render-gpu/ASSETS.md` on the `claude/render-gpu` branch), one `.glb` per
  piece in `<kit>/glb`:
  - nodes `<piece>-lod0`, `-lod1`, `-lod2` and `-card` (the far card: two
    crossed quads with a front and a side picture of the full model, and a
    normal map rendered from it, in `<out>/cards/`; the kerbs, the windows,
    doors and fence runs have none); metres, y up and front +z as glTF has
    it (Blender's -y);
  - the sidecar `<piece>.json` beside it: `kind` (tree, palm, shrub,
    groundcover, prop, roadside, building-module, building), `biomes`,
    `height_m` and `radius_m` measured from lod 0, `licence` (MIT, the
    repository's: every shape and picture is made by these scripts),
    `source` and `credit`; runs add `length_m`, poles `wire_points`;
  - runs (kerb lengths, fence, hedge and wall runs) go from their origin
    along +x to `length_m`, road side +z, for the renderer to repeat along
    the road; `kits.py` turns the kerb (built along +y, road at +x) to
    match, and a brick wall run has one pier, at its start;
  - nothing hangs from anything: the renderer strings power lines between
    poles from their `wire_points`, so there is no lines piece (the road
    runs along x past a pole, so `kits.py` turns the pole, built with its
    crossarm along x, to hold the wires across the road, along z); the vines
    are part of the buttress tree (lod 0 their leafy strands, lod 1 and 2
    plain strips), and `jungle.vines` is only drawn in the jungle scene;
  - whole houses (`building`) leave out a hedge or picket fence: their
    own texture sets would take a house over the spec's 4 a level, and the
    renderer lays `fence-hedge-2.4m` or `fence-picket-2.4m` runs instead
    (brick and stone walls share the house's pictures and stay);
  - glTF metallic-roughness: albedo, normal and one packed ORM image used
    for both occlusion and metallic-roughness; paint colours as
    `baseColorFactor` (tints of one texture set count once); UV scale baked
    into the UVs (no texture transform, no required extensions); cut-outs
    as `MASK` at 0.5, double-sided;
  - leaves add `KHR_materials_diffuse_transmission` and wind data in
    `COLOR_0`: red how far the part sways (0 at the base, 1 at the tips),
    green a phase per frond or strand so they don't move together, blue
    leaf flutter (0 at the stem).
  - textures are not inside the `.glb`: each picture is one PNG in
    `<kit>/textures`, named after it plus 8 hex digits of its SHA-256
    (`rainforest-bark-real-albedo-fdda3dd3.png`), and every piece that uses
    it points there by relative URI (`../textures/...`). The renderer loads
    it once. `blender/shared_textures.py` does this after each export, then
    deletes pictures no `.glb` uses any more; `python
    blender/shared_textures.py <kit>/glb` converts glbs made before it.
    Beside each tiling set's pictures it writes `<set>.json`,
    `{"metres_per_tile": m}`: the real size one tile shows, from `metres`
    in `textures/kits.json` and `materials.json` (the house walls' and
    roofs' sizes, the main trunk's, the kerb's and the berm's).
    The kits went from 1.6 GB of `.glb` to 8 MB of models and 438 MB of
    textures (the 21 at 4096 px are 252 MB of it).
  - `python check_glb.py <out>/town/glb <out>/jungle/glb <out>/farm/glb` checks each piece
    against the spec with the same rules as the renderer's own checker
    (`cargo run -p render-gpu --bin asset-check`): ERROR for what the
    renderer won't load (names, the LOD nodes, the sidecar and its fields,
    the kind's triangle budget, levels getting lighter, more than 4 texture
    sets a level, COLOR_0 on every plant level, lod 0 starting above
    y 0.05, runs spanning x 0..length_m, wire points on the piece and
    spread more across the road (z) than along it, BLEND, one-sided cut-outs, textures as external power-of-two PNGs by relative
    URI), NOTE for its warnings (more than 2 texture sets, the origin away
    from the middle of the base, the sidecar's size against lod 0).
- `blender/town.py`: `house(footprint, levels, style, seed, lod, front)`
  takes a map footprint (a polygon in metres), a level count and a style
  (`nz` weatherboard and corrugated iron, `brick`, `stone`) and returns the
  house, its garden fence or hedge, and where the gate and letterbox go.
  `house_from_map(ring, height, front, style, seed)` takes the corridor's
  map data as it comes: a height rather than levels (under 6.5 m one level,
  under 9.5 m two, else three) and the seed from the outline's centre, so a
  house is the same every ride. `unit(style, kind, lod)` is one window or
  door on its own.
  - The house is built square to the footprint's main direction (its
    smallest bounding rectangle). Outlines with near-square corners are
    snapped square and split into rectangles, largest first: the largest
    gets the main roof (hip or gable by seed and style), the rest become
    wings whose ridges run into it, so an L or T reads as a cross gable.
    Other convex outlines get a roof sloping up from every wall; anything
    else a flat roof behind a parapet.
  - Each style has its own windows (sash, aluminium, or cross bars with
    shutters), sizes and spacing, wall recess, floor height, overhang,
    roof pitch, chimney chance and garden (picket fence, hedge, brick or
    stone wall). The front door goes on the longest wall facing the road;
    NZ houses on a long enough front get a bullnose veranda.
  - Everything that must match between levels of detail is picked once
    from the seed. Level 0 cuts real openings with reveals, sills, framed
    joinery, glazing bars, facings, curtains and panelled doors, and adds
    corner boards, ridge caps, downpipes, a TV aerial on some and turned
    veranda posts; level 1 puts the windows on the wall; level 2 is the
    walls and roof as plain faces with dark panes for windows.
  - Road furniture: letterbox, kerb and footpath (4 m piece, and one with
    a stormwater sump), power pole
    (with a transformer on some; `wires` draws the lines between poles for
    the sheets and scenes, the renderer strings its own), NZ 50 sign,
    street lamp.
- `blender/jungle.py`: coconut palm, nikau palm, tree fern, banana,
  buttress-root canopy tree (with lianas, bird's-nest ferns and vines
  hanging from its branches; sized for the 30,000-triangle tree budget),
  a curtain of vines for the scene, and three undergrowth clumps (taro,
  fern, shrub).
  Each frond, leaf and strand is its own part for the wind data.
- `blender/farm.py`: NZ farmland by a back road: a 5 m post-and-wire
  fence (seven wires, battens) and a 3.6 m farm gate on its strainer post,
  both runs along +x like the town's garden runs and with no far card;
  wrapped and straw round bales, a concrete water trough, a cream-can
  letterbox, an open-fronted hay barn (rusty iron roof, bales in two bays),
  a macrocarpa, a cabbage tree and a flax bush with flower stalks. Its
  bark and timber pictures came out pale, so their materials carry a tint.
- `blender/scenes.py`: the two scenes. Each piece picks its level by
  distance (by default level 0 nearer than 60 m, level 1 to 160 m, level 2
  to 420 m, then the card); far land and cards cast no shadow.
- `blender/kit_common.py`: the shared mesh and material helpers (wind
  data, the glTF material layout), far cards, export (`export_piece`, then
  `fix_glb` for leaf transmission) and triangle counts.

`page.py ... --kits <out>` adds the kits' scenes, sheets, triangle tables
and textures to the look-dev page.

## Where it runs

On SimRig (RX 9070 XT, 16 GB), under `C:\pedalmate-art\`:

| Path | What |
|---|---|
| `venv\` | Python 3.12 with AMD's PyTorch (`torch 2.15.0+rocm10.2.0`, from `https://stable.repo.amd.com/rocm/whl-next/` with the `device-gfx1201` extra) |
| `ComfyUI\` | ComfyUI, started by `comfy.bat` on 127.0.0.1:8188 with `HIP_VISIBLE_DEVICES=1` (device 0 is the CPU's built-in graphics) |
| `models\` | the three FLUX.2 [klein] 4B files (`extra_models.yaml` points ComfyUI there) |
| `tools\art\` | a copy of this folder |
| `textures\`, `renders\` | output |

SimRig's GPU normally holds the local Qwen server. Stop it before an art
run and start it again after:

```powershell
ssh simrig-render "powershell -NoProfile -Command Stop-Process -Name llama-server"
ssh simrig-render "powershell -NoProfile -ExecutionPolicy Bypass -File C:\llm\launch-server.ps1 -CloseApps"
```

## Rerun

1. Install (once): Python 3.12 (`uv python install 3.12`), a venv, then
   `uv pip install --index-url https://stable.repo.amd.com/rocm/whl-next/ "torch[device-gfx1201]" "torchvision[device-gfx1201]"`,
   `git clone https://github.com/comfyanonymous/ComfyUI`, and
   `uv pip install -r ComfyUI\requirements.txt`. Download the model files
   listed in `textures/materials.json` and check their SHA-256.
2. Start ComfyUI (`comfy.bat`), then
   `venv\Scripts\python.exe -I tools\art\textures\make_textures.py C:\pedalmate-art\textures`
   (about 2 s a texture on the 9070 XT).
3. Render, e.g.
   `blender -b --factory-startup -P tools\art\blender\lookdev.py -- --tex C:\pedalmate-art\textures --out C:\pedalmate-art\renders --what scene --style real --time sunset --engine cycles`.
4. Kits: download Real-ESRGAN x2plus (the `upscale` entry in
   `textures/kits.json`: address and SHA-256) into
   `ComfyUI\models\upscale_models\` and check its SHA-256, then
   `make_textures.py C:\pedalmate-art\textures --config kits.json` (about
   60 s a 2048 px texture and two minutes a 4096 px one on the 9070 XT;
   after a change to the tiling or maps, add `--from-raw`: no image model,
   about 15 s a texture), then for each of `town`, `town-close`, `jungle`, `farm`,
   `town-scene`, `jungle-scene`, `town-map`:
   `blender -b --factory-startup -P tools\art\blender\kits.py -- --tex C:\pedalmate-art\textures --out C:\pedalmate-art\kits --what town`,
   and `python -I tools\art\check_glb.py C:\pedalmate-art\kits\glb`.
5. Page: `python page.py C:\pedalmate-art\renders C:\pedalmate-art\textures <out> --kits C:\pedalmate-art\kits`.

Processes started over SSH end with the session, so start long jobs
detached (`Invoke-CimMethod Win32_Process Create`).

## Licences

- FLUX.2 [klein] 4B: Apache-2.0 (model card), commercial use allowed. Its
  text encoder (Qwen3 4B) is Apache-2.0 too. Pictures made with it are ours.
- No Hunyuan3D (its licence excludes the EU, UK and South Korea) and no
  CHORD (research only). TRELLIS.2 (image to 3D) needs an NVIDIA card, so
  this round models everything in Blender; try TRELLIS.2 on the 5080 later
  and check its image-encoder licence before shipping anything from it.
- Real-ESRGAN x2plus (the hero textures' upscale): BSD-3-Clause.
- Tree, wall and grass shapes are made by the script: no outside assets.
