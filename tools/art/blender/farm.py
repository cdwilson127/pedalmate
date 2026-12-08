"""Farmland kit (New Zealand): a post-and-wire fence and a farm gate laid in
runs along the road, wrapped and straw round bales, a concrete trough, a
cream-can letterbox, an open hay barn, and the farm's plants: macrocarpa
shelter trees, cabbage trees and flax. Near-real: bark, timber, straw,
rusty iron and leaf pictures from the image model (kits.json).

Each builder takes (lod, seed, name): lod 0 full, 1 lighter, 2 far;
kits.py adds the far card, exports and counts them. Runs go along +x from
their origin (0..length) with the road toward -y; everything else stands
on its origin with its front toward -y.

Wind (kit_common.Mesh.wind): every leaf, frond or crown branch with its
twigs and foliage is its own part, so each sways at its own phase.
"""

import math
import random

from mathutils import Vector

import jungle as J
import kit_common as K

Z = Vector((0, 0, 1))


def mats():
    # The bark and timber pictures came out pale (weathered, lit flat): their tints bring
    # them down to what they are in sun.
    leaf = dict(alpha=True, two_sided=True, leaf=True, normal=0.5)
    return dict(
        post=K.mat('post-timber', 'post-timber', (0.62, 0.6, 0.52), tile=1.0, rough=0.85, normal=1.0, fallback=(0.47, 0.47, 0.4)),
        batten=K.mat('batten', 'post-timber', (0.56, 0.54, 0.47), tile=1.0, rough=0.85, fallback=(0.5, 0.48, 0.42)),
        wire=K.paint('fence-wire', (0.56, 0.58, 0.6), rough=0.35, metal=0.9),
        galv=K.paint('galv', (0.6, 0.62, 0.62), rough=0.4, metal=0.8),
        chain=K.paint('chain', (0.42, 0.43, 0.44), rough=0.5, metal=0.8),
        straw=K.mat('straw', 'straw', None, tile=1.0, rough=0.9, normal=1.0, fallback=(0.72, 0.6, 0.32)),
        wrap=K.paint('bale-wrap', (0.84, 0.86, 0.82), rough=0.28),
        rusty=K.mat('rusty-iron', 'rusty-iron', (0.8, 0.77, 0.72), tile=1.4, rough=0.6, metal=1.0, normal=1.0, two_sided=True,
                    fallback=(0.46, 0.38, 0.3)),
        timber=K.mat('barn-timber', 'timber', (0.85, 0.82, 0.78), tile=1.0, rough=0.85, fallback=(0.42, 0.38, 0.32)),
        concrete=K.mat('trough-concrete', 'concrete', (0.9, 0.9, 0.88), tile=1.5, rough=0.9, fallback=(0.6, 0.6, 0.58)),
        water=K.paint('trough-water', (0.03, 0.05, 0.05), rough=0.05),
        can=K.paint('cream-can', (0.62, 0.64, 0.64), rough=0.35, metal=0.85),
        can_paint=K.paint('cream-can-paint', (0.55, 0.1, 0.06), rough=0.45),
        macro_bark=K.mat('macrocarpa-bark', 'macrocarpa-bark', (0.58, 0.46, 0.4), tile=1.2, rough=0.85, normal=1.0,
                         fallback=(0.36, 0.26, 0.2)),
        macro=K.mat('macrocarpa-foliage', 'macrocarpa-foliage', None, rough=0.6, fallback=(0.1, 0.2, 0.08), **leaf),
        cabbage_bark=K.mat('cabbage-tree-bark', 'cabbage-tree-bark', (0.6, 0.55, 0.47), tile=1.0, rough=0.9, normal=1.0,
                           fallback=(0.42, 0.38, 0.32)),
        cabbage=K.mat('cabbage-tree-leaf', 'cabbage-tree-leaf', None, rough=0.5, fallback=(0.3, 0.42, 0.14), **leaf),
        cabbage_dead=K.mat('cabbage-tree-leaf-dead', 'cabbage-tree-leaf', (0.9, 0.68, 0.42), rough=0.85, alpha=True,
                           two_sided=True, normal=0.0, fallback=(0.5, 0.4, 0.25)),
        flax=K.mat('flax-leaf', 'flax-leaf', None, rough=0.45, fallback=(0.18, 0.28, 0.1), **leaf),
        flax_stalk=K.paint('flax-stalk', (0.2, 0.12, 0.07), rough=0.7),
        flax_flower=K.paint('flax-flower', (0.45, 0.08, 0.05), rough=0.5),
    )


