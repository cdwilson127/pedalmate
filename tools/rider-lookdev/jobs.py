# Writes the look-dev jobs (one picture each) as JSON for rig.sh.
#   python -I jobs.py <jobs dir> [name prefix ...]
# Rows of choices are one picture each, a rider per tile; rows.json says
# what each tile is (the page's captions).
import json, math, os, sys

OUT = 'C:/pedalmate-art/rider/out/'
JOBS = {}
ROWS = {}
HEAD = [0.36679, 0.00602, 1.46848]   # today's head bone, Blender space
APP_FOV = math.radians(55)           # the ride camera's vertical field of view

# The kit for every picture: blue jersey, white helmet, socks and shoes.
KIT = [[0.03, 0.1, 0.42], [0.86, 0.86, 0.88], [0.022, 0.022, 0.026], [0.82, 0.82, 0.82], [0.86, 0.86, 0.87]]
BASE = {'tone': 't3', 'hair': 'short02', 'hair_col': 'dark', 'sex': 1.0, 'age': 0.48}


def job(name, camera, riders, **kw):
    j = {'out': OUT + name + '.png', 'camera': camera, 'riders': riders}
    j.update(kw)
    JOBS[name] = j


def head(**kw):
    h = dict(BASE)
    h.update(kw)
    return h


def row(name, tiles, *, yaw=0.6, helmet=True, tile=0.62, px=420, ground='studio', z=None, bike=False,
        samples=64, tall=1.0):
    """A row of riders, heads side by side, seen square on by a long lens
    (no perspective, so every tile is framed the same)."""
    n = len(tiles)
    riders = []
    for i, (cap, spec) in enumerate(tiles):
        r = {'kind': spec.pop('kind', 'new'), 'kit': KIT, 'helmet': spec.pop('helmet', helmet),
             'bike': bike, 'pivot': 'head', 'yaw': yaw, 'offset': [0, (i - (n - 1) / 2) * tile, HEAD[2]],
             'head': spec, 'lod': spec.pop('lod', 'full')}
        riders.append(r)
    zc = HEAD[2] - 0.05 if z is None else z
    job(name, {'loc': [6, 0, zc], 'look': [0, 0, zc], 'ortho': n * tile}, riders,
        res=[n * px, int(px * tall)], samples=samples, ground=ground)
    ROWS[name] = [c for c, _ in tiles]


# 1. Today vs new: same kit, same pose (seated, hands on the hoods).
VIEWS = {
    # the ride camera behind the rider: 5 m back, as high as a rider's eyes
    'behind': ({'loc': [-5.0, 0.6, 1.9], 'look': [0.6, 0.0, 1.0], 'vfov': APP_FOV}, 'road', [1280, 720]),
    'side': ({'loc': [0.25, 4.2, 1.0], 'look': [0.25, 0.0, 0.95], 'vfov': 0.5}, 'road', [1280, 720]),
    'front34': ({'loc': [3.4, -2.3, 1.55], 'look': [0.35, 0.0, 1.1], 'vfov': 0.45}, 'road', [1280, 720]),
    # Settings' preview: 4.4 m from the middle of rider and bike, 0.5 rad lens
    'preview': ({'loc': [0.05 + 4.4 * math.sin(0.8), -4.4 * math.cos(0.8), 0.76 + 0.5],
                 'look': [0.05, 0.0, 0.76], 'vfov': 0.5}, 'studio', [960, 720]),
}
for v, (cam, ground, res) in VIEWS.items():
    for k in ('today', 'new'):
        job(f'cmp-{v}-{k}', cam, [{'kind': k, 'kit': KIT, 'head': head()}], res=res, samples=96, ground=ground)

# 2. Choices.
row('row-skin', [(f'Tone {i}', head(tone=f't{i}')) for i in range(1, 9)])

HAIRS = [('Short', 'short02'), ('Long', 'long01'), ('Ponytail', 'ponytail01'), ('Bun', 'bun'), ('Buzz cut', 'buzz')]
row('row-hair-helmet', [(c, head(hair=h, sex=0.0 if h in ('long01', 'ponytail01', 'bun') else 1.0)) for c, h in HAIRS],
    yaw=math.pi - 0.75, tile=0.7)
row('row-hair-preview', [(c, head(hair=h, helmet=False, sex=0.0 if h in ('long01', 'ponytail01', 'bun') else 1.0))
                         for c, h in HAIRS], tile=0.7, tall=1.1, z=HEAD[2] - 0.02)
row('row-haircol', [(c.capitalize(), head(hair='long01', sex=0.0, hair_col=c, helmet=False))
                    for c in ('black', 'dark', 'brown', 'auburn', 'blonde', 'grey')], tile=0.7, tall=1.1, z=HEAD[2] - 0.02)

