"""Jungle kit: two palms (coconut and nikau), a tree fern, a banana, a
buttress-root canopy tree, vines, and three undergrowth clumps (broadleaf,
fern and shrub). Near-real: bark and leaf pictures from the image model,
leaves on bent strips and cards with cut-out edges.

Each builder takes (lod, seed, name): lod 0 full, 1 lighter, 2 far;
kits.py adds the far card, exports and counts them.

Level of detail 0 is what the GPU renderer draws within about 45 m, so it
is modelled for close looks: fronds have a rachis (a flattened tube) and
their picture laid on two finely divided halves whose columns follow the
leaflets, so the halves droop, curl and twist, and split into groups of
leaflets (banana leaves tear the same way); trunks have many rings and
sides, flare at the foot and lean and wobble; the canopy tree stands on
plank buttresses that grow out of its trunk's own surface, with surface
roots, a branching crown with leaf cards along its twigs, lianas and
bird's-nest ferns. Levels 1 and 2 are the lighter builds below each lod 0
builder.

Wind (see kit_common.Mesh.wind): every frond, leaf, branch with its twigs
and leaves, vine strand and liana is its own part, so each sways at its own
phase.
"""

import bisect
import math
import random

import bmesh
from mathutils import Vector

import kit_common as K

Z = Vector((0, 0, 1))
GREEN = (0.18, 0.32, 0.1)


def mats():
    leaf = dict(alpha=True, two_sided=True, leaf=True, normal=0.5)
    return dict(
        palm_trunk=K.mat('palm-trunk', 'palm-trunk', (0.8, 0.76, 0.7), tile=1.0, rough=0.85, normal=1.0, fallback=(0.4, 0.36, 0.3)),
        nikau_trunk=K.mat('nikau-trunk', 'palm-trunk', (0.82, 0.88, 0.78), tile=0.8, rough=0.7, normal=1.0,
                          fallback=(0.42, 0.45, 0.38)),
        fern_trunk=K.mat('fern-trunk', 'fern-trunk', None, tile=0.7, rough=0.95, normal=1.0, fallback=(0.2, 0.13, 0.08)),
        bark=K.mat('rainforest-bark', 'rainforest-bark', (0.78, 0.74, 0.68), tile=1.6, rough=0.85, normal=1.0, fallback=(0.45, 0.43, 0.38)),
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
        vine=K.mat('vine-leaves', 'vine-leaves', None, rough=0.5, fallback=GREEN, flutter='hang', **leaf),
        taro=K.mat('taro-leaf', 'taro-leaf', None, rough=0.45, fallback=(0.2, 0.4, 0.12), **leaf),
        crownshaft=K.paint('crownshaft', (0.2, 0.3, 0.14), rough=0.3),
        stalk=K.paint('stalk', (0.25, 0.3, 0.12), rough=0.5),
        coconut=K.paint('coconut', (0.3, 0.34, 0.1), rough=0.45),
        fruit=K.paint('banana-fruit', (0.38, 0.52, 0.12), rough=0.45),
        bell=K.paint('banana-bell', (0.32, 0.06, 0.1), rough=0.4),
        berries=K.paint('nikau-berries', (0.55, 0.07, 0.05), rough=0.35),
        koru=K.paint('koru', (0.32, 0.36, 0.16), rough=0.6),
        # lod 0's extra parts
        rachis=K.paint('palm-rachis', (0.2, 0.21, 0.08), rough=0.5),
        rachis_dead=K.paint('palm-rachis-dead', (0.36, 0.26, 0.15), rough=0.8),
        stipe=K.paint('fern-stipe', (0.1, 0.075, 0.05), rough=0.7),
        nest=K.mat('nest-fern', 'banana-leaf', (0.8, 1.0, 0.6), rough=0.4, fallback=(0.25, 0.48, 0.12), **leaf),
    )


FIT = {}
# Without its picture (plain colour): a leaf filling the middle of the square.
FIT_DEFAULT = dict(u0=0.1, u1=0.9, uh=0.4, v0=0.02, vl=0.12, v1=0.98, ub=0.5, uc=0.5, vc=0.5, slant=0.2, tipup=1.0)


