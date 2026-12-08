# Ultra renderer: asset spec, v1.1

This is what `render-gpu` loads. `cargo run -p render-gpu --bin asset-check -- <folder or files>`
checks pieces against it; the kits' `check_glb.py` applies the same rules. A piece that fails
is not loaded, and the renderer logs why.

v1.1 (8 Dec 2026) changes v1: the folder layout follows what the kits already make; cards are
allowed on any kind; texture sets are counted, not tints; 4096 textures are allowed; runs
(`length_m`) and pole wires (`wire_points`) are new; whole houses are a kind (`building`).

## Files

```
<kit>/
  glb/<piece>.glb        one piece per file
  glb/<piece>.json       its sidecar
  textures/*.png         shared by every piece in the kit
```

- `<piece>` is lower-case letters and digits, `-` between words; a `.` only inside a number
  (`fence-picket-2.4m`).
- Nodes `<piece>-lod0`, `<piece>-lod1`, `<piece>-lod2`, and optionally `<piece>-card`. Every
  mesh sits under one of them; their child nodes and transforms are applied.
- No cameras, lights, animations, skins or morph targets. Wind is done in the shader from
  vertex colour.
- Images are external PNGs referenced by relative URI (`../textures/<name>.png`), shared by
  every piece that uses them. A content hash in the file name is fine. Name a set's images
  `<set>-albedo`, `<set>-normal`, `<set>-orm`.

## The sidecar

```json
{ "kind": "tree", "biomes": ["jungle"], "height_m": 14.0, "radius_m": 4.5,
  "licence": "CC0", "source": "own (tools/art/blender/jungle.py)", "credit": "" }
```

| Field | |
|---|---|
| `kind` | `tree`, `palm`, `shrub`, `groundcover`, `rock`, `prop`, `roadside`, `building-module`, `building` |
| `biomes` | where it is placed; plants need at least one |
| `height_m`, `radius_m` | within 15% and 25% of lod0; used for culling and spacing |
| `licence`, `source` | required: the credits screen lists them; `credit` if the licence asks for one |
| `length_m` | optional: a piece laid in runs (below) |
| `wire_points` | optional: where wires leave a pole, `[[x, y, z], ...]` in the piece's space |

No other fields: an unknown one is an error, so a typo doesn't pass quietly.

## Space and scale

- Metres, +Y up, glTF's right-handed frame, real size. Nothing is mirrored at import: the
  renderer's world is right-handed too (x east, y up, z south), so lettering reads correctly.
- Front faces +Z for anything with a front (signs, letterboxes, openings, houses).
- Stand pieces on y = 0. Pieces on slopes go 0.3 to 0.5 m below it (trunk flare, rock base,
  kerb) so they never float; nothing may start above y = 0.05.
- Origin, by kind:
  - most pieces: under the middle of the base. The checker measures the lowest 0.5 m, so a
    leaning palm or a lamp's arm is fine;
  - **runs** (fences, walls, hedges, kerbs): give `length_m`. The piece runs from the origin
    along +X to `length_m`, road side +Z, and the renderer repeats it along the road;
  - `building-module` (window, door, garage door, shop front): the bottom centre of the
    opening, sized for a 3.0 m storey (the checker looks at the sideways centre only);
  - `building` (a whole house, for routes without map footprints): the middle of the house,
    front +Z toward the road; the front garden may reach further toward +Z.
- Nothing hangs from anything. Power lines come from the renderer: give each pole
  `wire_points` and it strings sagging wires between neighbouring poles, following the road's
  bends and hills. A pole stands like a run piece: the road runs along X past it and +Z faces
  the road, so the crossarm runs along Z (across the road) and the wires leave along ±X. The
  points must spread more in z than in x. Vines either climb from the ground (y = 0) or are part of a tree piece
  (e.g. `buttress-tree-vines`).

## Materials

- Metallic-roughness PBR. Materials with only colour factors (no textures) are free; use as
  many tints as you like.
- **Texture sets per level: 2 is best, 4 at most.** A set is one albedo + normal + ORM. Tints of
  the same set count once.
- Textures:
  - albedo: sRGB, RGB plus alpha for cut-outs;
  - normal: tangent space, glTF +Y (OpenGL);
  - ORM packed: R occlusion, G roughness, B metallic (a separate occlusion image is a warning).
- PNG, 8 bits a channel, power-of-two sides, at most 4096. 2048 suits most sets; shared sets
  (bark, brick, weatherboard) may be 4096. Don't pre-compress: the renderer makes BC7/BC5 in
  its own cache, and below Ultra it skips the top level.
- Every texture reads UV set 0.
- Cut-out foliage: `alphaMode: MASK`, `alphaCutoff: 0.5`, `doubleSided: true`. No `BLEND`.
  Bleed leaf colour at least 8 px into the transparent area.
- Extensions read: `KHR_texture_transform`, `KHR_materials_diffuse_transmission` (light through
  leaves). Others are ignored (a warning); a piece that *requires* another is refused.

## Vertex colour (COLOR_0) on plants

Required on every primitive of lod0 to lod2 for `tree`, `palm`, `shrub` and `groundcover`.

- R = sway: 0 at the trunk base rising to 1 at the tips. It bends the whole plant.
- G = phase, 0..1, random per branch or frond.
- B = leaf flutter: 0 on trunk and branches, 1 at leaf edges.
- A = baked ambient occlusion, 1 = open (optional; taken as 1 if absent).

## Triangle budgets

| Kind | lod0 | lod1 | lod2 |
|---|---|---|---|
| tree, palm | 30k | 8k | 1.5k |
| shrub, groundcover | 6k | 1.5k | 300 |
| rock | 5k | 1.2k | 250 |
| prop, roadside | 3k | 800 | 150 |
| building-module | 2k | 500 | 100 |
| building | 12k | 3k | 600 |

- Each level must have no more triangles than the one before. The renderer picks the
  distances (`settings::Quality::tree_lod`).
- A card is optional on any kind: 2 to 8 triangles. Without one, trees and palms get a card
  baked from lod0.

## Buildings from the map

Routes with map footprints build their houses at load (corridor `mapdata::Building`: levels,
heights, roof shape, material, colour, `front`). A kit supplies, per style (NZ weatherboard,
brick, European stone, more later):

- a wall set (tileable), and the storey height it was drawn for (3.0 m by default);
- openings as `building-module` pieces: windows in a few widths, a door, a garage door, a shop
  front;
- roof sets (tile, iron, slate), plus ridge and gutter trims as modules;
- trims: corner board or quoin, eave or fascia, chimney.

The renderer extrudes each footprint, cuts storeys, places openings along each wall (more on
the `front` side) and builds the roof from `roof.shape` (gabled, hipped, flat; others fall back
to hipped). Whole `building` pieces are for routes without footprints.

Tileable sets (walls, roofs, ground cover, road surfaces) live in `textures/` with a
`<set>.json` beside them: `{ "metres_per_tile": 2.0 }`.

## Terrain and road

- Ground cover sets (grass, meadow, forest floor, rock, scree, sand, gravel, snow): 4096
  tileable albedo, normal and ORM, plus a 16-bit height map for height-blended transitions.
- Road surface sets (asphalt, chipseal, cobbles, gravel): 4096 tileable.
- Grass blades and small ground cover are drawn on the GPU by the renderer; kits supply only
  blade and flower atlases (2048, cut-out, same rules as foliage).
