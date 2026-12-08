"""Check kit pieces against the Ultra renderer's asset spec v1.1
(render-gpu/ASSETS.md; its own checker is `cargo run -p render-gpu --bin
asset-check`). The rules are the same, so a piece that passes here loads there.

  python check_glb.py <kit>/glb [more folders or .glb files...]

Per piece it lists each level's triangles, materials, texture sets and the
range of the wind data in COLOR_0, and the size of lod0, then:

ERROR for what the renderer refuses to load:
  - the name (the file's stem): lower-case letters, digits, '-' between
    words, '.' only inside a number; nodes <name>-lod0, -lod1, -lod2 and
    optionally -card, every mesh under one of them;
  - no cameras, lights, animations, skins or morph targets; no required
    extension the renderer doesn't read;
  - the sidecar <name>.json beside it: kind, biomes, height_m, radius_m,
    licence, source, credit, length_m, wire_points and nothing else;
    sizes above 0, licence and source not empty;
  - triangles within the kind's budget, levels getting lighter, a card of
    2 to 8 triangles;
  - more than 4 texture sets (albedo + normal + ORM) on a level;
  - plants (tree, palm, shrub, groundcover): COLOR_0 on every primitive
    of lod0 to lod2;
  - lod0 starting above y 0.05; a run (length_m) not spanning x 0..length;
    a wire point off the piece; wire points spread more along x than
    across the road (z);
  - BLEND; a cut-out not double-sided; a texture reading a UV set other
    than 0; a primitive with no normals, or textured with no TEXCOORD_0;
  - images inside the file; images not PNG, not power-of-two or over 4096.
NOTE for the renderer's warnings: more than 2 texture sets, a sidecar size
off lod0 by more than 15% (height) or 25% (radius), the origin away from the
middle of the base, lod0 reaching more than 1 m below y 0, a cutoff other
than 0.5, a separate occlusion image, images not 8 bits, extensions it
ignores, a plant with no biomes or no leaf flutter. And the kits' own: COLOR_0
outside 0..1, flutter not reaching 1.
"""

import json
import math
import os
import re
import struct
import sys

COMP = {5120: ('b', 1), 5121: ('B', 1), 5122: ('h', 2), 5123: ('H', 2), 5125: ('I', 4), 5126: ('f', 4)}
WIDTH = {'SCALAR': 1, 'VEC2': 2, 'VEC3': 3, 'VEC4': 4}

BUDGET = {
    'tree': (30000, 8000, 1500),
    'palm': (30000, 8000, 1500),
    'shrub': (6000, 1500, 300),
    'groundcover': (6000, 1500, 300),
    'rock': (5000, 1200, 250),
    'prop': (3000, 800, 150),
    'roadside': (3000, 800, 150),
    'building-module': (2000, 500, 100),
    'building': (12000, 3000, 600),
}
MOVES = {'tree', 'palm', 'shrub', 'groundcover'}   # need wind in COLOR_0
OWN_ORIGIN = {'building-module', 'building'}       # placed by their own origin rule
CARD = (2, 8)
KNOWN_EXTENSIONS = {'KHR_texture_transform', 'KHR_materials_diffuse_transmission'}
LEVELS = ('lod0', 'lod1', 'lod2', 'card')
NUM = (int, float)
REQUIRED = {'kind': str, 'height_m': NUM, 'radius_m': NUM, 'licence': str, 'source': str}
OPTIONAL = {'biomes': list, 'credit': str, 'length_m': NUM, 'wire_points': list}


def name_ok(n):
    return (bool(n) and re.fullmatch(r'[a-z0-9.-]+', n) is not None and not n.startswith('-')
            and not n.endswith('-') and '--' not in n)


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
            vals = tuple(x / (2 ** (8 * size - (fmt.islower())) - 1) for x in vals)
        out.append(vals)
    return out


def png_header(data):
    """(width, height, bit depth) of a PNG, or None if it isn't one."""
    if data[:8] != b'\x89PNG\r\n\x1a\n' or data[12:16] != b'IHDR':
        return None
    return struct.unpack('>IIB', data[16:25])


