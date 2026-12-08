"""Build kit pieces at every level of detail on the processor, without
rendering or exporting, and check each against the renderer's budgets:
a quick check of a change before the kits are made on a graphics card.

  blender -b --factory-startup --python-exit-code 1 -P try_pieces.py --
          --tex <textures dir> [--kits farm,jungle] [--only name,name] [--keep-twigs]

Prints a line per piece and level (triangles, size, wind data) and ends
with FAILED (and an error) if a piece will not build, is over its budget,
gets heavier from a level to the next, or is a plant without wind data.
"""

import os
import sys
import traceback

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import bpy  # noqa: E402

bpy.ops.wm.read_factory_settings(use_empty=True)

import lookdev as L  # noqa: E402
import kit_common as K  # noqa: E402
import kits  # noqa: E402

BUDGET = {'tree': (30000, 8000, 1500), 'palm': (30000, 8000, 1500), 'shrub': (6000, 1500, 300),
          'groundcover': (6000, 1500, 300), 'prop': (3000, 800, 150), 'roadside': (3000, 800, 150),
          'building': (12000, 3000, 600)}
PLANTS = ('tree', 'palm', 'shrub', 'groundcover')


def arg(name, default):
    return L.argv[L.argv.index('--' + name) + 1] if '--' + name in L.argv else default


def pieces(which):
    import farm as F
    import jungle as J
    out = []
    if 'farm' in which:
        out += [(name, getattr(F, fn), kind, 20 + i) for i, (name, fn, kind, _) in enumerate(kits.FARM)]
    if 'jungle' in which:
        out += [(name, getattr(J, name.replace('-', '_')), kind, seed) for name, seed, kind in kits.PLANTS]
    return out


def main():
    which = arg('kits', 'farm,jungle').split(',')
    only = set(arg('only', '').split(',')) - {''}
    bad = []
    for name, build, kind, seed in pieces(which):
        if only and name not in only:
            continue
        print('PIECE', name, kind, flush=True)
        last = None
        for lod in (0, 1, 2):
            try:
                objs = build(lod, seed=seed, name=name)
                objs = list(objs) if isinstance(objs, (list, tuple)) else [objs]
                o = K.join(objs, f'{name}-lod{lod}')
            except Exception:
                bad.append(f'{name} lod {lod} did not build:\n{traceback.format_exc()}')
                print('   ', bad[-1], flush=True)
                break
            t = K.tris([o])
            vs = [v.co for v in o.data.vertices]
            lo = [min(v[k] for v in vs) for k in range(3)]
            hi = [max(v[k] for v in vs) for k in range(3)]
            wind = o.data.color_attributes.get('wind') is not None
            note = []
            if t > BUDGET[kind][lod]:
                note.append(f'OVER its budget of {BUDGET[kind][lod]:,}')
            if last is not None and t > last:
                note.append(f'heavier than lod {lod - 1} ({last:,})')
            if kind in PLANTS and not wind:
                note.append('no wind data (COLOR_0)')
            if note:
                bad.append(f'{name} lod {lod}: ' + '; '.join(note))
            print(f'    lod{lod} {t:6,d} tris  x {lo[0]:.2f}..{hi[0]:.2f}  y {lo[1]:.2f}..{hi[1]:.2f}  '
                  f'z {lo[2]:.2f}..{hi[2]:.2f}  {"wind" if wind else ""}  {"; ".join(note)}', flush=True)
            last = t
            bpy.data.objects.remove(o)
    if bad:
        print('FAILED:\n' + '\n'.join(bad), flush=True)
        raise SystemExit(1)
    print('ALL PIECES OK', flush=True)


main()