FACES = [
    ('A: young, oval face', dict(age=0.45, targets={'head-oval': 0.4})),
    ('B: square jaw', dict(age=0.55, targets={'head-square': 0.6, 'chin-width-incr': 0.5, 'chin-prominent-incr': 0.3})),
    ('C: long face, strong nose', dict(age=0.6, targets={'head-scale-vert-incr': 0.35, 'nose-scale-vert-incr': 0.5,
                                                          'nose-hump-incr': 0.6, 'nose-scale-depth-incr': 0.3})),
    ('D: older, lean', dict(age=0.82, targets={'l-cheek-volume-decr': 0.5, 'r-cheek-volume-decr': 0.5,
                                                'head-fat-decr': 0.3})),
    ('E: round, full cheeks', dict(age=0.5, targets={'head-round': 0.5, 'l-cheek-volume-incr': 0.5,
                                                      'r-cheek-volume-incr': 0.5, 'head-fat-incr': 0.3})),
    ('F: young, narrow face', dict(sex=0.0, hair='ponytail01', age=0.45,
                                   targets={'head-oval': 0.3, 'nose-scale-horiz-decr': 0.3})),
    ('G: high cheekbones, low brow', dict(sex=0.0, hair='ponytail01', age=0.6,
                                          targets={'l-cheek-bones-incr': 0.6, 'r-cheek-bones-incr': 0.6,
                                                   'eyebrows-trans-down': 0.4, 'chin-prominent-incr': 0.2})),
    ('H: older, broad face', dict(sex=0.0, hair='ponytail01', age=0.8,
                                  targets={'head-round': 0.3, 'head-scale-horiz-incr': 0.3})),
]
row('row-faces', [(c, head(**s)) for c, s in FACES])
row('row-sliders', [
    ('Jaw: narrow', head(targets={'chin-width-decr': 1.0, 'head-triangular': 0.5})),
    ('Jaw: wide', head(targets={'chin-width-incr': 1.0, 'head-square': 0.8})),
    ('Nose: small', head(targets={'nose-scale-horiz-decr': 0.8, 'nose-scale-vert-decr': 0.8, 'nose-scale-depth-decr': 0.8})),
    ('Nose: large', head(targets={'nose-scale-horiz-incr': 0.8, 'nose-scale-vert-incr': 0.8, 'nose-scale-depth-incr': 0.8})),
    ('Age: 18', head(age=0.43)),
    ('Age: 70', head(age=0.85)),
])
row('row-facial', [(c, head(facial=f)) for c, f in
                   (('None', 'none'), ('Stubble', 'stubble'), ('Short beard', 'short'), ('Full beard', 'full'),
                    ('Moustache', 'moustache'))])
row('row-eyewear', [(c, head(eyewear=e, tint=t)) for c, e, t in
                    (('None', 'none', 'smoke'), ('Wrap, smoke', 'wrap', 'smoke'), ('Wrap, blue mirror', 'wrap', 'blue'),
                     ('Wrap, amber', 'wrap', 'amber'), ('Round, smoke', 'round', 'smoke'),
                     ('Round, blue mirror', 'round', 'blue'), ('Round, amber', 'round', 'amber'))])

# Faces at riding distance: four presets riding two by two, seen as they
# pass, through the ride camera's lens.
bunch = []
for i, (c, s) in enumerate(FACES[:4]):
    bunch.append({'kind': 'new', 'kit': KIT, 'head': head(**s), 'offset': [-(i // 2) * 2.2, (i % 2) * 0.9 - 0.45, 0]})
job('ride-pass', {'loc': [7.5, -3.5, 1.6], 'look': [-1.0, 0.0, 1.1], 'vfov': APP_FOV}, bunch, res=[1280, 720], samples=96)
job('ride-behind', {'loc': [-8.0, 0.4, 1.9], 'look': [0.0, 0.0, 1.0], 'vfov': APP_FOV},
    [{'kind': 'new', 'kit': KIT, 'head': head(hair=h, sex=0.0 if h != 'short02' else 1.0),
      'offset': [-(i // 2) * 2.2, (i % 2) * 0.9 - 0.45, 0]}
     for i, h in enumerate(('ponytail01', 'short02', 'bun', 'long01'))], res=[1280, 720], samples=96)

# 3. Detail levels.
row('row-lod', [('Full', head(lod='full')), ('Middle', head(lod='mid')), ('Far (today\'s coarse body)', head(lod='far'))],
    yaw=0.6, tile=1.0, px=520, tall=1.5, z=HEAD[2] - 0.15)
for d in (15, 50):
    # today's (left) and the new rider (right) side by side, from behind
    lod_new = 'full' if d == 15 else 'far'
    lod_old = 'full' if d == 15 else 'coarse'
    half = math.tan(APP_FOV / 2) * d
    w = 0.08 if d == 50 else 0.2
    job(f'far-{d}', {'loc': [-d, 0.0, 1.9], 'look': [0.0, 0.0, 1.0 + 0.9 * (1 - d / 60)], 'vfov': APP_FOV},
        [{'kind': 'today', 'lod': lod_old, 'kit': KIT, 'offset': [0, 0.6, 0]},
         {'kind': 'new', 'lod': lod_new, 'kit': KIT, 'head': head(hair='ponytail01', sex=0.0), 'offset': [0, -0.6, 0]}],
        res=[1280, 720], samples=96, border=[0.5 - w, 0.42 - w * 0.9, 0.5 + w, 0.42 + w * 1.3])

if __name__ == '__main__':
    d = sys.argv[1]
    want = sys.argv[2:]
    os.makedirs(d, exist_ok=True)
    for n, j in JOBS.items():
        if not want or any(n.startswith(w) for w in want):
            with open(os.path.join(d, n + '.json'), 'w') as f:
                json.dump(j, f, indent=1)
            print(n)
    with open(os.path.join(d, 'rows.json'), 'w') as f:
        json.dump(ROWS, f, indent=1)
