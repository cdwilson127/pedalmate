"""Jungle kit: two palms (coconut and nikau), a tree fern, a banana, a
buttress-root canopy tree, vines, and three undergrowth clumps (broadleaf,
fern and shrub). Near-real: bark and leaf pictures from the image model,
leaves on bent strips and cards with cut-out edges.

Each builder takes (lod, seed, name): lod 0 full, 1 lighter, 2 far;
kits.py adds the far card, exports and counts them.
"""

import math
import random

from mathutils import Vector

import kit_common as K

Z = Vector((0, 0, 1))
GREEN = (0.18, 0.32, 0.1)


def mats():
    leaf = dict(alpha=True, two_sided=True, leaf=True, normal=0.0)
    return dict(
        palm_trunk=K.mat('palm-trunk', 'palm-trunk', None, tile=1.0, rough=0.85, normal=1.0, fallback=(0.4, 0.36, 0.3)),
        nikau_trunk=K.mat('nikau-trunk', 'palm-trunk', (0.82, 0.88, 0.78), tile=0.8, rough=0.7, normal=1.0,
                          fallback=(0.42, 0.45, 0.38)),
        fern_trunk=K.mat('fern-trunk', 'fern-trunk', None, tile=0.7, rough=0.95, normal=1.0, fallback=(0.2, 0.13, 0.08)),
        bark=K.mat('rainforest-bark', 'rainforest-bark', None, tile=1.6, rough=0.85, normal=1.0, fallback=(0.45, 0.43, 0.38)),
        liana=K.mat('liana', 'rainforest-bark', (0.62, 0.52, 0.42), tile=0.6, rough=0.9, fallback=(0.3, 0.25, 0.2)),
        banana_stem=K.mat('banana-stem', 'banana-stem', None, tile=1.0, rough=0.6, fallback=(0.3, 0.38, 0.15)),
        frond=K.mat('palm-frond', 'palm-frond', None, rough=0.55, fallback=GREEN, **leaf),
        nikau=K.mat('nikau-frond', 'palm-frond', (0.85, 1.0, 0.8), rough=0.5, fallback=GREEN, **leaf),
        frond_dead=K.mat('palm-frond-dead', 'palm-frond', (0.95, 0.62, 0.3), rough=0.85, alpha=True, two_sided=True,
                         normal=0.0, fallback=(0.45, 0.32, 0.18)),
        fern=K.mat('fern-frond', 'fern-frond', None, rough=0.6, fallback=GREEN, **leaf),
        fern_dead=K.mat('fern-frond-dead', 'fern-frond', (0.75, 0.5, 0.3), rough=0.9, alpha=True, two_sided=True,
                        normal=0.0, fallback=(0.35, 0.22, 0.12)),
        banana=K.mat('banana-leaf', 'banana-leaf', None, rough=0.45, fallback=(0.25, 0.45, 0.12), **leaf),
        banana_dead=K.mat('banana-leaf-dead', 'banana-leaf', (0.85, 0.6, 0.3), rough=0.8, alpha=True, two_sided=True,
                          normal=0.0, fallback=(0.45, 0.35, 0.18)),
        leaves=K.mat('jungle-leaves', 'jungle-leaves', None, rough=0.5, fallback=GREEN, **leaf),
        vine=K.mat('vine-leaves', 'vine-leaves', None, rough=0.5, fallback=GREEN, **leaf),
        taro=K.mat('taro-leaf', 'taro-leaf', None, rough=0.45, fallback=(0.2, 0.4, 0.12), **leaf),
        crownshaft=K.paint('crownshaft', (0.2, 0.3, 0.14), rough=0.3),
        stalk=K.paint('stalk', (0.25, 0.3, 0.12), rough=0.5),
        coconut=K.paint('coconut', (0.3, 0.34, 0.1), rough=0.45),
        fruit=K.paint('banana-fruit', (0.38, 0.52, 0.12), rough=0.45),
        bell=K.paint('banana-bell', (0.32, 0.06, 0.1), rough=0.4),
        berries=K.paint('nikau-berries', (0.55, 0.07, 0.05), rough=0.35),
        koru=K.paint('koru', (0.32, 0.36, 0.16), rough=0.6),
    )


def arch(base, yaw, rise, length, droop, segs):
    """Points along an arching stem: out toward yaw at `rise` above level,
    falling away by droop x length^2 at the tip."""
    d = Vector((math.cos(yaw), math.sin(yaw), 0))
    pts = []
    for k in range(segs + 1):
        s = length * k / segs
        pts.append(base + d * (s * math.cos(rise)) + Z * (s * math.sin(rise) - droop * s * s))
    return pts


