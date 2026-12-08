"""The two kit scenes: a road through a small New Zealand town, and a road
through jungle. Both built from the kits the way the app would: pieces
placed along a road, the level of detail picked by distance from the
rider, far things as cards and kept out of the shadows.

The town's houses come from footprints made up here the way map data gives
them (rectangles, L and T shapes, the odd skewed lot), each with a level
count, a style and a front facing the street.
"""

import math
import random

import bpy
import bmesh
from mathutils import Vector, noise

import kit_common as K
import lookdev as L
import town as T

Z = Vector((0, 0, 1))


def smooth(a, b, t):
    t = max(0.0, min(1.0, (t - a) / (b - a)))
    return t * t * (3 - 2 * t)


def fbm(x, y, octaves=4):
    s, a, f = 0.0, 1.0, 1.0
    for _ in range(octaves):
        s += a * noise.noise(Vector((x * f, y * f, 0.71)))
        a *= 0.5
        f *= 2.03
    return s


def place(src, loc, yaw=0.0, scale=1.0, shadow=True, name=None):
    o = bpy.data.objects.new(name or src.name + '.i', src.data)
    o.location = loc
    o.rotation_euler = (0, 0, yaw)
    o.scale = (scale, scale, scale)
    o.visible_shadow = shadow
    bpy.context.scene.collection.objects.link(o)
    return o


class Library:
    """Each piece built once per level of detail (and variant), hidden;
    the scene places linked copies of it."""

    def __init__(self):
        self.cache = {}

    def get(self, key, lod, build):
        k = (key, lod)
        if k not in self.cache:
            if lod == 'card':
                src = self.get(key, 0, build)
                K.hide([src], False)
                o = K.far_card([src], f'{key[0]}-{key[1]}-card')
                K.hide([src])
            else:
                o = build(lod)
            K.hide([o])
            o.location = (0, 0, -1000)
            self.cache[k] = o
        return self.cache[k]


def lod_for(dist, near=(60, 160, 420)):
    if dist < near[0]:
        return 0
    if dist < near[1]:
        return 1
    if dist < near[2]:
        return 2
    return 'card'


def grid(name, x0, x1, y0, y1, step, height, mats, pick=None, hole=None):
    bm = bmesh.new()
    nx, ny = int(round((x1 - x0) / step)) + 1, int(round((y1 - y0) / step)) + 1
    vs = [[bm.verts.new((x0 + i * step, y0 + j * step, height(x0 + i * step, y0 + j * step))) for i in range(nx)]
          for j in range(ny)]
    for j in range(ny - 1):
        for i in range(nx - 1):
            q = (vs[j][i], vs[j][i + 1], vs[j + 1][i + 1], vs[j + 1][i])
            if hole and all(hole(v.co.x, v.co.y) for v in q):
                continue
            f = bm.faces.new(q)
            f.smooth = True
            if pick:
                c = sum((v.co for v in q), Vector()) / 4
                f.material_index = pick(c.x, c.y)
    return L.obj_from_bm(name, bm, mats)


def road_ribbon(name, xf, zf, y0, y1, step, offsets, mat, droop=0.0):
    """A road surface along y: offsets across it (left to right)."""
    bm = bmesh.new()
    prev = None
    y = y0
    while y <= y1 + 1e-6:
        x = xf(y)
        dx = xf(y + 0.5) - xf(y - 0.5)
        n = Vector((1, -dx, 0)).normalized()
        c = Vector((x, y, zf(y)))
        row = [bm.verts.new(c + n * o + Z * (-droop * abs(o))) for o in offsets]
        if prev:
            for i in range(len(offsets) - 1):
                bm.faces.new((prev[i], prev[i + 1], row[i + 1], row[i]))
        prev = row
        y += step
    return L.obj_from_bm(name, bm, (mat,))


