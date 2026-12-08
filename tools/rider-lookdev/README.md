# Rider look-dev

Renders today's rider beside the same body with a new head (MakeHuman base
model, CC0), and the rows of choices, into one HTML page for the owner to
judge before anything changes in the app. Nothing here is built into the app.

1. `export/`: writes today's rider, bike and skeleton as JSON from
   `src/gfx/body.rs` (`cargo run --release` there, output dir as argument),
   and for three heights the skinning matrices (`sizes.json`) and bike
   (`bike_<size>.json`). `build.rs` copies the app's `src/gfx/mesh.rs` with
   every pose length times the size; the app's file is not changed.
2. `simrig/setup.ps1`, `install.ps1`: download Blender's MPFB 2.0.18 and the
   MakeHuman system assets (SHA-256 checked) on the render PC and install them.
3. `jobs.py <jobs dir>`: one JSON job per picture, and `rows.json` (captions).
4. `rig.sh` / `batch.sh`: run each job on the render PC, one Blender process
   at a time (`blender/rider.py` builds the scene), and fetch the PNG and stats.
5. `licences.py`: checks the licence of every asset file used.
6. `page.py <renders> <jobs> <licences.json> <out>`: the page, its pictures
   and `LICENSES.md`. The first round's renders, for the before and after
   crops of the neck, are read from `<renders>/before`.

`LICENSES.md` lists every asset file with its licence and SHA-256.