def frond(me, base, yaw, rise, length, width, droop, mat, segs, fold=-0.15, start=0.06):
    """A frond or long leaf as a strip along an arching stem, narrow at the
    base and the tip."""
    pts = arch(base, yaw, rise, length, droop, segs)
    ws = [width * max(0.04, math.sin(math.pi * min(1.0, start + (1 - start) * k / segs)) ** 0.6) for k in range(segs + 1)]
    me.ribbon(pts, ws, mat, hint=Z, fold=fold)
    return pts


def trunk_path(h, rings, lean, lean_yaw, wobble, r):
    pts = []
    for k in range(rings + 1):
        t = k / rings
        off = lean * t ** 1.8
        w = wobble * math.sin(t * 7.0 + r.uniform(0, 0.01))
        pts.append(Vector((math.cos(lean_yaw) * off + w * 0.3, math.sin(lean_yaw) * off - w * 0.2, h * t)))
    return pts


# ---------------------------------------------------------------- palms

def palm_coconut(lod, seed, name):
    """Coconut palm: slender ringed trunk leaning and curving, a crown of
    long arching fronds, coconuts, a dead frond or two hanging."""
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    h = r.uniform(9.0, 11.0)
    lean, lean_yaw = r.uniform(1.4, 2.4), r.uniform(0, 2 * math.pi)
    rings, sides = {0: 18, 1: 8, 2: 4}[lod], {0: 10, 1: 6, 2: 4}[lod]
    path = trunk_path(h, rings, lean, lean_yaw, 0.0, r)
    radii = [0.19 - 0.06 * (k / rings) + 0.14 * max(0.0, 0.1 - k / rings) / 0.1 for k in range(rings + 1)]
    me.tube(path, radii, sides, m['palm_trunk'], cap=True)
    top = path[-1] + Z * 0.15
    nf, segs = {0: 18, 1: 11, 2: 7}[lod], {0: 10, 1: 5, 2: 3}[lod]
    for i in range(nf):
        yaw = 2 * math.pi * (i + r.uniform(-0.3, 0.3)) / nf
        tier = i % 3
        rise = math.radians(r.uniform(40, 62) - tier * 18)
        frond(me, top, yaw, rise, r.uniform(4.0, 5.2), r.uniform(1.3, 1.7) * (1.15 if lod == 2 else 1.0),
              r.uniform(0.12, 0.2), m['frond'], segs, fold=-0.2)
    if lod < 2:
        for i in range(2 if lod == 0 else 1):
            frond(me, top - Z * 0.2, r.uniform(0, 6.28), math.radians(r.uniform(-80, -65)), r.uniform(2.6, 3.4), 1.0,
                  0.0, m['frond_dead'], 3, fold=-0.3)
        for i in range(7 if lod == 0 else 4):
            a = 2 * math.pi * i / 7 + r.uniform(-0.3, 0.3)
            c = top + Vector((math.cos(a) * 0.22, math.sin(a) * 0.22, -0.35 - r.uniform(0, 0.25)))
            me.blob(c, 0.14, m['coconut'], subdiv=1 if lod == 0 else 0, scale=(1, 1, 1.15))
    return me.finish()