def fit(texname, leaflets=True, slant=None):
    """Where the leaf lies in its picture, measured once from the alpha of
    its albedo (so geometry follows the pictures as they are made): u0, u1,
    v0, v1 its bounds; uh half its width about the middle line; vl where its
    leaves start above a bare stalk; ub the stalk's u where it leaves the
    bottom; uc, vc its middle; slant how far up (in v) a leaflet's tip lies
    from its base across uh, from the run of the alpha's edges in the left
    half (`leaflets`), else `slant`; tipup 1 when the blade is widest in
    its lower half (its tip up, as asked for), else 0."""
    key = (texname, leaflets, slant)
    if key in FIT:
        return FIT[key]
    p = K.tex(texname)
    out = dict(FIT_DEFAULT)
    if p:
        import bpy
        import numpy as np
        img = bpy.data.images.load(p, check_existing=True)
        w, h = img.size
        px = np.empty(w * h * 4, np.float32)
        img.pixels.foreach_get(px)
        st = max(1, w // 512)
        a = px.reshape(h, w, 4)[::st, ::st, 3]  # row 0 is the bottom (v = 0)
        n, m = a.shape
        op = a > 0.5
        rows, cols = np.where(op.any(1))[0], np.where(op.any(0))[0]
        if len(rows) > 8:
            v0, v1 = rows[0] / n, (rows[-1] + 1) / n
            u0, u1 = cols[0] / m, (cols[-1] + 1) / m
            width = op.sum(1) / m
            stalk = float(np.median(width[rows[0]:rows[0] + 6]))
            leafy = np.where(width > max(4 * stalk, 0.06))[0]
            vl = leafy[0] / n if len(leafy) else v0
            ys, xs = np.nonzero(op)
            low = op[rows[0]:rows[0] + 4].nonzero()[1]
            wide = np.where(width > 0.25 * width.max())[0]  # the blade, without a drawn stalk
            out.update(u0=u0, u1=u1, uh=max(0.5 - u0, u1 - 0.5), v0=v0, vl=vl, v1=v1,
                       ub=(low.mean() + 0.5) / m, uc=(xs.mean() + 0.5) / m, vc=(ys.mean() + 0.5) / n,
                       tipup=1.0 if np.argmax(width) <= (wide[0] + wide[-1]) / 2 else 0.0)
            if leaflets:
                gy, gx = np.gradient(a)
                band = np.zeros_like(op)
                band[int(vl * n):int(v1 * n), :int(m * 0.47)] = True
                jxx, jyy, jxy = (gx * gx)[band].sum(), (gy * gy)[band].sum(), (gx * gy)[band].sum()
                lead = 0.5 * math.atan2(2 * jxy, jxx - jyy) + math.pi / 2
                dx, dy = math.cos(lead), math.sin(lead)
                if dx > 0:
                    dx, dy = -dx, -dy
                out['slant'] = min(2.0, max(0.0, dy / max(1e-3, -dx))) * out['uh']
    if slant is not None:
        out['slant'] = slant
    out = {k: float(v) for k, v in out.items()}
    FIT[key] = out
    print('FIT', texname, {k: round(v, 3) for k, v in out.items()}, flush=True)
    return out


def arch(base, yaw, rise, length, droop, segs):
    """Points along an arching stem: out toward yaw at `rise` above level,
    falling away by droop x length^2 at the tip."""
    d = Vector((math.cos(yaw), math.sin(yaw), 0))
    pts = []
    for k in range(segs + 1):
        s = length * k / segs
        pts.append(base + d * (s * math.cos(rise)) + Z * (s * math.sin(rise) - droop * s * s))
    return pts


def arch3(base, yaw, rise, length, droop, segs, bend=0.0, hang=0.0):
    """arch, plus a sideways bend and a tip that hangs (droop growing with
    the cube of the distance)."""
    d = Vector((math.cos(yaw), math.sin(yaw), 0))
    side = Vector((-d.y, d.x, 0))
    pts = []
    for k in range(segs + 1):
        s = length * k / segs
        pts.append(base + d * (s * math.cos(rise)) + Z * (s * math.sin(rise) - droop * s * s - hang * s ** 3 / length)
                   + side * (bend * s * s / length))
    return pts


def frond(me, base, yaw, rise, length, width, droop, mat, segs, fold=-0.15, start=0.06):
    """A frond or long leaf as a strip along an arching stem, narrow at the
    base and the tip (levels 1 and 2)."""
    pts = arch(base, yaw, rise, length, droop, segs)
    ws = [width * max(0.04, math.sin(math.pi * min(1.0, start + (1 - start) * k / segs)) ** 0.6) for k in range(segs + 1)]
    me.new_part()  # what came before is one part, this frond another (wind phase)
    me.ribbon(pts, ws, mat, hint=Z, fold=fold)
    me.new_part()
    return pts


def trunk_path(h, rings, lean, lean_yaw, wobble, r):
    pts = []
    for k in range(rings + 1):
        t = k / rings
        off = lean * t ** 1.8
        w = wobble * math.sin(t * 7.0 + r.uniform(0, 0.01))
        pts.append(Vector((math.cos(lean_yaw) * off + w * 0.3, math.sin(lean_yaw) * off - w * 0.2, h * t)))
    return pts


# ---------------------------------------------------------------- lod 0 helpers

class Path:
    """A polyline with a frame at each point: tangent T, side S (kept near
    `side0`, level for an arching stem) and up N = T x S; `at(f)` gives
    them at a fraction f of its length."""

    def __init__(self, pts, side0=None):
        self.p = [Vector(q) for q in pts]
        n = len(self.p)
        self.t = [(self.p[min(i + 1, n - 1)] - self.p[max(i - 1, 0)]).normalized() for i in range(n)]
        if side0 is None:
            side0 = Z.cross(self.t[0])
            if side0.length < 1e-4:
                side0 = Vector((1, 0, 0))
        side0 = Vector(side0).normalized()
        self.s, self.n = [], []
        for t in self.t:
            s = side0 - t * side0.dot(t)
            if s.length < 1e-5:
                s = t.orthogonal()
            s.normalize()
            self.s.append(s)
            self.n.append(t.cross(s))
        cum = [0.0]
        for i in range(1, n):
            cum.append(cum[-1] + (self.p[i] - self.p[i - 1]).length)
        self.length = max(1e-9, cum[-1])
        self.f = [c / self.length for c in cum]

    def at(self, f):
        f = min(1.0, max(0.0, f))
        i = min(max(bisect.bisect_right(self.f, f) - 1, 0), len(self.p) - 2)
        a = (f - self.f[i]) / max(1e-9, self.f[i + 1] - self.f[i])
        p = self.p[i].lerp(self.p[i + 1], a)
        t = self.t[i].lerp(self.t[i + 1], a).normalized()
        s = self.s[i].lerp(self.s[i + 1], a)
        s = (s - t * s.dot(t)).normalized()
        return p, t, s, t.cross(s)


def stem(me, pts, radii, sides, mat, side0=None, flat=1.0, bump=None, cap=False):
    """A tube along pts on Path frames (so `flat` < 1 squashes it toward its
    up: a petiole or rachis wider than deep). bump(i, angle) scales the
    radius of ring i (lumps, sheaths). UVs in metres, a whole number of
    texture repeats round it (from its middle radius)."""
    path = Path(pts, side0)
    tile = mat.get('tile', 1.0)
    rm = sorted(radii)[len(radii) // 2]
    circ = max(1, round(2 * math.pi * rm / tile)) * tile
    rings, uvs, along = [], [], 0.0
    for i, p in enumerate(path.p):
        if i:
            along += (p - path.p[i - 1]).length
        ring = []
        for k in range(sides + 1):
            a = 2 * math.pi * (k % sides) / sides
            rr = radii[i] * (bump(i, a) if bump else 1.0)
            ring.append(p + (path.s[i] * math.cos(a) + path.n[i] * (math.sin(a) * flat)) * rr)
        rings.append(ring)
        uvs.append([(circ * k / sides, along) for k in range(sides + 1)])
    vs = me.quad_strip(rings, mat, uvs)
    bmesh.ops.weld_verts(me.bm, targetmap={row[-1]: row[0] for row in vs})
    if cap:
        me.face(rings[-1][:-1], mat)
    return path


def pinnate(me, path, mat, width, pic, start=None, droop=0.3, curl=0.4, twist=0.0, groups=1, spread=0.0,
            rows=16, cols=3, sag=0.0, r=None):
    """A frond's or a leaf's picture (`pic`, see fit) on its rachis or
    midrib `path`: the picture's middle line on the path, its leafy part
    (vl..v1) from `start` (a fraction of the path; by default as far along
    as the picture's own bare stalk) to the end, `width` metres across its
    leaves. Each half is a sheet of `cols` columns that leaves the rachis
    `droop` radians below its level (negative holds the halves up in a V),
    curls down by `curl` toward its edge and by `sag` more toward the tip;
    the whole frond turns by `twist` about its rachis toward the tip. The
    sheet's columns run along the leaflets (the picture's slant), so
    `groups` > 1 splits each half into that many groups of leaflets along
    the frond, each at its own droop (+- spread): a windblown palm frond, a
    torn banana leaf."""
    half = width / 2
    vl, v1, uh = pic['vl'], pic['v1'], pic['uh']
    if start is None:
        start = (vl - pic['v0']) / max(1e-3, v1 - pic['v0'])
    slant = pic['slant'] / max(1e-3, v1 - vl)  # in fractions of the leafy part
    lo = -slant
    for sign in (-1, 1):
        bounds = [lo + (1 - lo) * k / groups for k in range(groups + 1)]
        if groups > 1 and r:
            for k in range(1, groups):
                bounds[k] += r.uniform(-0.3, 0.3) * (1 - lo) / groups
        for g in range(groups):
            s0, s1 = bounds[g], bounds[g + 1]
            phi = droop + (r.uniform(-spread, spread) if r and spread else 0.0)
            nr = max(2, round(rows * (s1 - s0) / (1 - lo)))
            grid, uvs = [], []
            for a in range(nr + 1):
                s = s0 + (s1 - s0) * a / nr
                row, urow = [], []
                x = y = 0.0
                for j in range(cols + 1):
                    t = j / cols
                    w = min(1.0, max(0.0, s + slant * t))
                    if j:
                        ang = phi + sag * w + curl * ((j - 0.5) / cols) ** 1.5
                        x += math.cos(ang) * half / cols
                        y += math.sin(ang) * half / cols
                    p, _, sd, up = path.at(start + (1 - start) * w)
                    tw = twist * w * w
                    s2 = sd * math.cos(tw) + up * math.sin(tw)
                    n2 = up * math.cos(tw) - sd * math.sin(tw)
                    row.append(p + s2 * (sign * x) - n2 * y)
                    urow.append((0.5 - sign * uh * t, vl + (v1 - vl) * w))
                grid.append(row)
                uvs.append(urow)
            me.quad_strip(grid, mat, uvs)


def frond0(me, base, yaw, rise, length, bow, width, leaf, rachis, r, pic, r0=0.04, sides=6, segs=22, rows=22, cols=4,
           bend=0.0, hang=0.0, flat=0.7, **sheet):
    """One frond at lod 0 (one wind part): a rachis tube along an arching
    path (falling by bow x length^2) and its picture on pinnate halves
    (sheet: start, droop, curl, twist, groups, spread, sag)."""
    me.new_part()
    pts = arch3(base, yaw, rise, length, bow, segs, bend=bend, hang=hang)
    side0 = Vector((-math.sin(yaw), math.cos(yaw), 0))
    radii = [r0 * (1 - 0.86 * (k / segs) ** 0.7) for k in range(segs + 1)]
    path = stem(me, pts, radii, sides, rachis, side0=side0, flat=flat)
    pinnate(me, path, leaf, width, pic, rows=rows, cols=cols, r=r, **sheet)
    me.new_part()
    return path


def leaf_card(me, centre, along, face, size, mat, pic, cup=0.12, bend=0.15, rows=3):
    """A cut-out picture of leaves (`pic`, see fit) on a curved card, cropped
    to the leaves and centred on their middle at `centre`: the picture's up
    along `along`, facing about `face`, `size` metres across its longer
    side; cupped across and bent back toward both ends."""
    a = along.normalized()
    s = a.cross(face)
    if s.length < 1e-4:
        s = a.orthogonal()
    s.normalize()
    f = s.cross(a).normalized()
    u0, u1, v0, v1, uc, vc = (pic[k] for k in ('u0', 'u1', 'v0', 'v1', 'uc', 'vc'))
    k = size / max(1e-3, u1 - u0, v1 - v0)
    grid, uvs = [], []
    for i in range(rows + 1):
        v = v0 + (v1 - v0) * i / rows
        row, ur = [], []
        for u in (u0, (u0 + u1) / 2, u1):
            x, y = (u - uc) * k, (v - vc) * k
            row.append(centre + a * y + s * x + f * (cup * x * x - bend * y * y) / size)
            ur.append((u, v))
        grid.append(row)
        uvs.append(ur)
    me.quad_strip(grid, mat, uvs)


def strand(me, top, length, r, leaf, stem_mat, pic, piece=1.5, ribbons=3, step=0.2, sway=0.3, stem_r=0.012,
           widen=1.25):
    """A hanging vine (one wind part): a thin stem with the vine picture
    (cropped to its leaves across: `pic`, see fit) on `ribbons` strips
    crossing round it, each turning slowly as it goes down, the picture
    repeated along it (whole pictures about `piece` metres long, as wide
    as the picture's own shape makes them, times `widen`)."""
    me.new_part()
    n = max(3, round(length / step))
    ph = r.uniform(0, 6.28)
    pts = [top + Vector((sway * t * math.sin(t * 3.1 + ph), 0.6 * sway * t * math.sin(t * 4.3 + 1.7 * ph), -length * t))
           for t in (k / n for k in range(n + 1))]
    path = stem(me, pts, [stem_r * (1 - 0.4 * k / n) for k in range(n + 1)], 4, stem_mat)
    yaw0 = r.uniform(0, math.pi)
    u0, u1 = pic['u0'], pic['u1']
    for k in range(ribbons):
        off = 0.0 if k == 0 else r.uniform(0.1, 0.7)
        span = length - off
        if span < 0.4:
            continue
        m = max(1, round(span / piece))
        pl = span / m
        for j in range(m):
            nr = max(2, round(pl / step))
            grid, uvs = [], []
            for q in range(nr + 1):
                d = off + pl * (j + q / nr)
                p, t, _, _ = path.at(d / length)
                tw = yaw0 + math.pi * k / ribbons + 0.45 * d
                sd = Vector((math.cos(tw), math.sin(tw), 0))
                sd = (sd - t * sd.dot(t)).normalized()
                fc = t.cross(sd)
                w = pl * widen * (0.85 + 0.15 * math.sin(d * 2.3 + k))  # metres per unit of u
                cup = fc * (0.06 * w * (u1 - u0))
                grid.append([p - sd * (w * (0.5 - u0)) + cup, p, p + sd * (w * (u1 - 0.5)) + cup])
                v = 1.0 - q / nr
                uvs.append([(u0, v), (0.5, v), (u1, v)])
            me.quad_strip(grid, leaf, uvs)
    me.new_part()
    return path


def koru(me, base, yaw, height, coil, mat, r0=0.022, segs=34, sides=8):
    """A fiddlehead: a stalk rising `height`, then curling over outward into
    a tightening spiral of radius `coil`."""
    d = Vector((math.cos(yaw), math.sin(yaw), 0))
    top = base + Z * height + d * (0.15 * height)
    c = top + d * coil
    pts, radii = [], []
    ns = max(3, segs // 3)
    for k in range(ns):
        t = k / ns
        pts.append(base + (top - base) * t + d * (0.05 * height * math.sin(math.pi * t)))
        radii.append(r0)
    nc = segs - ns
    for k in range(nc + 1):
        th = 2.3 * math.pi * k / nc
        rho = coil * math.exp(-0.3 * th)
        pts.append(c + (-d * math.cos(th) + Z * math.sin(th)) * rho)
        radii.append(r0 * (1.25 - 0.95 * (k / nc) ** 1.5))
    stem(me, pts, radii, sides, mat)


def lump(i, a, z, amount, scale=1.5):
    """Bark lumps: a radius factor from noise round and up a trunk."""
    return 1.0 + amount * K.noise_at(math.cos(a) * scale, math.sin(a) * scale, z * 0.55 + 3.1)


# ---------------------------------------------------------------- palms

def palm_coconut(lod, seed, name):
    """Coconut palm: slender ringed trunk leaning and curving, a crown of
    long arching fronds, coconuts, a dead frond or two hanging."""
    if lod == 0:
        return coconut0(seed, name)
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
    return me.finish(wind='plant')


def coconut0(seed, name):
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod0')
    h = r.uniform(9.0, 11.0)
    lean, lean_yaw = r.uniform(1.4, 2.4), r.uniform(0, 2 * math.pi)
    rings = 64
    path = trunk_path(h, rings, lean, lean_yaw, 0.0, r)
    ph = r.uniform(0, 6.28)
    zs = [p.z for p in path]
    radii = [0.165 - 0.035 * z / h + 0.15 * math.exp(-z / 0.45) + 0.008 * math.sin(z * 2.1 + ph) for z in zs]
    stem(me, path, radii, 16, m['palm_trunk'], side0=Vector((1, 0, 0)),
         bump=lambda i, a: lump(i, a, zs[i] * 2.5, 0.035, 2.0))
    # the root bole: short roots fanning into the ground
    for k in range(18):
        a = 2 * math.pi * (k + r.uniform(-0.3, 0.3)) / 18
        d = Vector((math.cos(a), math.sin(a), 0))
        z0 = r.uniform(0.08, 0.32)
        b = d * (radii[0] * 0.8) + Z * z0
        ln = r.uniform(0.25, 0.45)
        stem(me, [b, b + d * (ln * 0.5) - Z * (z0 * 0.55), b + d * ln - Z * (z0 + 0.06)], [0.03, 0.024, 0.016], 5,
             m['palm_trunk'])
    top = path[-1] + Z * 0.1
    # the crown's boss of leaf bases, and the spear of the next frond
    stem(me, [top - Z * 0.55, top - Z * 0.2, top + Z * 0.1, top + Z * 0.35], [0.17, 0.23, 0.2, 0.08], 14,
         m['palm_trunk'], side0=Vector((1, 0, 0)), bump=lambda i, a: lump(i, a, i * 3.0, 0.08, 3.0))
    me.new_part()
    stem(me, [top + Z * 0.2, top + Z * 0.8, top + Vector((0.05, 0.0, 1.35))], [0.05, 0.035, 0.004], 6, m['rachis'])
    me.new_part()
    pic = fit('palm-frond')
    nf = 24
    for i in range(nf):
        age = (i + 0.5) / nf
        yaw = i * 2.39996 + r.uniform(-0.12, 0.12)
        rise = math.radians(70 - 72 * age + r.uniform(-7, 7))
        ln = r.uniform(4.0, 5.0) * (0.78 + 0.22 * min(1.0, age * 2.5))
        base = top + Vector((math.cos(yaw) * 0.14, math.sin(yaw) * 0.14, 0.15 - 0.55 * age))
        frond0(me, base, yaw, rise, ln, 0.03 + 0.07 * age, r.uniform(1.6, 1.9), m['frond'], m['rachis'], r, pic,
               r0=0.045, bend=r.uniform(-0.25, 0.25), hang=0.02 + 0.07 * age,
               droop=math.radians(r.uniform(15, 30)), curl=r.uniform(0.3, 0.6),
               twist=r.uniform(-0.7, 0.7), groups=r.choice((4, 5, 6)), spread=0.25, sag=0.25, rows=24)
    for i in range(2):  # dead fronds hanging against the trunk
        yaw = r.uniform(0, 6.28)
        base = top + Vector((math.cos(yaw) * 0.16, math.sin(yaw) * 0.16, -0.6))
        frond0(me, base, yaw, math.radians(r.uniform(-84, -70)), r.uniform(2.8, 3.4), 0.0, 1.1, m['frond_dead'],
               m['rachis_dead'], r, pic, r0=0.04, rows=12, cols=3, segs=10,
               droop=1.15, curl=0.3, twist=0.3, groups=3, spread=0.25)
    for b in range(3):  # bunches of nuts under the crown
        a = r.uniform(0, 6.28)
        d = Vector((math.cos(a), math.sin(a), 0))
        s0 = top + d * 0.15 - Z * 0.35
        st = [s0, s0 + d * 0.25 - Z * 0.05, s0 + d * 0.4 - Z * 0.22]
        stem(me, st, [0.03, 0.025, 0.02], 6, m['stalk'])
        for k in range(r.randint(4, 6)):
            c = st[-1] + Vector((r.uniform(-0.17, 0.17), r.uniform(-0.17, 0.17), r.uniform(-0.25, 0.05)))
            me.blob(c, r.uniform(0.12, 0.15), m['coconut'], subdiv=2, scale=(1, 1, 1.15))
    return me.finish(wind='plant')


def palm_nikau(lod, seed, name):
    """Nikau, New Zealand's own palm: straight ringed trunk, a swollen green
    crownshaft, stiff fronds held up like a feather duster, red berries."""
    if lod == 0:
        return nikau0(seed, name)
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
    return me.finish(wind='plant')


def nikau0(seed, name):
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod0')
    h = r.uniform(5.5, 7.5)
    rings = 48
    path = trunk_path(h, rings, r.uniform(0.1, 0.4), r.uniform(0, 6.28), 0.0, r)
    zs = [p.z for p in path]
    # leaf-scar rings: a ridge every 0.36 m, softened
    radii = [0.15 - 0.03 * z / h + 0.05 * math.exp(-z / 0.3) + 0.004 * math.cos(2 * math.pi * z / 0.36) for z in zs]
    stem(me, path, radii, 16, m['nikau_trunk'], side0=Vector((1, 0, 0)),
         bump=lambda i, a: lump(i, a, zs[i] * 2.0, 0.025, 2.0))
    top = path[-1]
    # the crownshaft: bulging, its sheaths' edges spiralling up it
    n = 24
    cpts = [top - Z * 0.05 + Z * (1.3 * k / n) for k in range(n + 1)]
    crad = [0.125 + 0.115 * math.sin(math.pi * min(1.0, 1.1 * k / n)) ** 0.8 - 0.03 * (k / n) ** 3 for k in range(n + 1)]
    stem(me, cpts, crad, 20, m['crownshaft'], side0=Vector((1, 0, 0)), cap=True,
         bump=lambda i, a: 1.0 + 0.035 * ((a / (2 * math.pi) + 0.35 * i / n) % 1.0))
    tip = cpts[-1] - Z * 0.05
    pic = fit('palm-frond')
    nf = 16
    for i in range(nf):
        age = (i + 0.5) / nf
        yaw = i * 2.39996 + r.uniform(-0.12, 0.12)
        base = tip + Vector((math.cos(yaw) * 0.06, math.sin(yaw) * 0.06, -0.1 * age))
        frond0(me, base, yaw, math.radians(84 - 38 * age + r.uniform(-5, 5)), r.uniform(2.8, 3.6),
               0.02 + 0.05 * age, r.uniform(1.0, 1.2), m['nikau'], m['rachis'], r, pic, r0=0.035,
               bend=r.uniform(-0.12, 0.12), hang=0.02 + 0.04 * age, start=0.1,
               droop=-math.radians(r.uniform(22, 34)), curl=r.uniform(0.5, 0.8), twist=r.uniform(-0.25, 0.25),
               groups=2, spread=0.1, sag=0.15, rows=26)
    for c in range(2):  # flower stalks hung with red berries, below the crownshaft
        me.new_part()
        a = r.uniform(0, 6.28) + c * math.pi
        d = Vector((math.cos(a), math.sin(a), 0))
        b0 = top + d * 0.12 + Z * 0.02
        ped = [b0, b0 + d * 0.15 - Z * 0.05, b0 + d * 0.22 - Z * 0.15]
        stem(me, ped, [0.03, 0.026, 0.02], 6, m['stalk'])
        for k in range(9):
            ya = a + r.uniform(-1.1, 1.1)
            br = arch3(ped[-1], ya, math.radians(r.uniform(-50, -15)), r.uniform(0.35, 0.6), 0.6, 4)
            stem(me, br, [0.012, 0.011, 0.009, 0.007, 0.005], 4, m['stalk'])
            for q in range(3):
                p = br[1 + q] + Vector((r.uniform(-0.02, 0.02), r.uniform(-0.02, 0.02), -0.03))
                me.blob(p, r.uniform(0.03, 0.038), m['berries'], subdiv=1)
        me.new_part()
    return me.finish(wind='plant')


# ---------------------------------------------------------------- tree fern

def tree_fern(lod, seed, name):
    """Tree fern (mamaku / ponga): fibrous trunk, a wide crown of arching
    fronds, a skirt of old brown fronds, and koru unfurling at the top."""
    if lod == 0:
        return tree_fern0(seed, name)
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
    return me.finish(wind='plant')


def tree_fern0(seed, name):
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod0')
    h = r.uniform(4.0, 6.0)
    rings = 36
    path = trunk_path(h, rings, r.uniform(0.2, 0.6), r.uniform(0, 6.28), 0.05, r)
    zs = [p.z for p in path]
    radii = [0.19 - 0.04 * z / h + 0.13 * math.exp(-z / 0.55) for z in zs]
    stem(me, path, radii, 16, m['fern_trunk'], side0=Vector((1, 0, 0)), cap=True,
         bump=lambda i, a: lump(i, a, zs[i] * 4.0, 0.09, 2.5))
    # old stipe bases studding the upper trunk: blunt stubs, broken off
    for k in range(40):
        t = r.uniform(0.4, 0.97) ** 0.7
        i = int(t * rings)
        a = r.uniform(0, 6.28)
        d = Vector((math.cos(a), math.sin(a), 0))
        b = path[i] + d * (radii[i] * 0.8)
        ln = r.uniform(0.06, 0.14)
        stem(me, [b, b + d * (ln * 0.6) + Z * (ln * 0.15), b + d * ln + Z * (ln * 0.1)],
             [0.04, 0.032, 0.022], 6, m['fern_trunk'], cap=True)
    top = path[-1] + Z * 0.05
    pic = fit('fern-frond')
    nf = 20
    for i in range(nf):
        age = (i + 0.5) / nf
        yaw = i * 2.39996 + r.uniform(-0.15, 0.15)
        base = top + Vector((math.cos(yaw) * 0.1, math.sin(yaw) * 0.1, -0.12 * age))
        frond0(me, base, yaw, math.radians(60 - 58 * age + r.uniform(-6, 6)), r.uniform(2.7, 3.5),
               0.06 + 0.08 * age, r.uniform(0.9, 1.15), m['fern'], m['stipe'], r, pic, r0=0.032, sides=6,
               bend=r.uniform(-0.2, 0.2), hang=0.04 + 0.08 * age, flat=0.85,
               droop=math.radians(r.uniform(6, 16)), curl=r.uniform(0.3, 0.5), twist=r.uniform(-0.35, 0.35),
               groups=1, sag=0.2, rows=24, cols=3)
    for i in range(10):  # the skirt of dead fronds
        yaw = 2 * math.pi * (i + r.uniform(-0.3, 0.3)) / 10
        base = top - Z * 0.2 + Vector((math.cos(yaw) * 0.15, math.sin(yaw) * 0.15, 0))
        frond0(me, base, yaw, math.radians(r.uniform(-88, -74)), r.uniform(1.6, 2.3), 0.0, 0.75, m['fern_dead'],
               m['stipe'], r, pic, r0=0.025, sides=4, segs=8, rows=8, cols=2,
               droop=0.85, curl=0.3, twist=r.uniform(-0.4, 0.4))
    for k in range(4):  # koru unfurling in the middle
        me.new_part()
        a = k * 1.7 + r.uniform(-0.3, 0.3)
        koru(me, top + Vector((math.cos(a) * 0.06, math.sin(a) * 0.06, -0.05)), a, r.uniform(0.2, 0.55),
             r.uniform(0.07, 0.13), m['koru'], r0=0.022)
        me.new_part()
    return me.finish(wind='plant')


# ---------------------------------------------------------------- banana

def banana(lod, seed, name):
    """Banana clump: a main stem and suckers, broad paddle leaves (torn at
    the edges by the wind), a hanging bunch with its purple bell."""
    if lod == 0:
        return banana0(seed, name)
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
    return me.finish(wind='plant')


def banana0(seed, name):
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod0')
    stems = [(Vector((0, 0, 0)), r.uniform(2.6, 3.2), 8, True),
             (Vector((0.6, 0.35, 0)), r.uniform(1.3, 1.8), 5, False),
             (Vector((-0.45, 0.5, 0)), r.uniform(0.9, 1.3), 4, False)]
    pic = fit('banana-leaf', leaflets=False, slant=0.03)
    for base, h, nleaf, main in stems:
        rad = 0.15 if main else 0.09
        n = 14
        ph = r.uniform(0, 6.28)
        pts = [base + Vector((0.05 * (k / n) ** 2, 0.02 * math.sin(3 * k / n), h * k / n)) for k in range(n + 1)]
        # the pseudostem: leaf sheaths wrapped round each other, the outer
        # ones' edges standing proud as they spiral up, narrowing to the
        # crown where the leaves' stalks come out of it
        radii = [rad * (1.12 - 0.36 * (k / n) ** 1.3 + 0.12 * math.exp(-8 * k / n)) for k in range(n + 1)]
        stem(me, pts, radii, 20, m['banana_stem'], side0=Vector((1, 0, 0)), cap=True,
             bump=lambda i, a, ph=ph: 1.0 + 0.05 * ((2 * (a + ph) / (2 * math.pi) + 0.2 * i / n) % 1.0))
        top = pts[-1]
        for i in range(nleaf):
            age = (i + 0.5) / nleaf
            yaw = i * 2.39996 + ph + r.uniform(-0.2, 0.2)
            rise = math.radians(80 - 50 * age + r.uniform(-6, 6))
            ln = r.uniform(2.1, 2.7) * (1 if main else 0.66)
            young = age < 0.2
            out = Vector((math.cos(yaw), math.sin(yaw), 0)) * (radii[-1] * 0.45)
            frond0(me, top + out - Z * (0.25 + 0.15 * age), yaw, rise, ln + 0.2, 0.06 + 0.1 * age,
                   r.uniform(0.6, 0.72) * (1 if main else 0.75), m['banana'], m['rachis'], r, pic,
                   r0=0.04 if main else 0.028, sides=6, segs=20, start=0.2,
                   bend=r.uniform(-0.15, 0.15), hang=0.05 + 0.12 * age, flat=0.8,
                   droop=-0.35 if young else math.radians(r.uniform(14, 32)), curl=0.25 if young else 0.45,
                   twist=r.uniform(-0.3, 0.3), groups=2 if young else r.randint(6, 9),
                   spread=0.04 if young else 0.22, sag=0.3, rows=20, cols=4)
        # the next leaf, still rolled up
        me.new_part()
        stem(me, [top, top + Vector((0.02, 0.01, 0.5)), top + Vector((0.05, 0.03, 1.0 if main else 0.6))],
             [0.045 if main else 0.03, 0.03, 0.004], 8, m['banana'])
        me.new_part()
        if main:
            for k in range(2):  # dead leaves hanging down the stem
                yaw = r.uniform(0, 6.28)
                d = Vector((math.cos(yaw), math.sin(yaw), 0))
                frond0(me, top + d * (radii[-1] * 0.7) - Z * (0.35 + 0.25 * k), yaw, math.radians(r.uniform(-82, -70)),
                       r.uniform(1.4, 1.8), 0.0, 0.5, m['banana_dead'], m['rachis_dead'], r, pic, r0=0.025, segs=10,
                       rows=10, cols=3, start=0.15, droop=1.0, curl=0.5, twist=0.4, groups=3, spread=0.3)
            # the bunch: a stalk arching over and down, hands of fingers
            # curving up round it, the purple bell at its end
            me.new_part()
            a = r.uniform(0, 6.28)
            stalk = arch3(top, a, math.radians(25), 1.1, 0.9, 10)
            stem(me, stalk, [0.04 - 0.012 * k / 10 for k in range(11)], 8, m['stalk'])
            for hnd in range(5):
                p, t, s, up = Path(stalk).at(0.35 + 0.1 * hnd)
                for k in range(11):
                    ang = 2 * math.pi * (k + 0.5 * (hnd % 2)) / 11
                    out = (s * math.cos(ang) + up * math.sin(ang)).normalized()
                    b = p + out * 0.035
                    ln = r.uniform(0.15, 0.19) * (1 - 0.07 * hnd)
                    curve = [b, b + out * (ln * 0.35) + Z * (ln * 0.05), b + out * (ln * 0.55) + Z * (ln * 0.45),
                             b + out * (ln * 0.6) + Z * (ln * 0.95)]
                    stem(me, curve, [0.011, 0.019, 0.02, 0.007], 6, m['fruit'])
            end = stalk[-1]
            bell = [end + Z * 0.02, end - Z * 0.06, end - Z * 0.16, end - Z * 0.26, end - Z * 0.33]
            stem(me, bell, [0.02, 0.065, 0.075, 0.055, 0.004], 12, m['bell'])
            me.new_part()
    return me.finish(wind='plant')


# ---------------------------------------------------------------- the canopy tree

def leaf_clump(me, c, radius, n, size, mat, r, flat=0.5):
    """Leaf cards over a flattened dome: a lump of crown (one wind part)."""
    me.new_part()
    for k in range(n):
        a = r.uniform(0, 2 * math.pi)
        e = r.uniform(-0.2, 1.0)
        p = c + Vector((math.cos(a) * radius * (1 - 0.4 * e), math.sin(a) * radius * (1 - 0.4 * e), e * radius * flat))
        me.card(p - Z * size * 0.4, size, size, mat, yaw=a + math.pi / 2 + r.uniform(-0.5, 0.5),
                tilt=r.uniform(-0.9, 0.9), bend=0.25)
    me.new_part()


def buttress_tree(lod, seed, name):
    """A rainforest giant: tall straight trunk on plank buttresses with
    surface roots, branching high into a broad crown, lianas hanging."""
    if lod == 0:
        return buttress0(seed, name)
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
    tips, mids = [], []
    for i in range(prim):
        a = 2 * math.pi * (i + r.uniform(-0.2, 0.2)) / prim
        start = path[int(rings * r.uniform(0.72, 0.9))]
        ln = r.uniform(6.0, 8.5)
        br = arch(start, a, math.radians(r.uniform(30, 48)), ln, 0.012, {0: 5, 1: 3, 2: 2}[lod])
        me.new_part()
        me.tube(br, [0.24 * (1 - 0.6 * k / (len(br) - 1)) for k in range(len(br))], {0: 8, 1: 5, 2: 4}[lod], m['bark'])
        mids.append(br[len(br) // 2])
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
    # the vines lod 0 hangs from its branches, as plain strips
    segs = {1: 4, 2: 2}[lod]
    for i in range({1: 5, 2: 3}[lod]):
        top = mids[i % len(mids)] + Vector((r.uniform(-0.6, 0.6), r.uniform(-0.6, 0.6), -0.1))
        ln = r.uniform(3.0, 7.0)
        pts = [top + Vector((0.2 * math.sin(k + i), 0, -ln * k / segs)) for k in range(segs + 1)]
        me.new_part()
        me.ribbon(pts, [0.4] * (segs + 1), m['vine'], hint=Vector((0, 1, 0)), v0=ln / 1.1, v1=0.0)
        me.new_part()
    return me.finish(wind='plant')


def buttress_base(me, mat, centre, rad, planks, rings=18, below=0.3, na=6, ns=9, nt=4):
    """The foot of a rainforest giant as one surface: at each height the
    trunk's section is its circle with the planks standing out of it, each
    plank a thin snaking wall (`th` thick, filleted where it leaves the
    trunk) that reaches `reach` from the axis at the ground and falls back
    into the trunk at height `h` along a concave top edge. So the planks
    grow out of the trunk with no seam. Strips per side, tip and the arcs
    between planks (bark laid flat on each plank face), welded. Returns
    each plank's outer end on the ground and its heading."""
    hmax = max(p['h'] for p in planks)
    r0g = rad(0.0)
    zs = [hmax * (k / rings) ** 1.7 for k in range(rings + 1)]
    zs = [-below] + zs
    nb = len(planks)

    def theta(p, rho):
        return p['a'] + p['snake'] * math.sin(math.pi * min(1.0, max(0.0, (rho - r0g) / (p['reach'] - r0g))))

    def heading(th):
        return Vector((math.cos(th), math.sin(th), 0))

    # per ring, per plank: side- (root to end), tip (end - to end +), side+ (end to root)
    secs = []
    for z in zs:
        zc = max(0.0, z)
        c = centre(zc)
        c = Vector((c.x, c.y, z))
        rt = rad(zc)
        ring = []
        for p in planks:
            fade = max(0.0, 1.0 - zc / p['h'])
            lz = (p['reach'] - rt) * fade ** 2.2
            k = min(1.0, 3.0 * fade)
            side_m, side_p, us = [], [], []
            for j in range(ns + 1):
                rho = rt + lz * (j / ns) ** 1.5
                q = (rho - rt) / (p['reach'] - r0g)
                hw = k * (p['th'] / 2 * (1 - 0.45 * q) + 0.14 * math.exp(-(rho - rt) / 0.25))
                th = theta(p, rho)
                cp = c + heading(th) * rho
                nrm = Vector((-math.sin(th), math.cos(th), 0))
                side_m.append(cp - nrm * hw)
                side_p.append(cp + nrm * hw)
                us.append(rho)
            th = theta(p, rt + lz)
            e = c + heading(th) * (rt + lz)
            nrm = Vector((-math.sin(th), math.cos(th), 0))
            o = heading(th)
            hw = k * (p['th'] / 2 * (1 - 0.45 * lz / (p['reach'] - r0g)) + 0.14 * math.exp(-lz / 0.25))
            tip = [e + (-nrm * math.cos(math.pi * j / nt) + o * math.sin(math.pi * j / nt)) * hw for j in range(nt + 1)]
            ring.append(dict(m=side_m, p=list(reversed(side_p)), u=us, tip=tip, hw=hw, c=c, rt=rt))
        secs.append(ring)
    strips = []  # (rows of points, rows of uvs) in order round the trunk
    for i, p in enumerate(planks):
        # side -
        strips.append(([s[i]['m'] for s in secs], [[(u, z) for u in s[i]['u']] for s, z in zip(secs, zs)]))
        # tip: v up its edge
        rows, uvs, v = [], [], 0.0
        for k, s in enumerate(secs):
            if k:
                v += (s[i]['tip'][nt // 2] - secs[k - 1][i]['tip'][nt // 2]).length
            rows.append(s[i]['tip'])
            uvs.append([(math.pi * s[i]['hw'] * j / nt, v) for j in range(nt + 1)])
        strips.append((rows, uvs))
        # side +
        strips.append(([s[i]['p'] for s in secs], [[(-u, z) for u in reversed(s[i]['u'])] for s, z in zip(secs, zs)]))
        # the trunk between this plank and the next
        rows, uvs = [], []
        for s, z in zip(secs, zs):
            c, rt = s[i]['c'], s[i]['rt']
            a0 = s[i]['p'][-1]
            a1 = s[(i + 1) % nb]['m'][0]
            t0 = math.atan2(a0.y - c.y, a0.x - c.x)
            t1 = math.atan2(a1.y - c.y, a1.x - c.x)
            t1 = t0 + (t1 - t0) % (2 * math.pi)
            if t1 - t0 > 1.5 * math.pi:  # roots touching: no trunk between them
                t1 = t0
            r_0, r_1 = (a0 - c).xy.length, (a1 - c).xy.length
            row, ur = [], []
            for j in range(na + 1):
                f = j / na
                t = t0 + (t1 - t0) * f
                rr = r_0 + (r_1 - r_0) * f
                row.append(c + Vector((math.cos(t) * rr, math.sin(t) * rr, 0)))
                ur.append((0.75 * (t0 + (t1 - t0) * f), z))
            rows.append(row)
            uvs.append(ur)
        strips.append((rows, uvs))
    built = [me.quad_strip(rows, mat, uvs) for rows, uvs in strips]
    weld = {}
    for k, vs in enumerate(built):
        nxt = built[(k + 1) % len(built)]
        for a, b in zip(vs, nxt):
            weld[b[0]] = a[-1]
    bmesh.ops.weld_verts(me.bm, targetmap=weld)
    ends = []
    for i, p in enumerate(planks):
        th = theta(p, p['reach'])
        c = centre(0.0)
        ends.append((Vector((c.x, c.y, 0)) + heading(th) * p['reach'], th))
    return ends


def grow(me, r, m, p, d, length, rad, level, cfg, axis, out, pic):
    """One branch of the crown and, recursively, what grows from it: a
    tube that bends up (or droops) as it goes, children leaving it at
    angles round it and spreading outward from the trunk, leaf cards along
    the last twigs. Each branch of level 1 with all it carries is one wind
    part. `out` collects (point, level, its run) for lianas and ferns;
    `pic` is the leaf picture's fit."""
    c = cfg[level]
    n = c['segs']
    pts, dd = [p], d.normalized()
    for k in range(n):
        wig = Vector((r.gauss(0, 1), r.gauss(0, 1), r.gauss(0, 1))) * c['wig']
        dd = (dd + Z * (c['up'] / n) + wig / n).normalized()
        pts.append(pts[-1] + dd * (length / n))
    radii = [rad * (1 - (1 - c['tipr']) * (k / n) ** 0.9) for k in range(n + 1)]
    if level == 1:
        me.new_part()
    path = stem(me, pts, radii, c['sides'], m['bark'])
    out.append((pts[n // 2], level, pts[n // 2] - pts[0]))
    if 'kids' in c:
        for k in range(c['kids']):
            t = c['t0'] + (1 - c['t0']) * (k + r.uniform(0.15, 0.85)) / c['kids']
            q, tg, sd, up = path.at(t)
            roll = k * 2.39996 + r.uniform(-0.4, 0.4)
            perp = sd * math.cos(roll) + up * math.sin(roll)
            ang = math.radians(r.uniform(*c['angle']))
            nd = tg * math.cos(ang) + perp * math.sin(ang)
            o = Vector((q.x - axis.x, q.y - axis.y, 0))
            o = o.normalized() if o.length > 1e-3 else Vector((1, 0, 0))
            nd = (nd + o * c['out'] + Z * c['rise']).normalized()
            rr = rad * (1 - (1 - c['tipr']) * t ** 0.9) * c['rr']
            grow(me, r, m, q - tg * (rr * 0.5), nd, length * c['ratio'] * r.uniform(0.8, 1.15), rr, level + 1, cfg,
                 axis, out, pic)
    if 'cards' in c:
        for k in range(c['cards']):
            t = 0.25 + 0.75 * (k + r.uniform(0.0, 0.6)) / c['cards']
            q, tg, sd, up = path.at(min(1.0, t))
            o = Vector((q.x - axis.x, q.y - axis.y, 0))
            o = o.normalized() if o.length > 1e-3 else Vector((1, 0, 0))
            along = (tg + o * 0.35 + Z * 0.15 + Vector((r.gauss(0, 0.45), r.gauss(0, 0.45), r.gauss(0, 0.3)))).normalized()
            face = (Z * 0.8 + o * 0.5 + Vector((r.gauss(0, 0.5), r.gauss(0, 0.5), r.gauss(0, 0.3)))).normalized()
            s = c['leaf'] * r.uniform(0.8, 1.2)
            leaf_card(me, q + along * (0.3 * s), along, face, s, m['leaves'], pic, cup=0.1, bend=0.12, rows=2)
    if level == 1:
        me.new_part()


# Sized for the renderer's 30k-triangle tree budget: 228 twigs with four
# cards each (8 triangles a card), the cards larger to keep the crown as full.
CROWN = [
    # limbs
    dict(segs=8, sides=10, up=0.1, wig=0.12, tipr=0.45, kids=3, t0=0.4, angle=(22, 40), out=0.55, rise=0.0,
         ratio=0.58, rr=0.75),
    # branches
    dict(segs=5, sides=6, up=0.1, wig=0.2, tipr=0.4, kids=4, t0=0.3, angle=(30, 55), out=0.35, rise=0.08,
         ratio=0.6, rr=0.7),
    # sub-branches
    dict(segs=3, sides=5, up=0.05, wig=0.25, tipr=0.45, kids=3, t0=0.25, angle=(30, 60), out=0.25, rise=0.1,
         ratio=0.6, rr=0.7, cards=2, leaf=1.5),
    # twigs, in leaf
    dict(segs=2, sides=3, up=-0.15, wig=0.3, tipr=0.3, cards=4, leaf=1.6),
]


def buttress0(seed, name):
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod0')
    h = r.uniform(23.0, 27.0)
    lean, lean_yaw = r.uniform(0.3, 0.9), r.uniform(0, 6.28)
    wob = r.uniform(0, 6.28)

    def centre(z):
        off = lean * (z / h) ** 1.8
        return Vector((math.cos(lean_yaw) * off + 0.12 * math.sin(z * 0.45 + wob),
                       math.sin(lean_yaw) * off + 0.1 * math.sin(z * 0.31 + 2 * wob), z))

    def rad(z):
        return 0.58 - 0.26 * (z / h) ** 0.7 + 0.24 * math.exp(-z / 1.6)

    nb = 6
    planks = []
    for i in range(nb):
        planks.append(dict(a=2 * math.pi * (i + r.uniform(-0.18, 0.18)) / nb, reach=r.uniform(2.4, 3.8),
                           h=r.uniform(3.2, 5.0), th=r.uniform(0.13, 0.2), snake=r.uniform(-0.12, 0.12)))
    planks.sort(key=lambda p: p['a'])
    ends = buttress_base(me, m['bark'], centre, rad, planks, rings=12, ns=6)
    hb = max(p['h'] for p in planks)
    top_z = 0.8 * h
    n = 40
    zs = [hb - 0.1 + (top_z - hb + 0.1) * k / n for k in range(n + 1)]
    stem(me, [centre(z) for z in zs], [rad(z) for z in zs], 16, m['bark'], side0=Vector((1, 0, 0)), cap=True,
         bump=lambda i, a: lump(i, a, zs[i], 0.05, 1.3))
    # surface roots running on from the planks' ends, half sunk, forking
    for e, th in ends:
        for f in range(2):
            d0 = th + (r.uniform(-0.5, 0.5) if f else 0.0)
            ln = r.uniform(2.0, 3.6) * (0.6 if f else 1.0)
            st = e if not f else e + Vector((math.cos(th), math.sin(th), 0)) * r.uniform(0.6, 1.4)
            pts = []
            for k in range(9):
                t = k / 8
                a = d0 + 0.35 * math.sin(t * 3.0 + f + th)
                pts.append(st + Vector((math.cos(a), math.sin(a), 0)) * (ln * t) + Z * (0.06 - 0.07 * t))
            rr = 0.17 if not f else 0.1
            stem(me, pts, [rr * (1 - 0.7 * k / 8) for k in range(9)], 6, m['bark'],
                 side0=Vector((-math.sin(d0), math.cos(d0), 0)), flat=0.7)
    # the crown
    out = []
    pic = fit('jungle-leaves', leaflets=False)
    nl = 6
    for i in range(nl):
        a = 2 * math.pi * (i + r.uniform(-0.2, 0.2)) / nl
        z = h * r.uniform(0.62, 0.76)
        rise = math.radians(r.uniform(18, 38))
        d = Vector((math.cos(a) * math.cos(rise), math.sin(a) * math.cos(rise), math.sin(rise)))
        me.new_part()
        grow(me, r, m, centre(z), d, r.uniform(8.5, 10.5), 0.3, 0, CROWN, centre(z), out, pic)
        me.new_part()
    # leader: the trunk's own top, up into the crown
    me.new_part()
    grow(me, r, m, centre(top_z - 0.5), (Z + Vector((r.gauss(0, 0.15), r.gauss(0, 0.15), 0))).normalized(),
         r.uniform(4.0, 5.5), 0.3, 1, CROWN, centre(top_z), out, pic)
    me.new_part()
    limbs = [o for o in out if o[1] == 0]
    branches = [o for o in out if o[1] == 1]
    # lianas: hanging from limbs in long loops to the ground, one with a
    # thinner one twined round it, and one climbing the trunk
    for i in range(3):
        me.new_part()
        p, _, _ = limbs[i % len(limbs)]
        g = Vector((p.x * 0.7 + r.uniform(-1.5, 1.5), p.y * 0.7 + r.uniform(-1.5, 1.5), -0.1))
        sw = Vector((r.uniform(-1.0, 1.0), r.uniform(-1.0, 1.0), 0))
        pts = [p.lerp(g, t) + sw * math.sin(math.pi * t) * 1.4 + Vector((0.25 * math.sin(t * 9 + i), 0.25 * math.cos(t * 7 + i), 0))
               for t in (k / 30 for k in range(31))]
        stem(me, pts, [0.055 - 0.015 * k / 30 for k in range(31)], 6, m['liana'])
        if i == 0:
            path = Path(pts)
            tw = []
            for k in range(60):
                q, tg, sd, up = path.at(k / 59)
                a = k * 0.82
                tw.append(q + (sd * math.cos(a) + up * math.sin(a)) * 0.075)
            stem(me, tw, [0.022] * 60, 5, m['liana'])
        me.new_part()
    me.new_part()
    a0 = (planks[0]['a'] + planks[1]['a']) / 2
    pts = []
    for k in range(41):
        z = 0.75 * h * k / 40
        a = a0 + (0.0 if z < hb else 2 * math.pi * 1.4 * (z - hb) / (0.75 * h - hb))
        c = centre(z)
        rr = rad(z) * (1.06 if z >= hb else 1.0) + 0.05
        pts.append(c + Vector((math.cos(a) * rr, math.sin(a) * rr, 0)))
    stem(me, pts, [0.06 - 0.025 * k / 40 for k in range(41)], 6, m['liana'])
    me.new_part()
    # bird's-nest ferns where limbs leave the trunk and along them; vines
    # hanging from the branches (the kit's vines: the renderer takes no
    # piece that hangs on its own)
    nest = fit('banana-leaf', leaflets=False, slant=0.03)
    for i in range(3):
        p, _, dv = limbs[(2 * i + 1) % len(limbs)]
        c = p - dv * (0.8 if i < 2 else 0.0) + Z * 0.15
        me.new_part()
        for k in range(8):
            a = 2 * math.pi * k / 8 + r.uniform(-0.25, 0.25)
            frond0(me, c, a, math.radians(r.uniform(30, 70)), r.uniform(0.8, 1.2), 0.25, r.uniform(0.26, 0.33),
                   m['nest'], m['rachis'], r, nest, r0=0.012, sides=4, segs=8, rows=8, cols=2, start=0.08,
                   droop=math.radians(15), curl=0.4, twist=r.uniform(-0.4, 0.4))
        me.new_part()
    vpic = fit('vine-leaves', leaflets=False)
    for i in range(8):
        p, _, _ = branches[(2 * i + 1) % len(branches)]
        strand(me, p, r.uniform(3.0, 7.5), r, m['vine'], m['liana'], vpic, ribbons=2)
    return me.finish(wind='plant')


# ---------------------------------------------------------------- vines

def vines(lod, seed, name):
    """A curtain of vines hanging from 7 m: leafy strands and two woody
    lianas, for the edge of the canopy or a branch over the road."""
    if lod == 0:
        return vines0(seed, name)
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
        me.new_part()  # each strand sways at its own phase
        me.ribbon(pts, [0.42 * (0.6 + 0.4 * math.sin(math.pi * min(1, 0.15 + k / segs)))
                        for k in range(segs + 1)], m['vine'], hint=Vector((0, 1, 0)), v0=ln / 1.1, v1=0.0)
        if lod == 0:
            me.tube(pts, [0.012] * len(pts), 4, m['liana'])
        me.new_part()
    if lod < 2:
        for i in range(2):
            a = Vector((r.uniform(-1.8, -0.5), r.uniform(-0.3, 0.3), top))
            b = Vector((r.uniform(0.5, 1.8), r.uniform(-0.3, 0.3), top - r.uniform(0, 1.5)))
            loop = r.uniform(2.5, 4.5)
            pts = [a.lerp(b, k / 10) - Z * loop * math.sin(math.pi * k / 10) for k in range(11)]
            me.tube(pts, [0.035] * len(pts), 5 if lod == 0 else 3, m['liana'])
            me.new_part()
    # the branch they hang from
    me.tube([Vector((-2.2, 0, top + 0.1)), Vector((0, 0.1, top + 0.25)), Vector((2.2, 0, top + 0.05))],
            [0.14, 0.12, 0.09], {0: 8, 1: 5, 2: 4}[lod], m['bark'])
    return me.finish(wind='hang')


def vines0(seed, name):
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod0')
    top = 7.0
    # the branch: thick where it leaves its tree (off to -x), tapering past
    # the curtain, lumpy, with a few leafy twigs on top
    bpts = [Vector((-2.6 + 5.2 * k / 24, 0.12 * math.sin(k * 0.5), top + 0.1 + 0.18 * math.sin(math.pi * k / 24)))
            for k in range(25)]
    stem(me, bpts, [0.17 - 0.1 * k / 24 for k in range(25)], 10, m['bark'], cap=True,
         bump=lambda i, a: lump(i, a, i * 0.6, 0.08, 1.5))
    vpic = fit('vine-leaves', leaflets=False)
    n = 18
    for i in range(n):
        x = -1.9 + 3.8 * (i + r.uniform(-0.4, 0.4)) / (n - 1)
        k = min(24, max(0, round((x + 2.6) / 5.2 * 24)))
        p = bpts[k] + Vector((0, r.uniform(-0.14, 0.14), -0.08))
        strand(me, p, r.uniform(2.5, 6.8), r, m['vine'], m['liana'], vpic, piece=r.uniform(1.3, 1.7), ribbons=3,
               sway=r.uniform(0.15, 0.45))
    for i in range(2):  # woody lianas looping under the branch
        me.new_part()
        a = bpts[r.randint(2, 9)]
        b = bpts[r.randint(14, 22)]
        loop = r.uniform(2.5, 4.5)
        pts = [a.lerp(b, k / 40) - Z * loop * math.sin(math.pi * k / 40)
               + Vector((0, 0.15 * math.sin(k * 0.4 + i), 0)) for k in range(41)]
        stem(me, pts, [0.04 - 0.01 * math.sin(math.pi * k / 40) for k in range(41)], 7, m['liana'])
        me.new_part()
    me.new_part()
    for k in range(5):
        q = bpts[r.randint(3, 22)]
        along = Vector((r.uniform(-0.6, 0.6), r.uniform(-0.6, 0.6), 1.0)).normalized()
        face = Vector((r.uniform(-1, 1), r.uniform(-1, 1), 0.6)).normalized()
        leaf_card(me, q + along * 0.3, along, face, 0.8, m['leaves'], fit('jungle-leaves', leaflets=False))
    me.new_part()
    return me.finish(wind='hang')


# ---------------------------------------------------------------- undergrowth

def undergrowth_broadleaf(lod, seed, name):
    """Elephant-ear clump: big heart-shaped leaves on long stalks, with
    smaller leaves filling the base."""
    if lod == 0:
        return broadleaf0(seed, name)
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    n = {0: 12, 1: 7, 2: 4}[lod]
    for i in range(n):
        yaw = 2 * math.pi * (i + r.uniform(-0.3, 0.3)) / n
        ln = r.uniform(0.7, 1.25)
        pet = arch(Vector((r.uniform(-0.1, 0.1), r.uniform(-0.1, 0.1), 0)), yaw, math.radians(r.uniform(58, 78)), ln, 0.15, 3)
        me.new_part()
        if lod < 2:
            me.tube(pet, [0.025, 0.022, 0.02, 0.016], 4, m['stalk'])
        s = r.uniform(0.65, 0.9) * (1.2 if lod == 2 else 1)
        me.card(pet[-1] - Z * 0.05, s, s * 1.1, m['taro'], yaw=yaw + math.pi / 2, tilt=-math.radians(r.uniform(35, 65)),
                bend=0.3)
        me.new_part()
    if lod < 2:
        for i in range(6 if lod == 0 else 3):
            a = r.uniform(0, 6.28)
            me.card(Vector((math.cos(a) * 0.3, math.sin(a) * 0.3, 0)), 0.7, 0.6, m['leaves'], yaw=a, tilt=r.uniform(-0.6, 0.6),
                    bend=0.2)
    return me.finish(wind='plant')


def taro_leaf(me, at, yaw, hang, size, mat, r, pic, notch=0.3, cols=8, rows=8):
    """An elephant-ear leaf (its picture tip up, cropped to the leaf: `pic`,
    see fit) `size` metres long on its stalk's end `at`, the stalk joined
    to the blade's back `notch` of the way up from the lobes: the blade
    points out toward yaw and `hang` radians below level, its halves folded
    back from the midrib, the tip curling under, the lobes lifting and the
    edge rippling."""
    f = Vector((math.cos(yaw) * math.cos(hang), math.sin(yaw) * math.cos(hang), -math.sin(hang)))
    s = Vector((-math.sin(yaw), math.cos(yaw), 0))
    up = f.cross(s)
    if up.z < 0:
        up = -up
    fold = r.uniform(0.18, 0.32)
    cupv = r.uniform(0.2, 0.35)
    ph = r.uniform(0, 6.28)
    u0, u1, v0, v1 = pic['u0'], pic['u1'], pic['v0'], pic['v1']
    k = size / max(1e-3, v1 - v0)
    up_ = pic['tipup'] > 0.5  # else the picture is turned half round
    grid, uvs = [], []
    for i in range(rows + 1):
        t = i / rows
        v = v0 + (v1 - v0) * (t if up_ else 1 - t)
        a = (t - notch) * size
        row, ur = [], []
        for j in range(cols + 1):
            u = u0 + (u1 - u0) * j / cols
            x = (0.5 - u) * k * (1 if up_ else -1)
            e = 2 * abs(j / cols - 0.5)
            ripple = 0.025 * size * math.sin(9 * u + 7 * t + ph) * e * e
            lift = -fold * abs(x) - cupv * a * abs(a) / size + ripple + (0.1 * size * (notch - t) if t < notch else 0.0)
            row.append(at + f * a + s * x + up * lift)
            ur.append((u, v))
        grid.append(row)
        uvs.append(ur)
    me.quad_strip(grid, mat, uvs)


def broadleaf0(seed, name):
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod0')
    pic = fit('taro-leaf', leaflets=False)
    n = 16
    for i in range(n):
        age = (i + 0.5) / n
        yaw = i * 2.39996 + r.uniform(-0.2, 0.2)
        ln = r.uniform(0.75, 1.3) * (0.7 + 0.3 * age)
        b = Vector((r.uniform(-0.12, 0.12), r.uniform(-0.12, 0.12), -0.02))
        pet = arch3(b, yaw, math.radians(r.uniform(62, 80) - 18 * age), ln, 0.12 + 0.12 * age, 7)
        me.new_part()
        stem(me, pet, [0.03 - 0.016 * k / 7 for k in range(8)], 6, m['stalk'])
        s = r.uniform(0.6, 0.95) * (0.75 + 0.25 * age)
        taro_leaf(me, pet[-1] + Z * 0.02, yaw + r.uniform(-0.3, 0.3), math.radians(r.uniform(25, 60)), s, m['taro'], r, pic)
        me.new_part()
    for i in range(7):  # young leaves low in the clump
        a = r.uniform(0, 6.28)
        me.new_part()
        b = Vector((math.cos(a) * 0.15, math.sin(a) * 0.15, 0))
        pet = arch3(b, a, math.radians(r.uniform(50, 70)), r.uniform(0.25, 0.4), 0.3, 4)
        stem(me, pet, [0.016, 0.014, 0.012, 0.01, 0.008], 5, m['stalk'])
        taro_leaf(me, pet[-1], a, math.radians(r.uniform(10, 40)), r.uniform(0.3, 0.42), m['taro'], r, pic, cols=4, rows=5)
        me.new_part()
    return me.finish(wind='plant')


def undergrowth_fern(lod, seed, name):
    """Ground fern clump: a shuttlecock of arching fronds."""
    if lod == 0:
        return ground_fern0(seed, name)
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod{lod}')
    n, segs = {0: 18, 1: 10, 2: 6}[lod], {0: 6, 1: 4, 2: 2}[lod]
    for i in range(n):
        yaw = 2 * math.pi * (i + r.uniform(-0.35, 0.35)) / n
        frond(me, Vector((0, 0, 0.05)), yaw, math.radians(r.uniform(38, 72)), r.uniform(0.9, 1.5),
              r.uniform(0.32, 0.45) * (1.2 if lod == 2 else 1), r.uniform(0.22, 0.35), m['fern'], segs, fold=0.06, start=0.1)
    return me.finish(wind='plant')


def ground_fern0(seed, name):
    r = random.Random(seed)
    m = mats()
    me = K.Mesh(f'{name}-lod0')
    pic = fit('fern-frond')
    n = 24
    for i in range(n):
        age = (i + 0.5) / n
        yaw = i * 2.39996 + r.uniform(-0.25, 0.25)
        b = Vector((math.cos(yaw) * 0.05, math.sin(yaw) * 0.05, 0.03))
        frond0(me, b, yaw, math.radians(78 - 40 * age + r.uniform(-6, 6)), r.uniform(0.8, 1.45) * (0.75 + 0.25 * age),
               0.18 + 0.2 * age, r.uniform(0.32, 0.44), m['fern'], m['stipe'], r, pic, r0=0.009, sides=4,
               segs=9, rows=11, cols=2, bend=r.uniform(-0.2, 0.2), hang=0.05 + 0.1 * age, flat=1.0,
               droop=math.radians(r.uniform(5, 15)), curl=0.35,
               twist=r.uniform(-0.4, 0.4), sag=0.2)
    for k in range(3):
        me.new_part()
        a = k * 2.1 + r.uniform(-0.3, 0.3)
        koru(me, Vector((math.cos(a) * 0.04, math.sin(a) * 0.04, 0.0)), a, r.uniform(0.15, 0.3), r.uniform(0.035, 0.05),
             m['koru'], r0=0.008, segs=24, sides=5)
        me.new_part()
    return me.finish(wind='plant')


def undergrowth_shrub(lod, seed, name):
    """A dense shrub of glossy leaves, a dome about 1.6 m high."""
    if lod == 0:
        return shrub0(seed, name)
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
        me.new_part()
        me.card(p - Z * size * 0.4, size, size, m['leaves'], yaw=a + math.pi / 2 + r.uniform(-0.6, 0.6),
                tilt=r.uniform(-0.8, 0.8), bend=0.25)
        me.new_part()
    return me.finish(wind='plant')


SHRUB = [
    dict(segs=4, sides=6, up=0.25, wig=0.25, tipr=0.5, kids=3, t0=0.35, angle=(20, 35), out=0.25, rise=0.3,
         ratio=0.55, rr=0.7),
    dict(segs=3, sides=5, up=0.1, wig=0.3, tipr=0.4, kids=3, t0=0.3, angle=(25, 45), out=0.3, rise=0.2,
         ratio=0.65, rr=0.7, cards=2, leaf=0.55),
    dict(segs=2, sides=4, up=-0.05, wig=0.3, tipr=0.3, cards=4, leaf=0.55),
]


def shrub0(seed, name):
    r = random.Random(seed)
    m = dict(mats())
    m['bark'] = m['liana']
    me = K.Mesh(f'{name}-lod0')
    out = []
    pic = fit('jungle-leaves', leaflets=False)
    for i in range(7):
        a = 2 * math.pi * (i + r.uniform(-0.3, 0.3)) / 7
        rise = math.radians(r.uniform(58, 80))
        d = Vector((math.cos(a) * math.cos(rise), math.sin(a) * math.cos(rise), math.sin(rise)))
        me.new_part()
        grow(me, r, m, Vector((math.cos(a) * 0.05, math.sin(a) * 0.05, -0.02)), d, r.uniform(1.0, 1.3), 0.03, 0, SHRUB,
             Vector((0, 0, 0)), out, pic)
        me.new_part()
    return me.finish(wind='plant')