def strap(me, pts, width, mat, pic, hint=Z, fold=0.0):
    """A long narrow leaf on a bent strip `width` metres across: the leaf's
    own part of its picture (pic, see jungle.fit) across u0..u1 and along
    v0..v1, so its cut-out fills the strip. One wind part."""
    n = len(pts)
    pts = [Vector(p) for p in pts]
    u0, u1, v0, v1 = pic['u0'], pic['u1'], pic['v0'], pic['v1']
    rows, uvs = [], []
    for i in range(n):
        t = (pts[min(i + 1, n - 1)] - pts[max(i - 1, 0)]).normalized()
        s = t.cross(hint)
        if s.length < 1e-4:
            s = t.orthogonal()
        s.normalize()
        lift = s.cross(t).normalized() * fold * width
        rows.append([pts[i] - s * width / 2 + lift, pts[i], pts[i] + s * width / 2 + lift])
        v = v0 + (v1 - v0) * i / (n - 1)
        uvs.append([(u0, v), ((u0 + u1) / 2, v), (u1, v)])
    me.new_part()
    me.quad_strip(rows, mat, uvs)
    me.new_part()


# ---------------------------------------------------------------- runs

def post(me, x, h, r, mat, sides, below=0.1):
    """A round post at x, sunk `below` the ground."""
    me.tube([(x, 0, -below), (x, 0, h)], [r, r], sides, mat, cap=True)


def fence_post_wire(lod, seed=0, name='fence-post-wire-5m', length=5.0):
    """New Zealand post-and-wire fence, one 5 m length: a treated round
    post at its start, three battens and seven wires on the road side."""
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    post(me, 0.0, 1.2, 0.07, m['post'], {0: 10, 1: 6, 2: 4}[lod])
    wires = [0.12, 0.26, 0.4, 0.54, 0.69, 0.85, 1.02]
    y = -0.075
    for k in range(1, 4):
        x = length * k / 4
        if lod == 2:
            me.face([(x - 0.02, y - 0.005, 0.08), (x + 0.02, y - 0.005, 0.08), (x + 0.02, y - 0.005, 1.08),
                     (x - 0.02, y - 0.005, 1.08)], m['batten'])
            continue
        me.box((x, y - 0.02, 0.58), (0.04, 0.04, 1.0), m['batten'], bottom=True)
    if lod == 2:
        return me.finish()
    for z in (wires if lod == 0 else wires[::2]):
        me.tube([(0.0, y, z), (length, y, z)], [0.0025, 0.0025], 3 if lod == 0 else 2, m['wire'])
    if lod == 0:  # staples where the wires cross the post
        for z in wires:
            me.box((0.0, y + 0.002, z), (0.02, 0.006, 0.006), m['wire'], top=False)
    return me.finish()