def dashes(name, xf, zf, y0, y1, off, width, on, period, mat, lift=0.012):
    bm = bmesh.new()
    y = y0
    while y < y1:
        pts = []
        for t in (y, y + on):
            dx = xf(t + 0.5) - xf(t - 0.5)
            n = Vector((1, -dx, 0)).normalized()
            c = Vector((xf(t), t, zf(t) + lift))
            pts.append((c + n * (off - width / 2), c + n * (off + width / 2)))
        bm.faces.new([bm.verts.new(p) for p in (pts[0][0], pts[0][1], pts[1][1], pts[1][0])])
        y += period
    return L.obj_from_bm(name, bm, (mat,))


# ---------------------------------------------------------------- town

class Town:
    """A street through a small New Zealand town: weatherboard villas and
    bungalows with a few brick houses, picket fences, hedges, letterboxes,
    kerb and footpath, power poles with their lines, street lights and the
    50 sign, hills behind."""

    def __init__(self):
        self.CAM = (-1.9, 0.0, self.z(0) + 1.55)
        self.LOOK = (-1.2, 70.0, self.z(70) + 1.05)

    @staticmethod
    def z(y):
        return 1.6 * math.sin(y / 240.0) + 0.004 * y

    def ground(self, x, y):
        base = self.z(y) + 0.17
        ax = abs(x)
        rise = smooth(55, 320, ax) * (30 + 60 * max(0.0, fbm(x / 420 + 2.3, y / 420, 4) + 0.3))
        ahead = smooth(780, 1400, y) * (70 + 50 * fbm(x / 300, y / 300 + 4.1, 3))
        roll = smooth(20, 60, ax) * 1.4 * fbm(x / 60, y / 60, 3)
        return base + rise + ahead + roll

    def build(self):
        r = random.Random(42)
        lib = Library()
        cam = Vector(self.CAM)
        grass = L.material('ground', None, rough=0.95, tile=3.0, bump=0.5, macro=True)
        hills = L.material('ground', (0.78, 0.86, 0.68), rough=0.95, tile=40.0, bump=0)
        asphalt = L.material('asphalt', (0.3, 0.3, 0.31), rough=0.8, tile=4.0, bump=0.3, macro=True)
        white = K.paint('road-white', (0.85, 0.85, 0.82), rough=0.6)
        conc = K.mat('driveway', 'concrete', (0.95, 0.94, 0.92), tile=1.5, rough=0.9)
        bark, leaves = L.material('bark', (0.62, 0.52, 0.42), rough=0.9, tile=1.0, bump=1.0), L.leaf_material()

        Y0, Y1 = -60.0, 900.0
        # the crown (2 % each way) lifts the middle, so the edges meet the
        # kerb channel flush
        crown = lambda y: self.z(y) + 0.02 * 3.6
        road_ribbon('road', lambda y: 0.0, crown, Y0, Y1, 4.0, (-3.6, -1.8, 0.0, 1.8, 3.6), asphalt, droop=0.02)
        dashes('centre-line', lambda y: 0.0, crown, Y0, Y1, 0.0, 0.1, 3.0, 10.0, white, lift=0.008)
        near = grid('land', -400, 400, -160, 1000, 4.0, self.ground, (grass,),
                    hole=lambda x, y: abs(x) < 8.01 and Y0 - 1 < y < Y1 + 1)
        far = grid('land-far', -3200, 3200, -1600, 5200, 50.0, self.ground, (hills,),
                   hole=lambda x, y: -390 < x < 390 and -150 < y < 990)
        far.visible_shadow = False
        del near

        # kerb, channel, berm and footpath
        for side in (-1, 1):
            y = Y0
            k = 0
            while y < Y1:
                d = Vector((side * -3.6, y, 0)) - cam
                lod = lod_for(d.length, (90, 260, 2000))
                sump = k % 11 == (3 if side < 0 else 8)  # a sump every 44 m
                k += 1
                src = lib.get(('kerb', sump), lod, lambda lod, sump=sump: T.kerb(lod, sump=sump,
                                                                                 name='kerb-sump' if sump else 'kerb-footpath'))
                # each 4 m piece tilted to the road's grade, so its ends meet
                # the next piece's instead of stepping (the pieces have no
                # end faces: a step shows the void under the kerb)
                rise = math.atan2(self.z(y + 4.0) - self.z(y), 4.0)
                if side < 0:
                    o = place(src, (-3.6, y, self.z(y)), 0.0, shadow=d.length < 250)
                    o.rotation_euler = (rise, 0, 0)
                else:
                    o = place(src, (3.6, y + 4.0, self.z(y + 4.0)), math.pi, shadow=d.length < 250)
                    o.rotation_euler = (-rise, 0, math.pi)
                y += 4.0

        # power poles down the left, lights down the right
        poles = []
        _, holds = T.power_pole(0, name='holds-src')
        bpy.data.objects.remove(bpy.data.objects['holds-src-lod0'])
        y = -14.0
        k = 0
        while y < Y1:
            loc = Vector((-4.35 + r.uniform(-0.1, 0.1), y, self.z(y) + 0.15))
            dist = (loc - cam).length
            lod = lod_for(dist, (110, 300, 900))
            tr = k % 5 == 2
            src = lib.get(('pole', int(tr)), lod, lambda lod, tr=tr: T.power_pole(lod, transformer=tr, name=f'pole{int(tr)}')[0])
            place(src, loc, 0.0, shadow=dist < 300)
            poles.append((loc, [loc + h for h in holds], dist))
            y += 42.0 + r.uniform(-3, 3)
            k += 1
        for (a, ha, da), (b, hb, db) in zip(poles, poles[1:]):
            lod = lod_for(min(da, db), (110, 300, 9000))
            if lod == 'card':
                lod = 2
            w = T.wires(ha, hb, lod, name='span', sag=0.8)
            w.visible_shadow = min(da, db) < 250
        y = -9.0
        while y < Y1:
            loc = Vector((4.35, y, self.z(y) + 0.15))
            dist = (loc - cam).length
            src = lib.get(('lamp', 0), lod_for(dist, (110, 300, 900)), lambda lod: T.street_lamp(lod))
            place(src, loc, math.pi, shadow=dist < 300)
            y += 42.0
        sign = lib.get(('sign', 0), 0, lambda lod: T.road_sign(lod))
        place(sign, (-4.7, 9.0, self.z(9.0) + 0.15), 0.0)

        # trees: three kinds, full near, lighter further
        tree_src = {}

        def tree(seed, lod):
            if (seed, lod) not in tree_src:
                t = L.tree(seed, min(lod, 1), bark, leaves)
                K.hide([t])
                tree_src[(seed, lod)] = t
            return tree_src[(seed, lod)]

        # the lots
        for side in (-1, 1):
            y = 14.0 + (0 if side < 0 else 9.0)
            i = 0
            while y < Y1 - 30:
                lot = r.uniform(17.0, 23.0)
                style = 'nz' if r.random() < 0.72 else 'brick'
                levels = 2 if r.random() < 0.15 else 1
                seed = 1000 + i * 2 + (side > 0)
                yard = T.choose(style, seed, levels, None)['yard']
                fp = footprint(r, min(lot - 5.5, r.uniform(9.5, 14.5)), r.uniform(7.5, 10.5))
                ang = side * -math.pi / 2 + math.radians(r.uniform(-3, 3))  # front (local -y) to the street
                wfp = [T.rot2(Vector(q), ang) for q in fp]
                front_x = -side * max(-side * q.x for q in wfp)
                target = side * (8.0 + yard + 0.35)
                cy = y + lot / 2
                wfp = [(q.x + target - front_x, q.y + cy) for q in wfp]
                cx = sum(q[0] for q in wfp) / len(wfp)
                dist = (Vector((cx, cy, self.z(cy))) - cam).length
                lod = lod_for(dist, (140, 380, 1e9))
                h, g, info = T.house(wfp, levels, style, seed, lod, front=(-side, 0), name=f'house{side}.{i}')
                gz = self.z(cy) + 0.17
                for o in (h, g):
                    o.location.z = gz
                    o.visible_shadow = dist < 320
                if lod != 2 and info.get('letterbox') is not None:
                    lb = lib.get(('letterbox', i % 5), 0 if dist < 140 else 1, lambda lod, c=i % 5: T.letterbox(lod, c))
                    place(lb, (info['letterbox'].x, info['letterbox'].y, gz), info['letterbox_yaw'])
                # driveway beside the house
                xs = [q[0] for q in wfp]
                ys = [q[1] for q in wfp]
                gap_lo = min(ys) - y
                if gap_lo > 3.4:
                    y0d, y1d = y + 0.4, y + 3.2
                    x_in = side * (abs(target) + 9.0)
                    me = K.Mesh('drive')
                    me.face([(side * 3.95, y0d, self.z(y0d) + 0.19), (x_in, y0d, self.z(y0d) + 0.19),
                             (x_in, y1d, self.z(y1d) + 0.19), (side * 3.95, y1d, self.z(y1d) + 0.19)], conc,
                            out_from=(0, (y0d + y1d) / 2, -100))
                    me.finish()
                # a tree or two in the garden, one on the berm now and then
                for _ in range(r.randint(0, 2)):
                    tx = side * (max(abs(v) for v in xs) + r.uniform(2, 9))
                    ty = r.uniform(y + 1, y + lot - 1)
                    tdist = (Vector((tx, ty, 0)) - cam).length
                    place(tree(r.randint(1, 3), 0 if tdist < 160 else 1), (tx, ty, self.ground(tx, ty) - 0.2),
                          r.uniform(0, 6.28), r.uniform(0.6, 0.95), shadow=tdist < 300)
                if r.random() < 0.3:
                    ty = y + lot * 0.75
                    tdist = (Vector((side * 6.2, ty, 0)) - cam).length
                    place(tree(r.randint(1, 3), 0 if tdist < 160 else 1), (side * 6.3, ty, self.z(ty) - 0.05),
                          r.uniform(0, 6.28), r.uniform(0.45, 0.6), shadow=tdist < 300)
                # service line from the nearest pole to the house
                if dist < 160:
                    pole = min(poles, key=lambda p: abs(p[0].y - cy))
                    eave = Vector((side * (abs(target) + 0.3), cy, gz + 3.1))
                    T.wires([pole[1][4]], [eave], 0, name='service', sag=0.4)
                y += lot
                i += 1

        # trees on the hills: cards, kept out of the shadows
        card = lib.get(('tree', 1), 'card', lambda lod: tree(1, 0))
        card2 = lib.get(('tree', 2), 'card', lambda lod: tree(2, 0))
        for _ in range(5000):
            x, y = r.uniform(-1600, 1600), r.uniform(-300, 2600)
            if abs(x) < 70 and y < 900:
                continue
            if fbm(x / 260, y / 260 + 9.0, 3) < 0.05:
                continue
            place(r.choice((card, card2)), (x, y, self.ground(x, y) - 0.5), r.uniform(0, 6.28), r.uniform(0.9, 1.5),
                  shadow=False)