def palm_nikau(lod, seed, name):
    """Nikau, New Zealand's own palm: straight ringed trunk, a swollen green
    crownshaft, stiff fronds held up like a feather duster, red berries."""
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    h = r.uniform(5.5, 7.5)
    rings, sides = {0: 12, 1: 6, 2: 3}[lod], {0: 10, 1: 6, 2: 4}[lod]
    path = trunk_path(h, rings, r.uniform(0.1, 0.4), r.uniform(0, 6.28), 0.0, r)
    me.tube(path, [0.15 - 0.03 * k / rings for k in range(rings + 1)], sides, m['nikau_trunk'])
    top = path[-1]
    cs = {0: [0.13, 0.19, 0.23, 0.23, 0.2, 0.15, 0.1], 1: [0.13, 0.23, 0.2, 0.1], 2: [0.15, 0.22, 0.1]}[lod]
    cpath = [top + Z * (1.2 * k / (len(cs) - 1)) for k in range(len(cs))]
    me.tube(cpath, cs, sides, m['crownshaft'], cap=True)
    tip = cpath[-1]
    nf, segs = {0: 11, 1: 8, 2: 6}[lod], {0: 8, 1: 4, 2: 3}[lod]
    for i in range(nf):
        yaw = 2 * math.pi * (i + r.uniform(-0.25, 0.25)) / nf
        frond(me, tip, yaw, math.radians(r.uniform(52, 76)), r.uniform(2.8, 3.6), r.uniform(0.9, 1.15),
              r.uniform(0.03, 0.07), m['nikau'], segs, fold=0.06)
    if lod < 2:
        for i in range(3 if lod == 0 else 2):
            a = r.uniform(0, 6.28)
            base = top + Vector((math.cos(a) * 0.14, math.sin(a) * 0.14, -0.05))
            stalk = arch(base, a, math.radians(-30), 0.55, 0.3, 3)
            me.tube(stalk, [0.02, 0.018, 0.015, 0.012], 4, m['stalk'])
            for k in range(8 if lod == 0 else 3):
                c = stalk[-1] + Vector((r.uniform(-0.12, 0.12), r.uniform(-0.12, 0.12), r.uniform(-0.25, 0.05)))
                me.blob(c, 0.035, m['berries'], subdiv=0)
    return me.finish()


# ---------------------------------------------------------------- tree fern

def tree_fern(lod, seed, name):
    """Tree fern (mamaku / ponga): fibrous trunk, a wide crown of arching
    fronds, a skirt of old brown fronds, and koru unfurling at the top."""
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    h = r.uniform(4.0, 6.0)
    rings, sides = {0: 10, 1: 5, 2: 3}[lod], {0: 10, 1: 6, 2: 4}[lod]
    path = trunk_path(h, rings, r.uniform(0.2, 0.6), r.uniform(0, 6.28), 0.05, r)
    me.tube(path, [0.2 - 0.04 * k / rings + 0.08 * max(0, 0.15 - k / rings) for k in range(rings + 1)], sides,
            m['fern_trunk'], cap=True)
    top = path[-1] + Z * 0.05
    nf, segs = {0: 16, 1: 10, 2: 7}[lod], {0: 9, 1: 5, 2: 3}[lod]
    for i in range(nf):
        yaw = 2 * math.pi * (i + r.uniform(-0.3, 0.3)) / nf
        frond(me, top, yaw, math.radians(r.uniform(18, 48)), r.uniform(2.6, 3.4) * (1.08 if lod == 2 else 1),
              r.uniform(0.85, 1.1), r.uniform(0.09, 0.15), m['fern'], segs, fold=0.08, start=0.1)
    if lod < 2:
        for i in range(8 if lod == 0 else 5):
            yaw = 2 * math.pi * i / (8 if lod == 0 else 5) + r.uniform(-0.3, 0.3)
            base = top - Z * 0.15 + Vector((math.cos(yaw) * 0.15, math.sin(yaw) * 0.15, 0))
            frond(me, base, yaw, math.radians(r.uniform(-86, -72)), r.uniform(1.6, 2.3), 0.7, 0.0, m['fern_dead'],
                  3, fold=0.2)
    if lod == 0:
        for i in range(3):
            a = r.uniform(0, 6.28)
            d = Vector((math.cos(a), math.sin(a), 0))
            pts = []
            for k in range(12):
                t = k / 11
                rad = 0.22 * (1 - t * 0.85)
                ang = t * 1.8 * math.pi
                pts.append(top + d * (0.08 + rad * math.sin(ang)) + Z * (0.15 + 0.35 * t + rad * (1 - math.cos(ang)) * 0.5))
            me.tube(pts, [0.025 * (1 - 0.6 * k / 11) for k in range(12)], 5, m['koru'])
    return me.finish()


# ---------------------------------------------------------------- banana

