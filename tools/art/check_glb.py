"""Check the kits' .glb files against the GPU renderer's asset spec v1.

  python check_glb.py <glb dir or files...>

Per file it lists the nodes, their triangles, each material's textures and
the range of the wind data in COLOR_0, then:

ERROR for what the renderer refuses to load (the spec's "Checking" list):
  - names: `<kit>-<piece>.glb`, lower-case words joined by `-`; mesh nodes
    `<piece>-lod0`, `-lod1`, `-lod2` and optionally `-card`, nothing else;
  - no cameras, lights, animations, skins or morph targets; no required
    extensions, no KHR_texture_transform, no texCoord below 0;
  - the sidecar `<kit>-<piece>.json`: kind, biomes, height_m, radius_m,
    licence, source, credit;
  - triangles within the kind's budget, and the card's count;
  - textures: external PNGs by relative URI (not embedded), 8 bits a
    channel, power-of-two sides of at most 4096;
  - foliage (tree, palm, shrub, groundcover): COLOR_0 on every LOD;
    COLOR_0 within 0..1 on anything;
  - more than 4 materials on one LOD.
NOTE for the spec's advice: more than 2 materials on a LOD, cut-outs not
at 0.5 or not double-sided, ORM not one image, flutter not reaching 1, the
origin away from the base centre, a sidecar size that doesn't match the
model, a card on a kind that has none.
"""

import json
import math
import os
import re
import struct
import sys

COMP = {5120: ('b', 1), 5121: ('B', 1), 5122: ('h', 2), 5123: ('H', 2), 5125: ('I', 4), 5126: ('f', 4)}
WIDTH = {'SCALAR': 1, 'VEC2': 2, 'VEC3': 3, 'VEC4': 4}

# kind: (lod0, lod1, lod2) triangle budgets, card triangles (low, high) or None
KINDS = {
    'tree': ((30000, 8000, 1500), (2, 8)),
    'palm': ((30000, 8000, 1500), (2, 8)),
    'shrub': ((6000, 1500, 300), (2, 4)),
    'groundcover': ((6000, 1500, 300), (2, 4)),
    'rock': ((5000, 1200, 250), None),
    'prop': ((3000, 800, 150), None),
    'roadside': ((3000, 800, 150), None),
    'building-module': ((2000, 500, 100), None),
}
FOLIAGE = {'tree', 'palm', 'shrub', 'groundcover'}
SIDECAR = {'kind': str, 'biomes': list, 'height_m': (int, float), 'radius_m': (int, float),
           'licence': str, 'source': str, 'credit': str}
WORDS = re.compile(r'^[a-z0-9]+(-[a-z0-9]+)*$')


def load(path):
    raw = open(path, 'rb').read()
    assert raw[:4] == b'glTF', 'not a glb'
    jl = struct.unpack('<I', raw[12:16])[0]
    js = json.loads(raw[20:20 + jl])
    binary = b''
    if len(raw) > 28 + jl:
        bl = struct.unpack('<I', raw[20 + jl:24 + jl])[0]
        binary = raw[28 + jl:28 + jl + bl]
    return js, binary


def accessor(js, binary, i):
    a = js['accessors'][i]
    v = js['bufferViews'][a['bufferView']]
    fmt, size = COMP[a['componentType']]
    w = WIDTH[a['type']]
    stride = v.get('byteStride', size * w)
    off = v.get('byteOffset', 0) + a.get('byteOffset', 0)
    out = []
    for k in range(a['count']):
        vals = struct.unpack_from('<' + fmt * w, binary, off + k * stride)
        if a.get('normalized'):
            vals = tuple(x / (2 ** (8 * size) - 1) for x in vals)
        out.append(vals)
    return out


def png_header(data):
    """(width, height, bit depth) of a PNG, or None if it isn't one."""
    if data[:8] != b'\x89PNG\r\n\x1a\n' or data[12:16] != b'IHDR':
        return None
    w, h, depth = struct.unpack('>IIB', data[16:25])
    return w, h, depth