def footprint(r, w, d):
    """A made-up house footprint (front toward -y), the shapes map data
    gives: mostly rectangles, then L and T shapes, now and then a skewed lot."""
    k = r.random()
    hw, hd = w / 2, d / 2
    if k < 0.45:
        return [(-hw, -hd), (hw, -hd), (hw, hd), (-hw, hd)]
    if k < 0.78:  # bay at a front corner
        bw = r.uniform(3.8, 5.0)
        side = r.choice((-1, 1))
        pr = r.uniform(1.8, 2.6)
        if side > 0:
            return [(-hw, -hd), (hw - bw, -hd), (hw - bw, -hd - pr), (hw, -hd - pr), (hw, hd), (-hw, hd)]
        return [(-hw, -hd - pr), (-hw + bw, -hd - pr), (-hw + bw, -hd), (hw, -hd), (hw, hd), (-hw, hd)]
    if k < 0.93:  # wing out the back
        bw = r.uniform(3.5, 5.0)
        x0 = r.uniform(-hw + 0.5, hw - bw - 0.5)
        pr = r.uniform(3.0, 5.0)
        return [(-hw, -hd), (hw, -hd), (hw, hd), (x0 + bw, hd), (x0 + bw, hd + pr), (x0, hd + pr), (x0, hd), (-hw, hd)]
    sk = r.uniform(0.8, 1.6)
    return [(-hw, -hd), (hw, -hd + sk * 0.4), (hw - sk * 0.3, hd), (-hw + sk, hd)]