def farm_gate(lod, seed=0, name='farm-gate-3.6m', length=3.6):
    """A galvanised tube farm gate, 3.6 m, hung on its strainer post (at the
    run's start): five rails, end stays, a brace, the latch chain."""
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    post(me, 0.0, 1.35, 0.09, m['post'], {0: 12, 1: 6, 2: 4}[lod], below=0.15)
    x0, x1, zb, zt = 0.16, length - 0.06, 0.12, 1.12
    r, sides = 0.022, {0: 8, 1: 4, 2: 3}[lod]
    if lod == 2:  # the rails as flat strips
        for z in (zb, (zb + zt) / 2, zt):
            me.face([(x0, -0.11, z - 0.025), (x1, -0.11, z - 0.025), (x1, -0.11, z + 0.025), (x0, -0.11, z + 0.025)],
                    m['galv'])
        for x in (x0, x1):
            me.face([(x - 0.025, -0.11, zb), (x + 0.025, -0.11, zb), (x + 0.025, -0.11, zt), (x - 0.025, -0.11, zt)],
                    m['galv'])
        return me.finish()
    y = -0.11
    rails = [zb + (zt - zb) * k / 4 for k in range(5)]
    for z in rails:
        me.tube([(x0, y, z), (x1, y, z)], [r, r], sides, m['galv'])
    for x in (x0, x1, (x0 + x1) / 2):
        me.tube([(x, y, zb - 0.02), (x, y, zt + 0.02)], [r, r], sides, m['galv'], cap=True)
    me.tube([(x0 + 0.05, y, zb + 0.03), ((x0 + x1) / 2 - 0.05, y, zt - 0.03)], [r * 0.8, r * 0.8], sides, m['galv'])
    if lod == 0:
        for z in (zb + 0.08, zt - 0.08):  # hinges: a pin through the post, a strap round it
            me.tube([(0.0, -0.1, z), (x0, y, z)], [0.012, 0.012], 6, m['galv'])
            me.tube([(0.0, 0.0, z - 0.04), (0.0, 0.0, z + 0.04)], [0.096, 0.096], 12, m['galv'])
        # the latch chain hanging from the end stay, its hook
        for k in range(8):
            c = Vector((x1 + 0.03, y, zt - 0.25 - 0.045 * k))
            me.tube([c - Z * 0.022, c + Z * 0.022], [0.006, 0.006], 4, m['chain'], cap=True)
        me.tube([(x1, y, zt - 0.2), (x1 + 0.03, y, zt - 0.22)], [0.008, 0.008], 4, m['chain'])
    return me.finish()


# ---------------------------------------------------------------- props

def bale(me, r, length, mat, end_mat, rings, sides, sag=0.06, bulge=0.04):
    """A round bale on its side (axis along x), resting on the ground,
    flattened a little underneath and full in the middle."""
    rows, uvs = [], []
    circ = 2 * math.pi * r
    for i in range(rings + 1):
        t = i / rings
        x = -length / 2 + length * t
        rr = r * (1 + bulge * math.sin(math.pi * t))
        row, urow = [], []
        for k in range(sides + 1):
            a = 2 * math.pi * k / sides
            yy, zz = math.cos(a) * rr, math.sin(a) * rr
            zz = max(zz, -r + sag) if zz < 0 else zz
            row.append(Vector((x, yy, zz + r - sag)))
            urow.append((circ * k / sides, x + length / 2))
        rows.append(row)
        uvs.append(urow)
    me.quad_strip(rows, mat, uvs)
    for x, ring in ((-length / 2, rows[0]), (length / 2, rows[-1])):
        c = Vector((x + (0.025 if x > 0 else -0.025), 0, r - sag))
        pts = ring[:-1] if x > 0 else ring[:-1][::-1]
        for a, b in zip(pts, pts[1:] + pts[:1]):
            me.face([c, a, b], end_mat)


def hay_bale_wrapped(lod, seed=0, name='hay-bale-wrapped'):
    """A round bale of baleage wrapped in white plastic, 1.25 m across."""
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    bale(me, 0.63, 1.2, m['wrap'], m['wrap'], {0: 8, 1: 3, 2: 1}[lod], {0: 28, 1: 12, 2: 7}[lod], bulge=0.05)
    if lod == 0:  # the overlapping edges of the wrap, as faint ridges
        for k in range(5):
            x = -0.5 + 0.25 * k
            me.tube([(x, 0.0, 0.03), (x + 0.08, -0.64, 0.6), (x + 0.16, 0.0, 1.22)], [0.004] * 3, 3, m['wrap'])
    return me.finish()


def hay_bale_straw(lod, seed=0, name='hay-bale-straw'):
    """A round bale of hay, bare, 1.5 m across."""
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    bale(me, 0.75, 1.2, m['straw'], m['straw'], {0: 6, 1: 2, 2: 1}[lod], {0: 26, 1: 12, 2: 7}[lod], sag=0.1,
         bulge=0.03)
    return me.finish()


