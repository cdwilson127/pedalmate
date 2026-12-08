"""Check the kits' .glb files against the format the GPU renderer reads.

  python check_glb.py <glb dir or files...>

Per file: the nodes (<name>-lod0, -lod1, -lod2 and, for most, -card), their
triangles, each material's textures (albedo sRGB, normal, one ORM image for
occlusion and metallic-roughness), alpha mode, diffuse transmission, and the
range of the wind data in COLOR_0. Fails on what a strict loader refuses:
texCoord below 0, KHR_texture_transform, required extensions, missing LOD
nodes, or a COLOR_0 outside 0..1.
"""

import json
import os
import struct
import sys

COMP = {5120: ('b', 1), 5121: ('B', 1), 5122: ('h', 2), 5123: ('H', 2), 5125: ('I', 4), 5126: ('f', 4)}
WIDTH = {'SCALAR': 1, 'VEC2': 2, 'VEC3': 3, 'VEC4': 4}


def load(path):
    raw = open(path, 'rb').read()
    assert raw[:4] == b'glTF', 'not a glb'
    jl = struct.unpack('<I', raw[12:16])[0]
    js = json.loads(raw[20:20 + jl])
    bl = struct.unpack('<I', raw[20 + jl:24 + jl])[0]
    return js, raw[28 + jl:28 + jl + bl]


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


def check(path):
    js, binary = load(path)
    name = os.path.basename(path)[:-4]
    errs = []
    if js.get('extensionsRequired'):
        errs.append(f'extensionsRequired {js["extensionsRequired"]}')
    if 'KHR_texture_transform' in js.get('extensionsUsed', []):
        errs.append('KHR_texture_transform used')
    text = json.dumps(js)
    if '"texCoord": -' in text:
        errs.append('texCoord below 0')
    nodes = {n.get('name'): n for n in js.get('nodes', [])}
    for k in ('lod0', 'lod1', 'lod2'):
        if f'{name}-{k}' not in nodes:
            errs.append(f'no node {name}-{k}')
    lines = [f'{name}: nodes {sorted(nodes)}  extensions {js.get("extensionsUsed", [])}']
    for nn, n in sorted(nodes.items()):
        if 'mesh' not in n:
            continue
        tris, wind = 0, None
        for p in js['meshes'][n['mesh']]['primitives']:
            tris += (js['accessors'][p['indices']]['count'] if 'indices' in p else js['accessors'][p['attributes']['POSITION']]['count']) // 3
            if 'COLOR_0' in p['attributes']:
                c = accessor(js, binary, p['attributes']['COLOR_0'])
                lo = [min(x[i] for x in c) for i in range(3)]
                hi = [max(x[i] for x in c) for i in range(3)]
                wind = (lo, hi) if wind is None else ([min(a, b) for a, b in zip(wind[0], lo)], [max(a, b) for a, b in zip(wind[1], hi)])
        w = '' if wind is None else '  wind R %.2f..%.2f G %.2f..%.2f B %.2f..%.2f' % (wind[0][0], wind[1][0], wind[0][1], wind[1][1], wind[0][2], wind[1][2])
        if wind and (min(wind[0]) < -1e-4 or max(wind[1]) > 1 + 1e-4):
            errs.append(f'{nn}: COLOR_0 outside 0..1')
        lines.append(f'  {nn}: {tris:,} triangles{w}')
    for m in js.get('materials', []):
        pbr = m.get('pbrMetallicRoughness', {})
        img = lambda t: js['images'][js['textures'][t['index']]['source']].get('name', '?') if t else '-'
        bits = [f'base {img(pbr.get("baseColorTexture"))}', f'normal {img(m.get("normalTexture"))}',
                f'mr {img(pbr.get("metallicRoughnessTexture"))}', f'occ {img(m.get("occlusionTexture"))}']
        if 'baseColorFactor' in pbr:
            bits.append('tint %s' % ','.join(f'{x:.2f}' for x in pbr['baseColorFactor'][:3]))
        if m.get('alphaMode'):
            bits.append(f'{m["alphaMode"]} {m.get("alphaCutoff", "")}')
        if 'KHR_materials_diffuse_transmission' in m.get('extensions', {}):
            bits.append('transmission')
        if pbr.get('metallicRoughnessTexture') and m.get('occlusionTexture') and \
                pbr['metallicRoughnessTexture']['index'] != m['occlusionTexture']['index']:
            bits.append('ORM NOT PACKED')
        lines.append(f'  material {m.get("name")}: ' + '; '.join(bits))
    return lines, errs


def main():
    files = []
    for a in sys.argv[1:]:
        files += [os.path.join(a, f) for f in sorted(os.listdir(a)) if f.endswith('.glb')] if os.path.isdir(a) else [a]
    bad = 0
    for f in files:
        lines, errs = check(f)
        print('\n'.join(lines))
        for e in errs:
            print('  ERROR', e)
        bad += bool(errs)
    print(f'{len(files)} files, {bad} with errors')
    sys.exit(1 if bad else 0)


main()