# ---------------------------------------------------------------- a real town, from map data

def area_of(ring):
    return abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(ring, ring[1:] + ring[:1]))) / 2


class MapTown:
    """A stretch of a real town built from the corridor's map data: every
    building within `radius` of `centre` (route metres, x east, y north)
    made by T.house_from_map with its mapped levels, seed and front, and the
    roads from <area>-roads.json beside the footprints when it is there
    (centrelines with a width). Trees go in the gaps. Outbuildings under
    30 m² (sheds, garages) are left out: the kit makes houses."""

    ROAD_W = {'motorway': 10.0, 'trunk': 8.5, 'primary': 8.0, 'secondary': 7.5, 'tertiary': 7.0,
              'unclassified': 6.0, 'residential': 6.5, 'service': 3.5, 'living_street': 5.0}

    def __init__(self, folder, area, centre=None, radius=170.0, style='nz'):
        import glob
        import json
        import os
        self.b = []
        for f in sorted(glob.glob(os.path.join(folder, f'{area}-*.json'))):
            if f.endswith('-roads.json'):
                continue
            self.b += json.load(open(f, encoding='utf-8'))
        self.roads, self.route = [], []
        rf = os.path.join(folder, f'{area}-roads.json')
        if os.path.exists(rf):
            rd = json.load(open(rf, encoding='utf-8'))
            self.roads, self.route = rd.get('roads', []), rd.get('route', [])
        cen = [(sum(q[0] for q in b['ring']) / len(b['ring']), sum(q[1] for q in b['ring']) / len(b['ring']))
               for b in self.b]
        if centre is None:  # the busiest 150 m square
            from collections import Counter
            (i, j), _ = Counter((int(x // 150), int(y // 150)) for x, y in cen).most_common(1)[0]
            centre = (150 * i + 75, 150 * j + 75)
        self.centre = Vector((centre[0], centre[1], 0))
        self.radius = radius
        self.style = style
        self.near = [(b, Vector((x, y, 0))) for b, (x, y) in zip(self.b, cen)
                     if math.hypot(x - centre[0], y - centre[1]) < radius + 60]
        self.CAM = tuple(self.centre + Vector((-0.55, -0.75, 0.42)) * radius)
        self.LOOK = tuple(self.centre + Vector((0, 0.12, 0)) * radius)

    def ground(self, x, y):
        d = math.hypot(x - self.centre.x, y - self.centre.y)
        return smooth(self.radius + 120, self.radius + 900, d) * (160 + 260 * max(0.0, fbm(x / 600, y / 600, 4) + 0.4))

    def build(self, cam):
        r = random.Random(7)
        lib = Library()
        cam = Vector(cam)
        grass = L.material('ground', None, rough=0.95, tile=3.0, bump=0.5, macro=True)
        hills = L.material('ground', (0.78, 0.86, 0.68), rough=0.95, tile=40.0, bump=0)
        asphalt = L.material('asphalt', (0.3, 0.3, 0.31), rough=0.8, tile=4.0, bump=0.3, macro=True)
        conc = K.mat('footpath', 'concrete', (0.93, 0.92, 0.9), tile=1.5, rough=0.9)
        bark, leaves = L.material('bark', (0.62, 0.52, 0.42), rough=0.9, tile=1.0, bump=1.0), L.leaf_material()
        c = self.centre
        R = self.radius + 400
        grid('land', c.x - R, c.x + R, c.y - R, c.y + R, 8.0, self.ground, (grass,))
        far = grid('land-far', c.x - 4000, c.x + 4000, c.y - 4000, c.y + 4000, 60.0,
                   lambda x, y: self.ground(x, y) - 0.3, (hills,),
                   hole=lambda x, y: abs(x - c.x) < R - 60 and abs(y - c.y) < R - 60)
        far.visible_shadow = False

        # roads: asphalt with a concrete edge strip (kerb and footpath seen from above)
        segs = []
        for rd in self.roads:
            pts = [Vector((p[0], p[1], 0)) for p in rd['pts']]
            pts = [p for p in pts if (p - c).length < self.radius + 70]  # streets end where the houses do
            if len(pts) < 2:
                continue
            w = rd.get('width') or (3.3 * rd['lanes'] if rd.get('lanes') else self.ROAD_W.get(rd.get('class'), 6.0))
            for o, wd, mt, z in ((0.0, w, asphalt, 0.03), (0.0, w + 3.2, conc, 0.02)):
                me = K.Mesh('road' if mt is asphalt else 'edge')
                rows, uvs, acc = [], [], 0.0
                for k, p in enumerate(pts):
                    t = (pts[min(k + 1, len(pts) - 1)] - pts[max(k - 1, 0)]).normalized()
                    s = Vector((-t.y, t.x, 0))
                    if k:
                        acc += (p - pts[k - 1]).length
                    rows.append([p - s * wd / 2 + Z * z, p + s * wd / 2 + Z * z])
                    uvs.append([(0.0, acc), (wd, acc)])
                rows.reverse()
                uvs.reverse()
                me.quad_strip(rows, mt, uvs, smooth=False)
                me.finish()
            segs += [(a, b, w / 2 + 1.6) for a, b in zip(pts, pts[1:])]

        # the buildings
        foot = []
        n = 0
        for b, cen in self.near:
            ring = b['ring']
            if b.get('part') or area_of(ring) < 30 or (cen - c).length > self.radius:
                continue
            dist = (cen - cam).length
            lod = lod_for(dist, (260, 600, 1e9))
            h, g, _ = T.house_from_map(ring, b.get('height'), b.get('front'), self.style, seed=b['seed'],
                                       lod=lod, name=f'map{n}', levels=b.get('levels'))
            bpy.data.objects.remove(g)  # no parcels in the map data, so no gardens
            h.visible_shadow = dist < 700
            xs, ys = [q[0] for q in ring], [q[1] for q in ring]
            foot.append((min(xs) - 3, max(xs) + 3, min(ys) - 3, max(ys) + 3))
            n += 1
        self.count = n

        # trees in the gaps: off the buildings and the roads
        def clear(x, y):
            if any(x0 < x < x1 and y0 < y < y1 for x0, x1, y0, y1 in foot):
                return False
            p = Vector((x, y, 0))
            for a, b2, half in segs:
                ab = b2 - a
                t = max(0.0, min(1.0, (p - a).dot(ab) / max(1e-6, ab.length_squared)))
                if (a + ab * t - p).length < half + 1.5:
                    return False
            return True
        tree_src = {}

        def tree(seed, lod):
            if (seed, lod) not in tree_src:
                t = L.tree(seed, lod, bark, leaves)
                K.hide([t])
                tree_src[(seed, lod)] = t
            return tree_src[(seed, lod)]
        planted = 0
        for _ in range(int(self.radius ** 2 * 0.03)):
            a, d = r.uniform(0, 6.283), self.radius * math.sqrt(r.random())
            x, y = c.x + d * math.cos(a), c.y + d * math.sin(a)
            if fbm(x / 90, y / 90 + 3.0, 3) < -0.15 or not clear(x, y):
                continue
            tdist = (Vector((x, y, 0)) - cam).length
            place(tree(r.randint(1, 3), 0 if tdist < 220 else 1), (x, y, -0.2), r.uniform(0, 6.28),
                  r.uniform(0.5, 0.85), shadow=tdist < 600)
            planted += 1
        # and out to the hills, as cards
        card = lib.get(('tree', 1), 'card', lambda lod: tree(1, 0))
        card2 = lib.get(('tree', 2), 'card', lambda lod: tree(2, 0))
        for _ in range(6000):
            a, d = r.uniform(0, 6.283), r.uniform(self.radius + 20, 3200)
            x, y = c.x + d * math.cos(a), c.y + d * math.sin(a)
            if fbm(x / 260, y / 260 + 9.0, 3) < 0.05:
                continue
            place(r.choice((card, card2)), (x, y, self.ground(x, y) - 0.5), r.uniform(0, 6.28),
                  r.uniform(0.9, 1.5), shadow=False)
        print('MAP TOWN', n, 'houses', planted, 'trees', len(self.roads), 'roads', flush=True)


# ---------------------------------------------------------------- jungle

class Jungle:
    """A narrow road winding through lowland jungle: giant buttressed trees,
    palms, tree ferns, bananas at the edge, vines hanging over the road and
    undergrowth to the verge."""

    def __init__(self):
        x = self.x(0.0)
        self.CAM = (x - 1.5, 0.0, self.z(0.0) + 1.55)
        self.LOOK = (self.x(55.0) - 1.0, 55.0, self.z(55.0) + 2.4)

    @staticmethod
    def x(y):
        return 20.0 * math.sin(y / 125.0) + 6.0 * math.sin(y / 47.0)

    @staticmethod
    def z(y):
        return 3.5 * math.sin(y / 170.0) + 0.01 * y

    def ground(self, x, y):
        d = abs(x - self.x(y))
        base = self.z(y) - 0.12
        bank = smooth(4.5, 30, d) * (2.5 * fbm(x / 40, y / 40, 3) + 1.5)
        hills = smooth(80, 600, d) * (90 + 120 * max(0.0, fbm(x / 500 + 1.3, y / 500 - 0.4, 4) + 0.25))
        return base + bank + hills

    def build(self):
        r = random.Random(7)
        lib = Library()
        cam = Vector(self.CAM)
        import jungle as J
        floor = L.material('forest-floor', None, rough=0.95, tile=2.5, bump=0.6, macro=True)
        verge = L.material('ground', (0.85, 1.0, 0.75), rough=0.95, tile=3.0, bump=0.5, macro=True)
        hills = L.material('forest-floor', (0.35, 0.55, 0.3), rough=0.95, tile=40.0, bump=0)
        asphalt = L.material('asphalt', (0.26, 0.26, 0.27), rough=0.65, tile=4.0, bump=0.3, macro=True)
        white = K.paint('road-white', (0.8, 0.8, 0.76), rough=0.6)
        Y0, Y1 = -60.0, 900.0
        road_ribbon('road', self.x, self.z, Y0, Y1, 2.0, (-3.1, -1.0, 1.0, 3.1), asphalt, droop=0.025)
        dashes('centre-line', self.x, self.z, Y0, Y1, 0.0, 0.1, 3.0, 10.0, white)
        for off in (-2.95, 2.95):
            dashes('edge-line', self.x, self.z, Y0, Y1, off, 0.1, 2.0, 2.0, white)

        def pick(x, y):
            return 0 if abs(x - self.x(y)) < 5.0 else 1
        near = grid('land', -450, 450, -160, 1000, 2.5, self.ground, (verge, floor), pick=pick,
                    hole=lambda x, y: abs(x - self.x(y)) < 3.0 and Y0 < y < Y1)
        far = grid('land-far', -3500, 3500, -1600, 5200, 50.0, self.ground, (hills,),
                   hole=lambda x, y: -440 < x < 440 and -150 < y < 990)
        far.visible_shadow = False
        tuft = L.grass_tuft(L.flat('tuft', (0.11, 0.2, 0.05), rough=0.7))
        K.hide([tuft])
        vg = near.vertex_groups.new(name='grass')
        for v in near.data.vertices:
            d = abs(v.co.x - self.x(v.co.y))
            if -40 < v.co.y < 200 and 3.0 < d < 7.0:
                vg.add([v.index], max(0.0, 1 - max(0.0, v.co.y) / 220) * smooth(3.0, 3.6, d) * (1 - smooth(5.5, 7.0, d)), 'REPLACE')
        L.scatter_grass(near, tuft, 26.0)

        kinds = {
            'buttress': (J.buttress_tree, 3), 'coconut': (J.palm_coconut, 2), 'nikau': (J.palm_nikau, 2),
            'fern': (J.tree_fern, 3), 'banana': (J.banana, 2), 'vines': (J.vines, 2),
            'broadleaf': (J.undergrowth_broadleaf, 2), 'groundfern': (J.undergrowth_fern, 2),
            'shrub': (J.undergrowth_shrub, 2),
        }

        def put(kind, x, y, near_=(55, 150, 420), scale=1.0, yaw=None, sink=0.15):
            fn, variants = kinds[kind]
            v = r.randrange(variants)
            loc = Vector((x, y, self.ground(x, y) - sink))
            dist = (loc - cam).length
            lod = lod_for(dist, near_)
            src = lib.get((kind, v), lod, lambda lod, fn=fn, v=v, kind=kind: fn(lod, seed=50 + 7 * v, name=f'{kind}{v}'))
            place(src, loc, r.uniform(0, 6.28) if yaw is None else yaw, scale * r.uniform(0.85, 1.15),
                  shadow=dist < 220)

        # what grows where: (kind, from, to metres off the road's edge, per 100 m2)
        plan = [('broadleaf', 0.8, 18, 6.0), ('groundfern', 0.8, 18, 7.0), ('shrub', 1.5, 30, 5.0),
                ('broadleaf', 18, 90, 1.2), ('groundfern', 18, 90, 1.2), ('shrub', 18, 90, 1.4),
                ('fern', 2.5, 30, 2.2), ('fern', 30, 110, 0.9), ('banana', 1.8, 9, 1.2),
                ('nikau', 4, 60, 0.9), ('nikau', 60, 140, 0.4), ('coconut', 3, 40, 0.35), ('coconut', 40, 140, 0.25),
                ('buttress', 7, 45, 0.55), ('buttress', 45, 160, 0.5)]
        for kind, d0, d1, per in plan:
            area = 2 * (d1 - d0) * 620
            for _ in range(int(area * per / 100)):
                y = r.uniform(-30, 590)
                side = r.choice((-1, 1))
                d = r.uniform(d0, d1)
                x = self.x(y) + side * (3.1 + d)
                put(kind, x, y)
        # vines hanging from the canopy edge over the verge, facing the road
        for _ in range(70):
            y = r.uniform(-10, 400)
            side = r.choice((-1, 1))
            x = self.x(y) + side * r.uniform(4.0, 7.5)
            dx = self.x(y + 0.5) - self.x(y - 0.5)
            put('vines', x, y, yaw=math.atan2(1, dx) + r.uniform(-0.3, 0.3), sink=-r.uniform(1.0, 4.0))
        # the far hills: canopy as cards
        cards = [lib.get(('buttress', v), 'card', lambda lod, v=v: J.buttress_tree(lod, seed=50 + 7 * v, name=f'buttress{v}'))
                 for v in range(3)]
        cards += [lib.get(('coconut', 0), 'card', lambda lod: J.palm_coconut(lod, seed=50, name='coconut0'))]
        for _ in range(9000):
            x, y = r.uniform(-1700, 1700), r.uniform(-300, 2800)
            d = abs(x - self.x(y))
            if d < 160 and y < 700:
                continue
            place(r.choice(cards), (x, y, self.ground(x, y) - 1.0), r.uniform(0, 6.28), r.uniform(0.9, 1.4), shadow=False)