def water_trough(lod, seed=0, name='water-trough'):
    """A round concrete stock trough with its ball-valve cover, water in it."""
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    sides = {0: 32, 1: 14, 2: 8}[lod]
    R, w, h = 0.9, 0.08, 0.55
    me.tube([(0, 0, 0), (0, 0, h)], [R, R], sides, m['concrete'])
    ring_o = [Vector((R * math.cos(2 * math.pi * k / sides), R * math.sin(2 * math.pi * k / sides), h))
              for k in range(sides)]
    if lod == 2:
        me.face([p for p in ring_o], m['water'])
        return me.finish()
    me.tube([(0, 0, h), (0, 0, 0.12)], [R - w, R - w], sides, m['concrete'])
    for k in range(sides):  # the rim
        a, b = ring_o[k], ring_o[(k + 1) % sides]
        ia, ib = a * ((R - w) / R), b * ((R - w) / R)
        ia.z = ib.z = h
        me.face([a, b, ib, ia], m['concrete'], out_from=(0, 0, 0))
    me.face([Vector((p.x * (R - w) / R, p.y * (R - w) / R, 0.45)) for p in ring_o], m['water'])
    # the ball-valve cover on the back
    me.box((0, R - 0.05, h + 0.08), (0.45, 0.34, 0.16), m['concrete'], bottom=True)
    if lod == 0:
        me.tube([(0.3, R + 0.1, 0.0), (0.3, R + 0.1, 0.2), (0.2, R - 0.02, 0.32)], [0.018] * 3, 6, m['galv'])
    return me.finish()


def farm_letterbox(lod, seed=0, name='farm-letterbox'):
    """A rural letterbox: an old cream can lying on a stand on a post, its
    lid toward the road, painted red."""
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    post(me, 0.0, 0.95, 0.06, m['post'], {0: 8, 1: 5, 2: 4}[lod], below=0.05)
    me.box((0, 0, 0.97), (0.34, 0.62, 0.04), m['timber'], bottom=True)
    sides = {0: 18, 1: 9, 2: 6}[lod]
    z = 0.99 + 0.19
    # the can along y: body, shoulder, neck, lid (toward -y)
    prof = [(0.3, 0.17), (-0.12, 0.19), (-0.2, 0.19), (-0.28, 0.1), (-0.34, 0.1), (-0.35, 0.115), (-0.37, 0.115)]
    if lod == 2:
        prof = [(0.3, 0.18), (-0.2, 0.18), (-0.37, 0.11)]
    path = [Vector((0, y, z)) for y, _ in prof]
    me.tube(path, [rr for _, rr in prof], sides, m['can_paint'], cap=True)
    me.tube([Vector((0, 0.3, z)), Vector((0, 0.31, z))], [0.17, 0.0], sides, m['can_paint'])
    if lod == 0:  # handles on the shoulder
        for s in (-1, 1):
            me.tube([Vector((s * 0.12, -0.16, z + 0.1)), Vector((s * 0.2, -0.13, z + 0.14)),
                     Vector((s * 0.2, -0.05, z + 0.14)), Vector((s * 0.15, -0.02, z + 0.1))], [0.012] * 4, 5,
                    m['can'])
    return me.finish()


# ---------------------------------------------------------------- hay barn