# ---------------------------------------------------------------- transforms (column-major 4x4, as glTF)

def mul(a, b):
    return [sum(a[r + 4 * k] * b[k + 4 * c] for k in range(4)) for c in range(4) for r in range(4)]


def local(node):
    if 'matrix' in node:
        return list(node['matrix'])
    x, y, z, w = node.get('rotation', [0, 0, 0, 1])
    sx, sy, sz = node.get('scale', [1, 1, 1])
    tx, ty, tz = node.get('translation', [0, 0, 0])
    r = [1 - 2 * (y * y + z * z), 2 * (x * y + z * w), 2 * (x * z - y * w),
         2 * (x * y - z * w), 1 - 2 * (x * x + z * z), 2 * (y * z + x * w),
         2 * (x * z + y * w), 2 * (y * z - x * w), 1 - 2 * (x * x + y * y)]
    return [r[0] * sx, r[1] * sx, r[2] * sx, 0, r[3] * sy, r[4] * sy, r[5] * sy, 0,
            r[6] * sz, r[7] * sz, r[8] * sz, 0, tx, ty, tz, 1]


def apply(m, p):
    return [m[i] * p[0] + m[4 + i] * p[1] + m[8 + i] * p[2] + m[12 + i] for i in range(3)]


# ---------------------------------------------------------------- one piece

def read(js, binary, name):
    """Walk the scene as the renderer does: {level: [(mesh index, world matrix)]}
    and the names of meshes outside every level."""
    levels, stray = {}, []

    def walk(i, parent, level):
        n = js['nodes'][i]
        world = mul(parent, local(n))
        nm = n.get('name', '')
        level = level or next((l for l in LEVELS if nm == f'{name}-{l}'), None)
        if 'mesh' in n:
            if level:
                levels.setdefault(level, []).append((n['mesh'], world))
            else:
                stray.append(nm or f'(node {i})')
        for c in n.get('children', []):
            walk(c, world, level)
    scene = js.get('scenes', [{}])[js.get('scene', 0)] if js.get('scenes') else {'nodes': range(len(js.get('nodes', [])))}
    ident = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
    for i in scene.get('nodes', []):
        walk(i, ident, None)
    return levels, stray


def material_sets(js):
    """Per material: (albedo, normal, orm) image indices, or None if untextured."""
    def img(t):
        return js['textures'][t['index']].get('source') if t else None
    out = []
    for m in js.get('materials', []):
        pbr = m.get('pbrMetallicRoughness', {})
        s = (img(pbr.get('baseColorTexture')), img(m.get('normalTexture')), img(pbr.get('metallicRoughnessTexture')))
        out.append(s if any(x is not None for x in s) else None)
    return out


def read_sidecar(path, errs):
    if not os.path.exists(path):
        errs.append(f'no sidecar {os.path.basename(path)}')
        return None
    try:
        side = json.load(open(path))
    except ValueError as e:
        errs.append(f'sidecar: not JSON ({e})')
        return None
    bad = False
    for k in side:
        if k not in REQUIRED and k not in OPTIONAL:
            errs.append(f'sidecar: unknown field "{k}"')
            bad = True
    for k, t in REQUIRED.items():
        if not isinstance(side.get(k), t) or isinstance(side.get(k), bool):
            errs.append(f'sidecar: {k} missing or of the wrong type')
            bad = True
    for k, t in OPTIONAL.items():
        if k in side and not isinstance(side[k], t):
            errs.append(f'sidecar: {k} of the wrong type')
            bad = True
    if 'wire_points' in side and isinstance(side['wire_points'], list) and \
            not all(isinstance(p, list) and len(p) == 3 and all(isinstance(x, NUM) for x in p) for p in side['wire_points']):
        errs.append('sidecar: wire_points must be [[x, y, z], ...]')
        bad = True
    if side.get('kind') not in BUDGET:
        errs.append(f'sidecar: kind "{side.get("kind")}" not one of {", ".join(BUDGET)}')
        bad = True
    if bad:
        return None
    if side['height_m'] <= 0 or side['radius_m'] <= 0:
        errs.append('sidecar: height_m and radius_m must be above 0')
    if not side['licence'].strip() or not side['source'].strip():
        errs.append('sidecar: licence and source are needed (credits screen)')
    return side