def rotate(q, p):
    x, y, z, w = q
    tx, ty, tz = 2 * (y * p[2] - z * p[1]), 2 * (z * p[0] - x * p[2]), 2 * (x * p[1] - y * p[0])
    return (p[0] + w * tx + y * tz - z * ty, p[1] + w * ty + z * tx - x * tz, p[2] + w * tz + x * ty - y * tx)


def points(js, binary, node):
    """The node's vertices in the file's frame (its own translation, rotation, scale)."""
    s, r, t = node.get('scale', [1, 1, 1]), node.get('rotation', [0, 0, 0, 1]), node.get('translation', [0, 0, 0])
    out = []
    for p in js['meshes'][node['mesh']]['primitives']:
        for v in accessor(js, binary, p['attributes']['POSITION']):
            q = rotate(r, [v[i] * s[i] for i in range(3)])
            out.append([q[i] + t[i] for i in range(3)])
    return out


def check(path):
    js, binary = load(path)
    stem = os.path.basename(path)[:-4]
    here = os.path.dirname(os.path.abspath(path))
    errs, notes = [], []

    # Names and nodes.
    nodes = {n.get('name'): n for n in js.get('nodes', [])}
    mesh_nodes = {k: n for k, n in nodes.items() if 'mesh' in n}
    lod0 = [k for k in mesh_nodes if k and k.endswith('-lod0')]
    piece = lod0[0][:-5] if len(lod0) == 1 else None
    if not WORDS.match(stem):
        errs.append(f'file name "{stem}" is not lower-case words joined by -')
    if piece is None:
        errs.append(f'expected one <piece>-lod0 node, found {sorted(lod0)}')
    else:
        if not (stem.endswith('-' + piece) and WORDS.match(stem[:-len(piece) - 1] or '-')):
            errs.append(f'file should be <kit>-{piece}.glb')
        for k in ('lod1', 'lod2'):
            if f'{piece}-{k}' not in mesh_nodes:
                errs.append(f'no node {piece}-{k}')
        extra = sorted(k for k in mesh_nodes if k not in {f'{piece}-{x}' for x in ('lod0', 'lod1', 'lod2', 'card')})
        if extra:
            errs.append(f'other mesh nodes {extra}')
    for key in ('cameras', 'animations', 'skins'):
        if js.get(key):
            errs.append(f'has {key}')
    if 'KHR_lights_punctual' in js.get('extensionsUsed', []):
        errs.append('has lights')
    if any('targets' in p for m in js.get('meshes', []) for p in m['primitives']):
        errs.append('has morph targets')
    if js.get('extensionsRequired'):
        errs.append(f'extensionsRequired {js["extensionsRequired"]}')
    if 'KHR_texture_transform' in js.get('extensionsUsed', []):
        errs.append('KHR_texture_transform used')
    if '"texCoord": -' in json.dumps(js):
        errs.append('texCoord below 0')

    # Sidecar.
    side, kind = None, None
    side_path = os.path.join(here, stem + '.json')
    if not os.path.exists(side_path):
        errs.append(f'no sidecar {stem}.json')
    else:
        side = json.load(open(side_path))
        for k, t in SIDECAR.items():
            if not isinstance(side.get(k), t):
                errs.append(f'sidecar: {k} missing or not {t}')
        kind = side.get('kind')
        if kind not in KINDS:
            errs.append(f'sidecar: kind "{kind}" not one of {sorted(KINDS)}')
            kind = None
        if isinstance(side.get('biomes'), list) and not side['biomes']:
            errs.append('sidecar: biomes empty')
        for k in ('licence', 'source'):
            if side.get(k) == '':
                errs.append(f'sidecar: {k} empty')

    # Triangles, wind and materials per node.
    lines = [f'{stem}: kind {kind or "?"}  nodes {sorted(mesh_nodes)}  extensions {js.get("extensionsUsed", [])}']
    budget, card_range = KINDS[kind] if kind else (None, None)
    for nn, n in sorted(mesh_nodes.items()):
        prims = js['meshes'][n['mesh']]['primitives']
        tris, wind, all_colour = 0, None, True
        for p in prims:
            tris += (js['accessors'][p['indices']]['count'] if 'indices' in p else js['accessors'][p['attributes']['POSITION']]['count']) // 3
            if 'COLOR_0' in p['attributes']:
                c = accessor(js, binary, p['attributes']['COLOR_0'])
                lo = [min(x[i] for x in c) for i in range(3)]
                hi = [max(x[i] for x in c) for i in range(3)]
                wind = (lo, hi) if wind is None else ([min(a, b) for a, b in zip(wind[0], lo)], [max(a, b) for a, b in zip(wind[1], hi)])
            else:
                all_colour = False
        mats = {p.get('material') for p in prims}
        w = '' if wind is None else '  wind R %.2f..%.2f G %.2f..%.2f B %.2f..%.2f' % (wind[0][0], wind[1][0], wind[0][1], wind[1][1], wind[0][2], wind[1][2])
        lines.append(f'  {nn}: {tris:,} triangles, {len(mats)} materials{w}')
        if wind and (min(wind[0]) < -1e-4 or max(wind[1]) > 1 + 1e-4):
            errs.append(f'{nn}: COLOR_0 outside 0..1')
        level = nn.rsplit('-', 1)[-1]
        if level == 'card':
            if kind and card_range is None:
                notes.append(f'{nn}: kind {kind} has no card in the spec')
            elif card_range and not card_range[0] <= tris <= card_range[1]:
                errs.append(f'{nn}: {tris} triangles, card wants {card_range[0]} to {card_range[1]}')
        elif level in ('lod0', 'lod1', 'lod2'):
            if budget and tris > budget[int(level[-1])]:
                errs.append(f'{nn}: {tris:,} triangles over the {kind} budget of {budget[int(level[-1])]:,}')
            if kind in FOLIAGE:
                if not all_colour:
                    errs.append(f'{nn}: foliage without COLOR_0 on every primitive')
                elif wind and wind[1][2] < 0.99:
                    notes.append(f'{nn}: flutter (B) reaches only {wind[1][2]:.2f}')
        if len(mats) > 4:
            errs.append(f'{nn}: {len(mats)} materials (4 at most)')
        elif len(mats) > 2:
            notes.append(f'{nn}: {len(mats)} materials (2 advised)')

    # Origin and size, from lod0. The base is the lowest 25 cm of the model
    # (a trunk's foot, a pole's base), so a leaning crown or a lamp's arm
    # doesn't count; a building module's origin is the bottom centre of its
    # opening, so only its sideways centre is checked.
    if piece and f'{piece}-lod0' in mesh_nodes:
        pts = points(js, binary, mesh_nodes[f'{piece}-lod0'])
        lo = [min(p[i] for p in pts) for i in range(3)]
        hi = [max(p[i] for p in pts) for i in range(3)]
        radius = max(abs(lo[0]), abs(hi[0]), abs(lo[2]), abs(hi[2]))
        lines.append(f'  lod0 box x {lo[0]:.2f}..{hi[0]:.2f}  y {lo[1]:.2f}..{hi[1]:.2f}  z {lo[2]:.2f}..{hi[2]:.2f}')
        if kind == 'building-module':
            cx, cz, what = (lo[0] + hi[0]) / 2, 0.0, 'the opening\'s centre'
        else:
            base = [p for p in pts if p[1] < lo[1] + 0.25]
            cx = (min(p[0] for p in base) + max(p[0] for p in base)) / 2
            cz = (min(p[2] for p in base) + max(p[2] for p in base)) / 2
            what = 'the base centre'
            if lo[1] > 0.02:
                notes.append(f'floats: lowest point {lo[1]:.2f} m above the origin')
            elif lo[1] < -0.55:
                notes.append(f'sinks {-lo[1]:.2f} m below y 0 (0.3 to 0.5 advised)')
        if math.hypot(cx, cz) > (0.05 if kind == 'building-module' else max(0.15, 0.15 * radius)):
            notes.append(f'origin {math.hypot(cx, cz):.2f} m from {what} (x {cx:.2f} z {cz:.2f})')
        if side:
            for k, real in (('height_m', hi[1]), ('radius_m', radius)):
                v = side.get(k)
                if isinstance(v, (int, float)) and real > 0 and abs(v - real) > 0.2 * real:
                    notes.append(f'sidecar {k} {v} but the model is {real:.2f}')

    # Materials.
    for m in js.get('materials', []):
        pbr = m.get('pbrMetallicRoughness', {})
        img = lambda t: js['images'][js['textures'][t['index']]['source']].get('name', '?') if t else '-'
        bits = [f'base {img(pbr.get("baseColorTexture"))}', f'normal {img(m.get("normalTexture"))}',
                f'mr {img(pbr.get("metallicRoughnessTexture"))}', f'occ {img(m.get("occlusionTexture"))}']
        if 'baseColorFactor' in pbr:
            bits.append('tint %s' % ','.join(f'{x:.2f}' for x in pbr['baseColorFactor'][:3]))
        if m.get('alphaMode'):
            bits.append(f'{m["alphaMode"]} {m.get("alphaCutoff", 0.5)}')
        if 'KHR_materials_diffuse_transmission' in m.get('extensions', {}):
            bits.append('transmission')
        lines.append(f'  material {m.get("name")}: ' + '; '.join(bits))
        if m.get('alphaMode') == 'MASK' and (m.get('alphaCutoff', 0.5) != 0.5 or not m.get('doubleSided')):
            notes.append(f'material {m.get("name")}: cut-out should be MASK 0.5, double-sided')
        if pbr.get('metallicRoughnessTexture') and m.get('occlusionTexture') and \
                js['textures'][pbr['metallicRoughnessTexture']['index']]['source'] != js['textures'][m['occlusionTexture']['index']]['source']:
            notes.append(f'material {m.get("name")}: occlusion and metallic-roughness are not one ORM image')

    # Images.
    embedded = 0
    for im in js.get('images', []):
        label = im.get('name') or im.get('uri', '?')
        data = None
        if 'bufferView' in im:
            embedded += 1
            v = js['bufferViews'][im['bufferView']]
            data = binary[v.get('byteOffset', 0):v.get('byteOffset', 0) + v['byteLength']]
        elif im.get('uri', '').startswith('data:'):
            errs.append(f'image {label}: embedded as a data URI')
        elif 'uri' in im:
            f = os.path.normpath(os.path.join(here, im['uri']))
            if os.path.isabs(im['uri']) or '://' in im['uri']:
                errs.append(f'image {label}: URI must be relative')
            elif not os.path.exists(f):
                errs.append(f'image {label}: {im["uri"]} not found')
            else:
                data = open(f, 'rb').read(32)
        if data is not None:
            head = png_header(data)
            if head is None:
                errs.append(f'image {label}: not a PNG')
            else:
                w, h, depth = head
                if depth != 8:
                    errs.append(f'image {label}: {depth} bits a channel, wants 8')
                if w & (w - 1) or h & (h - 1) or max(w, h) > 4096:
                    errs.append(f'image {label}: {w}x{h}, wants power-of-two sides up to 4096')
    if embedded:
        errs.append(f'{embedded} images embedded; the spec wants external PNGs by relative URI')
    return lines, errs, notes


def main():
    files = []
    for a in sys.argv[1:]:
        files += [os.path.join(a, f) for f in sorted(os.listdir(a)) if f.endswith('.glb')] if os.path.isdir(a) else [a]
    bad = 0
    for f in files:
        lines, errs, notes = check(f)
        print('\n'.join(lines))
        for e in errs:
            print('  ERROR', e)
        for n in notes:
            print('  NOTE', n)
        bad += bool(errs)
    print(f'{len(files)} files, {bad} with errors')
    sys.exit(1 if bad else 0)


main()