def hay_barn(lod, seed=0, name='hay-barn'):
    """An open-fronted pole barn, three 4 m bays, a gable roof of rusty
    corrugated iron, the back and ends clad in the same; hay stacked in two
    bays. The open front faces the road (-y)."""
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    xs = [-6.0, -2.0, 2.0, 6.0]
    yf, yb, eave, pitch = -3.5, 3.5, 4.2, math.radians(15)
    ridge = eave + yb * math.tan(pitch)
    sides = {0: 10, 1: 6, 2: 4}[lod]
    for x in xs:
        for y in (yf, yb):
            me.tube([(x, y, -0.2), (x, y, eave)], [0.13, 0.12], sides, m['post'])
    ov, oe = 0.4, 0.45  # overhang at the gables, at the eaves
    yfo, ybo = yf - oe, yb + oe
    zfo, zbo = eave - oe * math.tan(pitch), eave - oe * math.tan(pitch)
    for y0, z0 in ((yfo, zfo), (ybo, zbo)):
        me.face([(xs[0] - ov, y0, z0), (xs[-1] + ov, y0, z0), (xs[-1] + ov, 0, ridge), (xs[0] - ov, 0, ridge)],
                m['rusty'], out_from=(0, 0, 0))
    # back wall and gable ends, clad to the ground (a strip of light under them)
    me.face([(xs[0], yb, 0.25), (xs[-1], yb, 0.25), (xs[-1], yb, eave), (xs[0], yb, eave)], m['rusty'],
            out_from=(0, 0, 2))
    for x in (xs[0], xs[-1]):
        me.face([(x, yf, 0.25), (x, yb, 0.25), (x, yb, eave), (x, 0, ridge), (x, yf, eave)], m['rusty'],
                out_from=(0, 0, 2))
    if lod < 2:
        for y in (yf, yb):  # top plates
            me.box((0, y, eave - 0.12), (xs[-1] - xs[0] + 0.3, 0.12, 0.24), m['timber'], bottom=True)
        for x in xs:  # tie beams and rafters
            me.box((x, 0, eave - 0.3), (0.08, yb - yf, 0.2), m['timber'], bottom=True)
            if lod == 0:
                for s in (-1, 1):
                    a = Vector((x, s * yb, eave - 0.05))
                    b = Vector((x, 0, ridge - 0.12))
                    me.tube([a, b], [0.06, 0.06], 4, m['timber'])
                me.tube([(x, 0, eave - 0.2), (x, 0, ridge - 0.12)], [0.05, 0.05], 4, m['timber'])
        if lod == 0:  # purlins under the iron
            for k in range(1, 4):
                t = k / 4
                for s in (-1, 1):
                    y = s * yb * (1 - t)
                    z = eave + (ridge - eave) * t - 0.08
                    me.box((0, y, z), (xs[-1] - xs[0], 0.06, 0.1), m['timber'], rot=0.0)
    # hay stacked in the two end bays: bales, or one block at the far levels
    for x0 in (xs[0], xs[2]):
        if lod == 0:
            for ix in range(3):
                for iy in range(5):
                    for iz in range(5):
                        me.box((x0 + 0.65 + 1.25 * ix, yf + 1.2 + 1.0 * iy + 0.04 * (iz % 2), 0.22 + 0.42 * iz),
                               (1.2, 0.95, 0.4), m['straw'], bottom=False)
        else:
            me.box((x0 + 2.0, yf + 3.2, 1.05), (3.8, 5.0, 2.1), m['straw'], bottom=False)
    return me.finish()


# ---------------------------------------------------------------- plants

def cabbage_tree(lod, seed, name):
    """Cabbage tree (ti kouka): a corky trunk forking into a few rising
    branches, each ending in a dense round tuft of long narrow leaves over
    a skirt of dead ones."""
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    pic = J.fit('cabbage-tree-leaf', leaflets=False)
    fork = r.uniform(2.6, 3.2)
    rings, sides = {0: 14, 1: 5, 2: 3}[lod], {0: 12, 1: 6, 2: 4}[lod]
    path = J.trunk_path(fork, rings, r.uniform(0.1, 0.35), r.uniform(0, 6.28), 0.04, r)
    radii = [0.2 - 0.05 * k / rings + 0.1 * math.exp(-7 * k / rings) for k in range(rings + 1)]
    if lod == 0:
        J.stem(me, path, radii, sides, m['cabbage_bark'], side0=Vector((1, 0, 0)), cap=True,
               bump=lambda i, a: J.lump(i, a, path[i].z * 5, 0.05, 2.0))
    else:
        me.tube(path, radii, sides, m['cabbage_bark'], cap=True)
    top = path[-1]
    nb = 4
    nl, segs, dead = {0: (100, 6, 24), 1: (26, 3, 8), 2: (10, 1, 0)}[lod]
    width = {0: 0.05, 1: 0.07, 2: 0.13}[lod]
    a0 = r.uniform(0, 6.28)
    for i in range(nb):
        a = a0 + 2 * math.pi * (i + r.uniform(-0.2, 0.2)) / nb
        ln = r.uniform(1.4, 2.4)
        lean = math.radians(r.uniform(18, 34))
        d = Vector((math.cos(a), math.sin(a), 0))
        bsegs = {0: 6, 1: 3, 2: 2}[lod]
        br = [top + d * (ln * math.sin(lean) * (k / bsegs) ** 0.7) + Z * (ln * k / bsegs) for k in range(bsegs + 1)]
        me.new_part()
        me.tube(br, [0.11 - 0.04 * k / bsegs for k in range(bsegs + 1)], max(3, sides - 2), m['cabbage_bark'],
                cap=True)
        c = br[-1] + Z * 0.05
        for k in range(nl):  # leaves from upright (young) to drooping (old), round the golden angle
            age = (k + 0.5) / nl
            yaw = k * 2.39996 + r.uniform(-0.2, 0.2)
            rise = math.radians(80 - 105 * age + r.uniform(-8, 8))
            L = r.uniform(0.7, 0.95)
            pts = J.arch(c, yaw, rise, L, 0.12 + 0.35 * age, max(1, segs))
            strap(me, pts, width, m['cabbage'], pic, fold=0.12 if lod < 2 else 0.0)
        for k in range(dead):  # the skirt of dead leaves hanging under the tuft
            yaw = 2 * math.pi * k / dead + r.uniform(-0.2, 0.2)
            base = c - Z * 0.12 + Vector((math.cos(yaw), math.sin(yaw), 0)) * 0.08
            pts = J.arch(base, yaw, math.radians(r.uniform(-84, -70)), r.uniform(0.55, 0.8), 0.0, 2)
            strap(me, pts, width * 1.1, m['cabbage_dead'], pic)
        me.new_part()
    return me.finish(wind='plant')


