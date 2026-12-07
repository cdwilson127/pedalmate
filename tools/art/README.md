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

Processes started over SSH end with the session, so start long jobs
detached (`Invoke-CimMethod Win32_Process Create`).

## Licences

- FLUX.2 [klein] 4B: Apache-2.0 (model card), commercial use allowed. Its
  text encoder (Qwen3 4B) is Apache-2.0 too. Pictures made with it are ours.
- No Hunyuan3D (its licence excludes the EU, UK and South Korea) and no
  CHORD (research only). TRELLIS.2 (image to 3D) needs an NVIDIA card, so
  this round models everything in Blender; try TRELLIS.2 on the 5080 later
  and check its image-encoder licence before shipping anything from it.
- Tree, wall and grass shapes are made by the script: no outside assets.
