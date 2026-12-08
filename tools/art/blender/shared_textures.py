"""Store each texture once, beside the kits, instead of inside every .glb.

  python shared_textures.py <glb dir> [<textures dir>]

Moves every picture embedded in the .glb files out to the textures folder
(default: <glb dir>/../textures) and points the model at it by relative URI,
e.g. ../textures/rainforest-bark-real-albedo-3fa2c1d0.png. A file is named
after the picture plus the first 8 hex digits of its SHA-256, so pieces that
use the same picture share one file, and a picture that changes gets a new
name instead of overwriting one that other models still use. Then pictures
no .glb uses any more are deleted (only files named that way, so pointing it
at a source textures folder deletes nothing).

Last, beside each tiling set's pictures (<set>-albedo-<hash>.png and the
rest), it writes <set>.json, {"metres_per_tile": m}, as the renderer's asset
spec asks: the real size one tile of the picture shows, from `metres` in
textures/kits.json and materials.json (set `weatherboard-real` is material
`weatherboard`).

kit_common.export_piece calls share_textures, prune and tile_sets after
every export. No Blender needed: plain Python, standard library only.
"""

import hashlib
import json
import os
import re
import struct
import sys

NAMED = re.compile(r'-[0-9a-f]{8}\.(png|jpg)$')
SET = re.compile(r'^(.+)-albedo-[0-9a-f]{8}\.png$')
CONFIGS = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'textures')
EXT = {'image/png': 'png', 'image/jpeg': 'jpg'}


def read(path):
    raw = open(path, 'rb').read()
    jl = struct.unpack('<I', raw[12:16])[0]
    js = json.loads(raw[20:20 + jl])
    binary = b''
    if len(raw) > 20 + jl:
        bl = struct.unpack('<I', raw[20 + jl:24 + jl])[0]
        binary = raw[28 + jl:28 + jl + bl]
    return js, binary


def write(path, js, binary):
    j = json.dumps(js, separators=(',', ':')).encode()
    j += b' ' * (-len(j) % 4)
    body = struct.pack('<I4s', len(j), b'JSON') + j
    if binary:
        binary += b'\0' * (-len(binary) % 4)
        body += struct.pack('<I4s', len(binary), b'BIN\0') + binary
    with open(path + '.part', 'wb') as f:
        f.write(struct.pack('<4sII', b'glTF', 2, 12 + len(body)) + body)
    os.replace(path + '.part', path)


def share_textures(path, tex_dir):
    """Move the .glb's embedded pictures to tex_dir; returns how many moved."""
    js, binary = read(path)
    rel = os.path.relpath(tex_dir, os.path.dirname(os.path.abspath(path))).replace(os.sep, '/')
    os.makedirs(tex_dir, exist_ok=True)
    gone = set()
    for i, im in enumerate(js.get('images', [])):
        if 'bufferView' not in im:
            continue
        v = js['bufferViews'][im['bufferView']]
        data = binary[v.get('byteOffset', 0):v.get('byteOffset', 0) + v['byteLength']]
        stem = re.sub(r'[^a-z0-9]+', '-', (im.get('name') or f'image-{i}').lower()).strip('-')
        name = f'{stem}-{hashlib.sha256(data).hexdigest()[:8]}.{EXT[im.get("mimeType", "image/png")]}'
        f = os.path.join(tex_dir, name)
        if not os.path.exists(f):
            with open(f + '.part', 'wb') as out:
                out.write(data)
            os.replace(f + '.part', f)
        gone.add(im.pop('bufferView'))
        im['uri'] = f'{rel}/{name}'
    if not gone:
        return 0
    # Repack the binary without the pictures; the views left keep their
    # bytes and order, each at a 4-byte boundary.
    keep = [k for k in range(len(js['bufferViews'])) if k not in gone]
    new_index = {old: new for new, old in enumerate(keep)}
    packed, views = bytearray(), []
    for old in keep:
        v = dict(js['bufferViews'][old])
        start = v.get('byteOffset', 0)
        packed += b'\0' * (-len(packed) % 4)
        v['byteOffset'] = len(packed)
        packed += binary[start:start + v['byteLength']]
        views.append(v)
    js['bufferViews'] = views
    for a in js.get('accessors', []):
        if 'bufferView' in a:
            a['bufferView'] = new_index[a['bufferView']]
        for part in ('indices', 'values'):
            if part in a.get('sparse', {}):
                a['sparse'][part]['bufferView'] = new_index[a['sparse'][part]['bufferView']]
    packed += b'\0' * (-len(packed) % 4)
    js['buffers'][0]['byteLength'] = len(packed)
    write(path, js, bytes(packed))
    return len(gone)


def prune(glb_dir, tex_dir):
    """Delete pictures in tex_dir that no .glb in glb_dir uses; returns how many."""
    used = set()
    for g in os.listdir(glb_dir):
        if g.endswith('.glb'):
            with open(os.path.join(glb_dir, g), 'rb') as f:
                head = f.read(20)
                js = json.loads(f.read(struct.unpack('<I', head[12:16])[0]))
            for im in js.get('images', []):
                if 'uri' in im:
                    used.add(os.path.normcase(os.path.normpath(os.path.join(glb_dir, im['uri']))))
    n = 0
    for t in os.listdir(tex_dir):
        p = os.path.join(tex_dir, t)
        if NAMED.search(t) and os.path.normcase(os.path.normpath(p)) not in used:
            os.remove(p)
            n += 1
    return n


def tile_sizes():
    """{set: metres one tile shows} for every tiling material in the texture
    configs that gives `metres`."""
    out = {}
    for c in ('materials.json', 'kits.json'):
        p = os.path.join(CONFIGS, c)
        if os.path.exists(p):
            for k, v in json.load(open(p, encoding='utf-8'))['materials'].items():
                if v.get('tile') and 'metres' in v:
                    out[f'{k}-real'] = v['metres']
    return out


def tile_sets(tex_dir, sizes=None):
    """Write <set>.json beside each tiling set in tex_dir and delete it for a
    set whose pictures are gone; returns how many sets have one."""
    sizes = tile_sizes() if sizes is None else sizes
    names = os.listdir(tex_dir)
    here = {m.group(1) for m in map(SET.match, names) if m}
    n = 0
    for s in sizes:
        p = os.path.join(tex_dir, s + '.json')
        if s in here:
            body = json.dumps({'metres_per_tile': sizes[s]}) + '\n'
            if not os.path.exists(p) or open(p, encoding='utf-8').read() != body:
                with open(p, 'w', encoding='utf-8', newline='\n') as f:
                    f.write(body)
            n += 1
        elif s + '.json' in names:
            os.remove(p)
    return n


def main():
    glb_dir = sys.argv[1]
    tex_dir = sys.argv[2] if len(sys.argv) > 2 else os.path.join(glb_dir, '..', 'textures')
    moved = 0
    for g in sorted(os.listdir(glb_dir)):
        if g.endswith('.glb'):
            moved += share_textures(os.path.join(glb_dir, g), tex_dir)
    dropped = prune(glb_dir, tex_dir)
    sets = tile_sets(tex_dir)
    size = lambda d, ext: sum(os.path.getsize(os.path.join(d, f)) for f in os.listdir(d) if f.endswith(ext))
    print(f'{moved} pictures moved out, {dropped} unused deleted, {sets} tiling sets with their size; '
          f'models {size(glb_dir, ".glb") / 1e6:.1f} MB, textures {size(tex_dir, "") / 1e6:.1f} MB '
          f'in {len(os.listdir(tex_dir))} files')


if __name__ == '__main__':
    main()