def flax(lod, seed, name):
    """Flax (harakeke): a clump of fans of stiff sword leaves, the outer ones
    arching over, and a few tall dark flower stalks."""
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    pic = J.fit('flax-leaf', leaflets=False)
    fans = 6
    per, segs = {0: (10, 8), 1: (4, 4), 2: (2, 2)}[lod]
    width = {0: 0.075, 1: 0.1, 2: 0.16}[lod]
    for f in range(fans):
        fy = 2 * math.pi * f / fans + r.uniform(-0.3, 0.3)
        base = Vector((math.cos(fy), math.sin(fy), 0)) * r.uniform(0.12, 0.32)
        face = Vector((-math.sin(fy + 1.2), math.cos(fy + 1.2), 0))  # the fan's plane holds its leaves' faces
        for k in range(per):
            t = (k + 0.5) / per * 2 - 1  # -1..1 across the fan
            theta = math.radians(52) * t + math.radians(r.uniform(-5, 5))
            yaw = fy + 1.2 + (0 if theta >= 0 else math.pi)
            rise = math.pi / 2 - abs(theta)
            L = r.uniform(1.3, 1.6) + 0.5 * (1 - abs(t))
            pts = J.arch(base, yaw, rise, L, 0.04 + 0.22 * abs(t), segs)
            strap(me, pts, width, m['flax'], pic, hint=face, fold=0.35 if lod < 2 else 0.0)
    if lod < 2:
        for k in range(3 if lod == 0 else 2):
            a = r.uniform(0, 6.28)
            top = Vector((math.cos(a) * 0.5, math.sin(a) * 0.5, r.uniform(2.6, 3.2)))
            pts = [Vector((math.cos(a) * 0.1, math.sin(a) * 0.1, 0)).lerp(top, s / 4) + Z * (0.1 * math.sin(math.pi * s / 4))
                   for s in range(5)]
            me.new_part()
            me.tube(pts, [0.022, 0.02, 0.017, 0.013, 0.008], 6 if lod == 0 else 3, m['flax_stalk'], cap=True)
            if lod == 0:  # side shoots near the top, each with its dark red flowers
                for j in range(6):
                    q = pts[2].lerp(pts[4], j / 5)
                    sa = a + j * 2.4
                    tip = q + Vector((math.cos(sa) * 0.18, math.sin(sa) * 0.18, 0.12))
                    me.tube([q, tip], [0.008, 0.005], 4, m['flax_stalk'])
                    for b in range(3):
                        me.blob(q.lerp(tip, 0.5 + 0.25 * b) + Z * 0.03, 0.025, m['flax_flower'], scale=(0.6, 0.6, 1.6))
            me.new_part()
    return me.finish(wind='plant')