def banana(lod, seed, name):
    """Banana clump: a main stem and suckers, broad paddle leaves (torn at
    the edges by the wind), a hanging bunch with its purple bell."""
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    stems = [(Vector((0, 0, 0)), r.uniform(2.6, 3.2), {0: 8, 1: 5, 2: 4}[lod], True),
             (Vector((0.6, 0.35, 0)), r.uniform(1.3, 1.8), {0: 5, 1: 3, 2: 0}[lod], False),
             (Vector((-0.45, 0.5, 0)), r.uniform(0.9, 1.3), {0: 4, 1: 0, 2: 0}[lod], False)]
    sides = {0: 9, 1: 6, 2: 4}[lod]
    segs = {0: 8, 1: 4, 2: 3}[lod]
    for base, h, nleaf, main in stems:
        if nleaf == 0:
            continue
        rad = 0.15 if main else 0.09
        me.tube([base, base + Vector((0.03, 0.02, h * 0.5)), base + Vector((0.05, 0, h))],
                [rad, rad * 0.85, rad * 0.7], sides, m['banana_stem'])
        top = base + Vector((0.05, 0, h))
        for i in range(nleaf):
            yaw = 2 * math.pi * (i + r.uniform(-0.3, 0.3)) / nleaf
            young = i < 2
            rise = math.radians(r.uniform(65, 80) if young else r.uniform(30, 55))
            pet = arch(top, yaw, math.radians(70), 0.45 if main else 0.3, 0.1, 2)
            if lod < 2:
                me.tube(pet, [0.04, 0.03, 0.025], 4, m['banana_stem'])
            ln = r.uniform(1.8, 2.4) * (1 if main else 0.65)
            frond(me, pet[-1], yaw, rise, ln, r.uniform(0.55, 0.68) * (1 if main else 0.7),
                  r.uniform(0.08, 0.2), m['banana'], segs, fold=-0.1, start=0.12)
        if main and lod == 0:
            frond(me, top - Z * 0.4, r.uniform(0, 6.28), math.radians(-70), 1.6, 0.5, 0.0, m['banana_dead'], 3, fold=-0.2)
        if main and lod < 2:
            a = r.uniform(0, 6.28)
            stalk = arch(top, a, math.radians(20), 0.9, 0.8, 5)
            me.tube(stalk, [0.035] * 6, 5, m['stalk'])
            mid = stalk[2]
            if lod == 0:
                for k in range(36):
                    ring = k // 9
                    ang = 2 * math.pi * (k % 9) / 9
                    c = mid + Vector((math.cos(ang) * 0.11, math.sin(ang) * 0.11, -0.12 * ring))
                    out = Vector((math.cos(ang), math.sin(ang), 0))
                    me.tube([c, c + out * 0.08 + Z * 0.06, c + out * 0.1 + Z * 0.15], [0.022, 0.024, 0.014], 5, m['fruit'])
            else:
                me.blob(mid - Z * 0.18, 0.22, m['fruit'], subdiv=1, scale=(1, 1, 1.4))
            end = stalk[-1]
            me.tube([end, end - Z * 0.12, end - Z * 0.3], [0.07, 0.08, 0.01], 6, m['bell'])
    return me.finish()


# ---------------------------------------------------------------- the canopy tree

def leaf_clump(me, c, radius, n, size, mat, r, flat=0.5):
    """Leaf cards over a flattened dome: a lump of crown."""
    for k in range(n):
        a = r.uniform(0, 2 * math.pi)
        e = r.uniform(-0.2, 1.0)
        p = c + Vector((math.cos(a) * radius * (1 - 0.4 * e), math.sin(a) * radius * (1 - 0.4 * e), e * radius * flat))
        me.card(p - Z * size * 0.4, size, size, mat, yaw=a + math.pi / 2 + r.uniform(-0.5, 0.5),
                tilt=r.uniform(-0.9, 0.9), bend=0.25)


