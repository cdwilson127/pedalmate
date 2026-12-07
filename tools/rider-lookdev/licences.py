# Licence check of every MakeHuman / MPFB file the look-dev uses.
#   python -I licences.py <system assets dir> <mpfb source dir> <out.json>
# For each file: its SHA-256, and the evidence of its licence: the CC0
# statement in its own header (mhclo, mhmat, proxy, obj), the asset pack's
# "license" field for the asset it belongs to, and for the base mesh,
# targets and rig weights MPFB's LICENSE.md (assets section: CC0).
import hashlib, json, os, sys

assets, mpfb, out = sys.argv[1:4]
pack = json.load(open(os.path.join(assets, 'packs', 'makehuman_system_assets.json')))
USED = {  # asset folder -> asset names
    'skins': ['young_caucasian_male', 'young_caucasian_female'],
    'eyes': ['high-poly', 'low-poly'],
    'eyebrows': ['eyebrow001'],
    'eyelashes': ['eyelashes01'],
    'hair': ['short02', 'long01', 'ponytail01'],
    'proxymeshes': ['male1591', 'female1605'],
}


def sha(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()


def header_cc0(p):
    if not p.endswith(('.mhclo', '.mhmat', '.proxy', '.obj', '.mhpxy')):
        return None
    with open(p, 'r', errors='replace') as f:
        head = f.read(1500)
    return 'released as CC0' in head


rows = []
for folder, names in USED.items():
    for name in names:
        d = os.path.join(assets, folder, name)
        meta = pack.get(name, {})
        for root, _, files in os.walk(d):
            for fn in sorted(files):
                if fn.endswith('.thumb'):
                    continue
                p = os.path.join(root, fn)
                rows.append({'file': os.path.relpath(p, assets).replace('\\', '/'), 'asset': name,
                             'pack_license': meta.get('license'), 'pack_author': meta.get('author'),
                             'header_cc0': header_cc0(p), 'sha256': sha(p), 'bytes': os.path.getsize(p)})
lic = open(os.path.join(mpfb, 'LICENSE.md'), encoding='utf-8').read()
mpfb_cc0 = 'These assets have been released under CC0 1.0 Universal' in lic
for rel in ['src/mpfb/data/3dobjs/base.obj', 'src/mpfb/data/rigs/standard/rig.game_engine.json',
            'src/mpfb/data/rigs/standard/weights.game_engine.json']:
    p = os.path.join(mpfb, rel)
    rows.append({'file': 'mpfb2-2.0.18/' + rel, 'asset': 'MPFB data', 'pack_license': 'CC0' if mpfb_cc0 else None,
                 'header_cc0': header_cc0(p), 'sha256': sha(p), 'bytes': os.path.getsize(p)})
tdir = os.path.join(mpfb, 'src/mpfb/data/targets')
nt = sum(len(f) for _, _, f in os.walk(tdir))
rows.append({'file': 'mpfb2-2.0.18/src/mpfb/data/targets/ (%d files)' % nt, 'asset': 'MPFB targets',
             'pack_license': 'CC0' if mpfb_cc0 else None, 'header_cc0': None, 'sha256': '', 'bytes': 0})
bad = [r for r in rows if r['pack_license'] != 'CC0' or r['header_cc0'] is False]
json.dump({'files': rows, 'not_cc0': bad}, open(out, 'w'), indent=1)
print(len(rows), 'files;', len(bad), 'without CC0 evidence')
for r in bad:
    print('  CHECK', r['file'], r['pack_license'], r['header_cc0'])