# Sized for the renderer's 30k-triangle tree budget: dense crown, so many
# foliage cards on short twigs.
MACRO = [
    # limbs, rising steeply from a short trunk
    dict(segs=8, sides=10, up=0.04, wig=0.14, tipr=0.4, kids=4, t0=0.3, angle=(25, 45), out=0.5, rise=0.05,
         ratio=0.55, rr=0.7),
    # branches
    dict(segs=5, sides=6, up=0.1, wig=0.22, tipr=0.4, kids=4, t0=0.25, angle=(35, 60), out=0.4, rise=0.04,
         ratio=0.55, rr=0.7, cards=3, leaf=1.9),
    # sub-branches
    dict(segs=3, sides=4, up=0.06, wig=0.3, tipr=0.4, kids=3, t0=0.2, angle=(35, 65), out=0.3, rise=0.04,
         ratio=0.6, rr=0.7, cards=3, leaf=1.7),
    # twigs, in leaf
    dict(segs=2, sides=3, up=0.0, wig=0.35, tipr=0.3, cards=6, leaf=1.5),
]


def macro_limbs(r, n=5):
    """The limbs' directions and lengths, drawn first so every level of
    detail has the same crown."""
    out = []
    a0 = r.uniform(0, 6.28)
    for i in range(n):
        a = a0 + 2 * math.pi * (i + r.uniform(-0.2, 0.2)) / n
        rise = math.radians(r.uniform(48, 68))
        out.append((a, rise, r.uniform(6.6, 7.8), r.uniform(1.8, 2.8)))
    return out


# The lighter levels' limbs reach further than lod 0's (whose branches carry
# its crown out beyond them), so the crown keeps its size from level to level.
REACH, OUT = 1.25, 1.8


def macrocarpa(lod, seed, name):
    """Macrocarpa (Monterey cypress), the farm shelter tree: a short thick
    trunk dividing low into big rising limbs, a broad dense crown of dark
    scaly foliage, about 15 m tall and 18 m across."""
    r = random.Random(seed)
    m = mats()
    mm = {'bark': m['macro_bark'], 'leaves': m['macro']}
    me = K.Mesh(f'{name}-lod{lod}')
    limbs = macro_limbs(r)
    h0 = 3.2
    zs = [h0 * k / 10 for k in range(11)]
    trunk = [Vector((0.05 * math.sin(z), 0.04 * math.cos(z * 1.3), z)) for z in zs]
    rad = [0.55 - 0.12 * z / h0 + 0.25 * math.exp(-z / 0.5) for z in zs]
    if lod == 0:
        J.stem(me, trunk, rad, 16, m['macro_bark'], side0=Vector((1, 0, 0)), cap=True,
               bump=lambda i, a: J.lump(i, a, zs[i] * 3, 0.06, 1.5))
        pic = J.fit('macrocarpa-foliage', leaflets=False)
        out = []
        for a, rise, ln, z in limbs:
            d = Vector((math.cos(a) * math.cos(rise), math.sin(a) * math.cos(rise), math.sin(rise)))
            p = Vector((0, 0, min(z, h0 - 0.3)))
            me.new_part()
            J.grow(me, r, mm, p, d, ln, 0.32, 0, MACRO, Vector((0, 0, 0)), out, pic)
            me.new_part()
        return me.finish(wind='plant')
    sides = {1: 6, 2: 4}[lod]
    me.tube([trunk[0], trunk[-1]], [rad[0], rad[-1]], sides, m['macro_bark'], cap=True)
    per, size = {1: (34, 2.6), 2: (8, 3.8)}[lod]
    for a, rise, ln, z in limbs:
        d = Vector((math.cos(a) * math.cos(rise), math.sin(a) * math.cos(rise), math.sin(rise)))
        p = Vector((0, 0, min(z, h0 - 0.3)))
        pts = [p + d * (REACH * ln * k / 3) + Z * (0.4 * math.sin(math.pi * k / 3)) for k in range(4)]
        me.new_part()
        me.tube(pts, [0.3, 0.22, 0.14, 0.07], sides, m['macro_bark'])
        for t in ((0.55, 0.8, 1.0) if lod == 1 else (0.6, 1.0)):
            c = p.lerp(pts[-1], t) + Vector((math.cos(a), math.sin(a), 0)) * (OUT * t)
            if lod == 1:  # its smaller clumps sit lower: lift them to lod0's height
                c += Z * (1.2 * t)
            J.leaf_clump(me, c, 2.4 if lod == 1 else 3.0, per, size, m['macro'], r, flat=0.6)
        me.new_part()
    return me.finish(wind='plant')