def buttress_tree(lod, seed, name):
    """A rainforest giant: tall straight trunk on plank buttresses with
    surface roots, branching high into a broad crown, lianas hanging."""
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    h = r.uniform(23.0, 27.0)
    rings, sides = {0: 14, 1: 7, 2: 4}[lod], {0: 14, 1: 8, 2: 5}[lod]
    path = trunk_path(h, rings, r.uniform(0.3, 0.9), r.uniform(0, 6.28), 0.15, r)
    radii = [0.62 - 0.32 * (k / rings) ** 0.7 for k in range(rings + 1)]
    me.tube(path, radii, sides, m['bark'])
    # buttresses: thin plank fins flaring from the trunk
    nb = {0: 6, 1: 5, 2: 4}[lod]
    rows = {0: 8, 1: 4, 2: 2}[lod]
    for i in range(nb):
        a = 2 * math.pi * (i + r.uniform(-0.25, 0.25)) / nb
        d = Vector((math.cos(a), math.sin(a), 0))
        side = Vector((-d.y, d.x, 0))
        reach = r.uniform(2.2, 3.4)
        hb = r.uniform(3.0, 4.5)
        sec_rows, uvs = [], []
        for k in range(rows + 1):
            t = k / rows
            z = hb * t
            out = 0.45 + (reach - 0.45) * (1 - t) ** 2.2
            th = 0.1 + 0.08 * (1 - t)
            inner = d * 0.3
            outer = d * out
            row = [inner - side * th, outer - side * th * 0.4, outer + side * th * 0.4, inner + side * th]
            sec_rows.append([Vector((q.x, q.y, z)) for q in row])
            w = out - 0.3
            uvs.append([(0, z), (w, z), (w + th, z), (2 * w + th, z)])
        me.quad_strip(sec_rows, m['bark'], uvs)
        if lod == 0:
            root = [d * (reach - 0.1) + Z * 0.05]
            for k in range(1, 6):
                q = root[-1] + d * r.uniform(0.5, 0.8) + side * r.uniform(-0.3, 0.3)
                root.append(Vector((q.x, q.y, 0.02)))
            me.tube(root, [0.16 - 0.025 * k for k in range(6)], 6, m['bark'], cap=True, squash=0.6)
    # crown: branches high up, leaf clumps at their ends
    prim = {0: 5, 1: 4, 2: 3}[lod]
    tips = []
    for i in range(prim):
        a = 2 * math.pi * (i + r.uniform(-0.2, 0.2)) / prim
        start = path[int(rings * r.uniform(0.72, 0.9))]
        ln = r.uniform(6.0, 8.5)
        br = arch(start, a, math.radians(r.uniform(30, 48)), ln, 0.012, {0: 5, 1: 3, 2: 2}[lod])
        me.tube(br, [0.24 * (1 - 0.6 * k / (len(br) - 1)) for k in range(len(br))], {0: 8, 1: 5, 2: 4}[lod], m['bark'])
        if lod == 2:
            tips.append((br[-1], 3.4))
            continue
        for j in range(3 if lod == 0 else 2):
            s0 = br[r.randint(len(br) // 2, len(br) - 1)]
            b2 = arch(s0, a + r.uniform(-0.9, 0.9), math.radians(r.uniform(15, 35)), r.uniform(2.5, 4.0), 0.02, 3)
            me.tube(b2, [0.09, 0.07, 0.05, 0.03], 4 if lod == 0 else 3, m['bark'])
            tips.append((b2[-1], 2.6))
        tips.append((br[-1], 2.8))
    per = {0: 12, 1: 7, 2: 9}[lod]
    size = {0: 2.4, 1: 3.0, 2: 3.8}[lod]
    for c, rad in tips:
        leaf_clump(me, c + Z * 0.4, rad, per, size, m['leaves'], r, flat=0.45)
    if lod == 0:
        for i in range(3):
            c, _ = tips[r.randrange(len(tips))]
            top = c - Z * 0.8
            low = Vector((top.x * 0.6, top.y * 0.6, r.uniform(0.0, 3.0)))
            mid = (top + low) / 2 + Vector((r.uniform(-0.6, 0.6), r.uniform(-0.6, 0.6), 0))
            pts = [top.lerp(mid, t / 4) for t in range(4)] + [mid.lerp(low, t / 4) for t in range(1, 5)]
            me.tube(pts, [0.045] * len(pts), 5, m['liana'])
        for i in range(2):  # bird's-nest ferns in the forks
            c = path[int(rings * 0.6) + i]
            for k in range(7):
                a = 2 * math.pi * k / 7
                frond(me, c + Vector((0.4 * math.cos(i * 2.5), 0.4 * math.sin(i * 2.5), 0)), a, math.radians(55), 0.9,
                      0.3, 0.25, m['fern'], 3, fold=0.1)
    return me.finish()


# ---------------------------------------------------------------- vines

def vines(lod, seed, name):
    """A curtain of vines hanging from 7 m: leafy strands and two woody
    lianas, for the edge of the canopy or a branch over the road."""
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    top = 7.0
    n = {0: 9, 1: 6, 2: 3}[lod]
    segs = {0: 10, 1: 5, 2: 3}[lod]
    for i in range(n):
        x = -1.6 + 3.2 * (i + r.uniform(-0.3, 0.3)) / max(1, n - 1)
        y = r.uniform(-0.4, 0.4)
        ln = r.uniform(3.5, 6.8)
        sway = r.uniform(0.15, 0.4)
        pts = [Vector((x + sway * math.sin(k / segs * 3.0 + i), y + 0.1 * math.sin(k / segs * 5.0), top - ln * k / segs))
               for k in range(segs + 1)]
        me.ribbon(pts, [0.42 * (0.6 + 0.4 * math.sin(math.pi * min(1, 0.15 + k / segs)))
                        for k in range(segs + 1)], m['vine'], hint=Vector((0, 1, 0)), v0=ln / 1.1, v1=0.0)
        if lod == 0:
            me.tube(pts, [0.012] * len(pts), 4, m['liana'])
    if lod < 2:
        for i in range(2):
            a = Vector((r.uniform(-1.8, -0.5), r.uniform(-0.3, 0.3), top))
            b = Vector((r.uniform(0.5, 1.8), r.uniform(-0.3, 0.3), top - r.uniform(0, 1.5)))
            loop = r.uniform(2.5, 4.5)
            pts = [a.lerp(b, k / 10) - Z * loop * math.sin(math.pi * k / 10) for k in range(11)]
            me.tube(pts, [0.035] * len(pts), 5 if lod == 0 else 3, m['liana'])
    # the branch they hang from
    me.tube([Vector((-2.2, 0, top + 0.1)), Vector((0, 0.1, top + 0.25)), Vector((2.2, 0, top + 0.05))],
            [0.14, 0.12, 0.09], {0: 8, 1: 5, 2: 4}[lod], m['bark'])
    return me.finish()


# ---------------------------------------------------------------- undergrowth

def undergrowth_broadleaf(lod, seed, name):
    """Elephant-ear clump: big heart-shaped leaves on long stalks, with
    smaller leaves filling the base."""
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    n = {0: 12, 1: 7, 2: 4}[lod]
    for i in range(n):
        yaw = 2 * math.pi * (i + r.uniform(-0.3, 0.3)) / n
        ln = r.uniform(0.7, 1.25)
        pet = arch(Vector((r.uniform(-0.1, 0.1), r.uniform(-0.1, 0.1), 0)), yaw, math.radians(r.uniform(58, 78)), ln, 0.15, 3)
        if lod < 2:
            me.tube(pet, [0.025, 0.022, 0.02, 0.016], 4, m['stalk'])
        s = r.uniform(0.65, 0.9) * (1.2 if lod == 2 else 1)
        me.card(pet[-1] - Z * 0.05, s, s * 1.1, m['taro'], yaw=yaw + math.pi / 2, tilt=-math.radians(r.uniform(35, 65)),
                bend=0.3)
    if lod < 2:
        for i in range(6 if lod == 0 else 3):
            a = r.uniform(0, 6.28)
            me.card(Vector((math.cos(a) * 0.3, math.sin(a) * 0.3, 0)), 0.7, 0.6, m['leaves'], yaw=a, tilt=r.uniform(-0.6, 0.6),
                    bend=0.2)
    return me.finish()


def undergrowth_fern(lod, seed, name):
    """Ground fern clump: a shuttlecock of arching fronds."""
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    n, segs = {0: 18, 1: 10, 2: 6}[lod], {0: 6, 1: 4, 2: 2}[lod]
    for i in range(n):
        yaw = 2 * math.pi * (i + r.uniform(-0.35, 0.35)) / n
        frond(me, Vector((0, 0, 0.05)), yaw, math.radians(r.uniform(38, 72)), r.uniform(0.9, 1.5),
              r.uniform(0.32, 0.45) * (1.2 if lod == 2 else 1), r.uniform(0.22, 0.35), m['fern'], segs, fold=0.06, start=0.1)
    return me.finish()


def undergrowth_shrub(lod, seed, name):
    """A dense shrub of glossy leaves, a dome about 1.6 m high."""
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    if lod < 2:
        for i in range(5 if lod == 0 else 3):
            a = r.uniform(0, 6.28)
            me.tube([Vector((0, 0, 0)), Vector((math.cos(a) * 0.3, math.sin(a) * 0.3, 0.8))], [0.03, 0.015], 4, m['liana'])
    n = {0: 30, 1: 16, 2: 7}[lod]
    size = {0: 1.0, 1: 1.25, 2: 1.7}[lod]
    for i in range(n):
        a = r.uniform(0, 2 * math.pi)
        e = r.uniform(0.0, 1.0)
        rad = 1.0 * math.cos(e * 1.2)
        p = Vector((math.cos(a) * rad, math.sin(a) * rad, 0.15 + 1.2 * math.sin(e * 1.3)))
        me.card(p - Z * size * 0.4, size, size, m['leaves'], yaw=a + math.pi / 2 + r.uniform(-0.6, 0.6),
                tilt=r.uniform(-0.8, 0.8), bend=0.25)
    return me.finish()