def check(path):
    js, binary = load(path)
    name = os.path.basename(path)[:-4]
    here = os.path.dirname(os.path.abspath(path))
    errs, notes, lines = [], [], []

    if not name_ok(name):
        errs.append(f'name "{name}": lower-case letters, digits and \'-\' between words')
    side = read_sidecar(os.path.join(here, name + '.json'), errs)
    kind = side['kind'] if side else None
    if side and kind in MOVES and not side.get('biomes'):
        notes.append('sidecar: no biomes, so it is placed in none')

    for key in ('cameras', 'animations', 'skins'):
        if js.get(key):
            errs.append(f'{len(js[key])} {key}: none allowed (wind is done in the shader)')
    if any('targets' in p for m in js.get('meshes', []) for p in m['primitives']):
        errs.append('morph targets: none allowed')
    used, required = js.get('extensionsUsed', []), js.get('extensionsRequired', [])
    if 'KHR_lights_punctual' in used:
        errs.append('lights: none allowed')
    for x in required:
        if x not in KNOWN_EXTENSIONS:
            errs.append(f'requires extension {x}, which the renderer doesn\'t read')
    for x in used:
        if x not in KNOWN_EXTENSIONS and x not in required and x != 'KHR_lights_punctual':
            notes.append(f'extension {x} is ignored')

    levels, stray = read(js, binary, name)
    if stray:
        errs.append(f'mesh nodes outside {name}-lod0/1/2/card: {", ".join(stray)}')
    sets_of = material_sets(js)
    tris, pts0 = {}, []
    for lv in LEVELS:
        if lv not in levels:
            if lv != 'card':
                errs.append(f'no node {name}-{lv}')
            continue
        t, mats, all_wind, wind, no_normals, no_uv = 0, set(), True, None, False, False
        for mi, world in levels[lv]:
            for p in js['meshes'][mi]['primitives']:
                if p.get('mode', 4) != 4:
                    errs.append(f'{lv}: a primitive is not a triangle list')
                at = p['attributes']
                t += (js['accessors'][p['indices']]['count'] if 'indices' in p else js['accessors'][at['POSITION']]['count']) // 3
                mats.add(p.get('material'))
                no_normals |= 'NORMAL' not in at
                no_uv |= 'TEXCOORD_0' not in at and p.get('material') is not None and sets_of[p['material']] is not None
                if 'COLOR_0' in at:
                    c = accessor(js, binary, at['COLOR_0'])
                    lo = [min(x[i] for x in c) for i in range(len(c[0]))]
                    hi = [max(x[i] for x in c) for i in range(len(c[0]))]
                    wind = (lo, hi) if wind is None else ([min(a, b) for a, b in zip(wind[0], lo)],
                                                          [max(a, b) for a, b in zip(wind[1], hi)])
                else:
                    all_wind = False
                if lv == 'lod0':
                    pts0 += [apply(world, v) for v in accessor(js, binary, at['POSITION'])]
        tris[lv] = t
        sets = {sets_of[m] for m in mats if m is not None and sets_of[m] is not None}
        if no_normals:
            errs.append(f'{lv}: a primitive has no normals')
        if no_uv:
            errs.append(f'{lv}: a textured primitive has no TEXCOORD_0')
        if len(sets) > 4:
            errs.append(f'{lv}: {len(sets)} texture sets, at most 4 (2 is best)')
        elif len(sets) > 2:
            notes.append(f'{lv}: {len(sets)} texture sets; 2 is best')
        if kind in MOVES and lv != 'card':
            if not all_wind:
                errs.append(f'{lv}: no COLOR_0 (wind) on every primitive')
            elif wind[1][2] <= 0:
                notes.append(f'{lv}: leaf flutter (COLOR_0 B) is 0 everywhere')
            elif wind[1][2] < 0.99:
                notes.append(f'{lv}: leaf flutter (COLOR_0 B) reaches only {wind[1][2]:.2f}')
        if wind and (min(wind[0]) < -1e-4 or max(wind[1]) > 1 + 1e-4):
            errs.append(f'{lv}: COLOR_0 outside 0..1')
        w = '' if not all_wind or wind is None else '  wind ' + ' '.join(
            f'{ch} {wind[0][i]:.2f}..{wind[1][i]:.2f}' for i, ch in enumerate('RGBA'[:len(wind[0])]))
        lines.append(f'  {lv}: {t:,} triangles, {len(mats)} materials, {len(sets)} texture sets{w}')
    if all(lv in tris for lv in ('lod0', 'lod1', 'lod2')) and not tris['lod0'] >= tris['lod1'] >= tris['lod2']:
        errs.append(f'levels should get lighter: {tris["lod0"]} / {tris["lod1"]} / {tris["lod2"]} triangles')
    if kind:
        for i, lv in enumerate(('lod0', 'lod1', 'lod2')):
            if tris.get(lv, 0) > BUDGET[kind][i]:
                errs.append(f'{lv}: {tris[lv]:,} triangles, over the {BUDGET[kind][i]:,} budget for {kind}')
    if 'card' in tris and not CARD[0] <= tris['card'] <= CARD[1]:
        errs.append(f'card: {tris["card"]} triangles, want {CARD[0]} to {CARD[1]}')

    # Size and origin, from lod0.
    if pts0:
        lo = [min(p[i] for p in pts0) for i in range(3)]
        hi = [max(p[i] for p in pts0) for i in range(3)]
        h = hi[1] - lo[1]
        rad = max(hi[0] - lo[0], hi[2] - lo[2]) / 2
        lines.append(f'  lod0 spans x {lo[0]:.2f}..{hi[0]:.2f}, y {lo[1]:.2f}..{hi[1]:.2f}, z {lo[2]:.2f}..{hi[2]:.2f} m')
        if not 0.01 <= h <= 120:
            errs.append(f'lod0 is {h:.3f} m tall: metres, real size?')
        if lo[1] > 0.05:
            errs.append(f'lod0 starts {lo[1]:.2f} m above its origin: it would float (stand it on y = 0)')
        if lo[1] < -1.0:
            notes.append(f'lod0 reaches {-lo[1]:.2f} m below its origin; 0.3 to 0.5 m is enough')
        base = [p for p in pts0 if p[1] <= lo[1] + 0.5]
        bx = (min(p[0] for p in base), max(p[0] for p in base))
        bz = (min(p[2] for p in base), max(p[2] for p in base))
        length = side.get('length_m') if side else None
        if length is not None:
            if abs(lo[0]) > 0.1 or abs(hi[0] - length) > 0.05 * max(length, 1.0) + 0.1:
                errs.append(f'length_m {length}: lod0 should run x 0..{length}, it spans {lo[0]:.2f}..{hi[0]:.2f}')
        elif kind == 'building-module':
            cx = (bx[0] + bx[1]) / 2
            if abs(cx) > 0.05 + 0.1 * (bx[1] - bx[0]):
                notes.append(f'origin is {abs(cx):.2f} m to the side of the opening\'s centre')
        elif kind not in OWN_ORIGIN:
            cx, cz = (bx[0] + bx[1]) / 2, (bz[0] + bz[1]) / 2
            size = max(bx[1] - bx[0], bz[1] - bz[0])
            if math.hypot(cx, cz) > 0.1 + 0.25 * size:
                notes.append(f'origin is {math.hypot(cx, cz):.2f} m from the middle of the base; '
                             'if it is laid in runs, give length_m (x 0..length)')
        if side:
            for p in side.get('wire_points', []):
                if not all(lo[i] - 0.5 <= p[i] <= hi[i] + 0.5 for i in range(3)):
                    errs.append(f'wire point {p} is off the piece')
            # The road runs along x past a pole, so its wires spread across it (z).
            wp = side.get('wire_points', [])
            if len(wp) > 1:
                sx, sz = (max(p[i] for p in wp) - min(p[i] for p in wp) for i in (0, 2))
                if sx > sz:
                    errs.append(f'wire points spread {sx:.2f} m in x but {sz:.2f} m in z: the crossarm '
                                'should run along z, across the road (wires leave along x)')
            if abs(h - side['height_m']) > 0.15 * max(side['height_m'], 0.1):
                notes.append(f'sidecar height_m {side["height_m"]} but lod0 is {h:.2f} m')
            if abs(rad - side['radius_m']) > 0.25 * max(side['radius_m'], 0.1):
                notes.append(f'sidecar radius_m {side["radius_m"]} but lod0 is {rad:.2f} m')

    # Materials.
    for m in js.get('materials', []):
        what = f'material {m.get("name") or "(unnamed)"}'
        mode = m.get('alphaMode', 'OPAQUE')
        if mode == 'BLEND':
            errs.append(f'{what}: BLEND; use MASK with cutoff 0.5')
        elif mode == 'MASK':
            if abs(m.get('alphaCutoff', 0.5) - 0.5) > 0.01:
                notes.append(f'{what}: alphaCutoff {m.get("alphaCutoff")}, spec is 0.5')
            if not m.get('doubleSided'):
                errs.append(f'{what}: cut-out but not double-sided')
        pbr = m.get('pbrMetallicRoughness', {})
        texs = [pbr.get('baseColorTexture'), m.get('normalTexture'), pbr.get('metallicRoughnessTexture'),
                m.get('occlusionTexture'), m.get('emissiveTexture')]
        if any(t and t.get('texCoord', 0) != 0 for t in texs):
            errs.append(f'{what}: a texture reads a UV set other than 0')
        orm, occ = pbr.get('metallicRoughnessTexture'), m.get('occlusionTexture')
        if orm and occ and js['textures'][orm['index']].get('source') != js['textures'][occ['index']].get('source'):
            notes.append(f'{what}: occlusion is its own image; pack it as ORM\'s R')

    # Images.
    inside = [im for im in js.get('images', []) if 'bufferView' in im or im.get('uri', '').startswith('data:')]
    if inside:
        mb = sum(js['bufferViews'][im['bufferView']]['byteLength'] for im in inside if 'bufferView' in im) / 1e6
        errs.append(f'{len(inside)} images inside the file ({mb:.1f} MB): shared PNGs beside it, by relative URI')
    for im in js.get('images', []):
        if im in inside:
            continue
        what = f'image {im.get("name") or im.get("uri", "?")}'
        uri = im.get('uri', '')
        if not uri or os.path.isabs(uri) or '://' in uri:
            errs.append(f'{what}: wants a relative URI')
            continue
        f = os.path.normpath(os.path.join(here, uri.replace('%20', ' ')))
        if not os.path.exists(f):
            errs.append(f'{what}: {uri} not found')
            continue
        head = png_header(open(f, 'rb').read(32))
        if head is None:
            errs.append(f'{what}: not PNG')
            continue
        w, h, depth = head
        if depth != 8:
            notes.append(f'{what}: {depth} bits a channel, spec is 8')
        if w & (w - 1) or h & (h - 1):
            errs.append(f'{what}: {w}x{h}, not a power of two')
        if max(w, h) > 4096:
            errs.append(f'{what}: {w}x{h}, over 4096')
    return [f'{name}: {"FAIL" if errs else "pass"} ({kind or "kind unknown"})'] + lines, errs, notes


def main():
    files = []
    for a in sys.argv[1:]:
        files += [os.path.join(a, f) for f in sorted(os.listdir(a)) if f.endswith('.glb')] if os.path.isdir(a) else [a]
    bad = noted = 0
    for f in files:
        lines, errs, notes = check(f)
        print('\n'.join(lines))
        for e in errs:
            print('  ERROR', e)
        for n in notes:
            print('  NOTE', n)
        bad += bool(errs)
        noted += bool(notes)
    print(f'{len(files)} pieces: {len(files) - bad} pass, {bad} fail, {noted} with notes')
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
