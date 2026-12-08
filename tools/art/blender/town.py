"""Town kit: houses made from a map footprint, a level count and a regional
style, with their garden fence or hedge; and road furniture (letterbox,
kerb and footpath, power pole and lines, road sign, street lamp).

Each builder takes `lod` (0 full, 1 lighter, 2 far); kits.py adds the far
card, exports the models and counts their triangles.

A footprint is what map data gives: a polygon of (x, y) points in metres
(either winding). The house is built in its own frame, square to the
footprint's main direction, and the object is placed and turned back onto
the map. `front` points from the house towards its road.
"""

import math
import random

import bpy
import bmesh
from mathutils import Vector, Matrix

import kit_common as K

LEVEL = 2.7  # floor to floor

STYLES = {
    'nz': dict(
        label='NZ weatherboard', wall='weatherboard', wall_tile=1.6,
        wall_colours=[(0.96, 0.95, 0.91), (0.94, 0.89, 0.75), (0.8, 0.86, 0.82), (0.77, 0.84, 0.9),
                      (0.93, 0.87, 0.8), (0.62, 0.68, 0.62)],
        roof=['corrugated-iron'], roof_tile=1.4, roof_metal=0.35, roof_rough=0.45,
        roof_colours=[(0.5, 0.12, 0.08), (0.17, 0.3, 0.21), (0.16, 0.17, 0.18), (0.75, 0.76, 0.77), (0.3, 0.35, 0.42)],
        pitch=(24, 30), hip=0.6, wing_end='gable', floor=0.6, overhang=0.45, barge=0.3,
        win_w=(0.85, 1.1), win_h=(1.35, 1.55), sill=0.85, spacing=2.4, recess=0.08, bars='sash',
        frame=(0.93, 0.93, 0.9), reveal='frame', base=(0.45, 0.45, 0.44), chimney=0.55, chimney_mat='brick',
        garden=['picket', 'picket', 'hedge'], veranda=0.75, shutters=0.0, fanlight=True),
    'brick': dict(
        label='Brick', wall='brick', wall_tile=1.1,
        wall_colours=[(1.0, 1.0, 1.0), (0.82, 0.74, 0.7), (1.0, 0.9, 0.82)],
        roof=['roof-tiles'], roof_tile=1.3, roof_metal=0.0, roof_rough=0.7,
        roof_colours=[(0.95, 0.62, 0.48), (0.42, 0.42, 0.43), (0.6, 0.45, 0.38)],
        pitch=(20, 25), hip=0.85, wing_end='hip', floor=0.25, overhang=0.6, barge=0.35,
        win_w=(1.5, 2.1), win_h=(1.2, 1.4), sill=0.9, spacing=3.1, recess=0.11, bars='alu',
        frame=(0.24, 0.23, 0.21), reveal='wall', base=None, chimney=0.3, chimney_mat='brick',
        garden=['brickwall', 'hedge'], veranda=0.0, shutters=0.0, fanlight=False),
    'stone': dict(
        label='European stone', wall='stone', wall_tile=2.0,
        wall_colours=[(1.0, 1.0, 1.0), (1.0, 0.94, 0.84), (0.88, 0.88, 0.88)],
        roof=['slate', 'clay-tiles'], roof_tile=1.2, roof_metal=0.0, roof_rough=0.6,
        roof_colours=[(1.0, 1.0, 1.0), (0.85, 0.82, 0.8)],
        pitch=(38, 46), hip=0.1, wing_end='gable', floor=0.15, overhang=0.3, barge=0.15,
        win_w=(0.8, 1.0), win_h=(1.3, 1.6), sill=0.85, spacing=2.5, recess=0.24, bars='cross',
        frame=(0.92, 0.9, 0.86), reveal='wall', base=None, chimney=0.75, chimney_mat='stone',
        garden=['stonewall', 'hedge'], veranda=0.0, shutters=0.75, fanlight=False),
}

CURTAINS = [(0.86, 0.82, 0.72), (0.92, 0.91, 0.88), (0.7, 0.62, 0.5), (0.55, 0.6, 0.5), (0.74, 0.68, 0.6),
            (0.6, 0.45, 0.4)]
DOORS = [(0.45, 0.1, 0.08), (0.12, 0.22, 0.32), (0.15, 0.3, 0.2), (0.85, 0.82, 0.74), (0.3, 0.2, 0.12)]
SHUTTERS = [(0.22, 0.36, 0.3), (0.35, 0.45, 0.55), (0.45, 0.16, 0.12), (0.6, 0.6, 0.56)]


# ---------------------------------------------------------------- footprint

def area2(poly):
    return sum(a.x * b.y - b.x * a.y for a, b in zip(poly, poly[1:] + poly[:1]))


def inside(p, poly):
    x, y = p
    c = False
    for a, b in zip(poly, poly[1:] + poly[:1]):
        if (a.y > y) != (b.y > y) and x < a.x + (y - a.y) * (b.x - a.x) / (b.y - a.y):
            c = not c
    return c


def tidy(poly):
    """Drop repeated points and points on a straight run."""
    out = []
    for p in poly:
        if not out or (p - out[-1]).length > 0.05:
            out.append(p)
    if len(out) > 1 and (out[0] - out[-1]).length < 0.05:
        out.pop()
    changed = True
    while changed and len(out) > 3:
        changed = False
        for i in range(len(out)):
            a, b, c = out[i - 1], out[i], out[(i + 1) % len(out)]
            u, v = (b - a).normalized(), (c - b).normalized()
            if abs(u.x * v.y - u.y * v.x) < 0.03 and u.dot(v) > 0:
                out.pop(i)
                changed = True
                break
    return out


def rot2(p, a):
    c, s = math.cos(a), math.sin(a)
    return Vector((p.x * c - p.y * s, p.x * s + p.y * c))


def frame(poly):
    """The footprint's own frame: turned so its smallest bounding rectangle
    is square to the axes, centred on that rectangle."""
    best = None
    for a, b in zip(poly, poly[1:] + poly[:1]):
        ang = math.atan2(b.y - a.y, b.x - a.x)
        r = [rot2(p, -ang) for p in poly]
        ar = (max(p.x for p in r) - min(p.x for p in r)) * (max(p.y for p in r) - min(p.y for p in r))
        if best is None or ar < best[0] - 1e-3:
            best = (ar, ang)
    ang = (best[1] + math.pi / 4) % (math.pi / 2) - math.pi / 4
    r = [rot2(p, -ang) for p in poly]
    c = Vector(((min(p.x for p in r) + max(p.x for p in r)) / 2, (min(p.y for p in r) + max(p.y for p in r)) / 2))
    return [p - c for p in r], ang, rot2(c, ang)


def square_up(poly):
    """Footprints whose walls all run (within 8 degrees) along the axes:
    snap them square. Others: None."""
    for a, b in zip(poly, poly[1:] + poly[:1]):
        d = b - a
        t = abs(math.atan2(d.y, d.x)) % (math.pi / 2)
        if min(t, math.pi / 2 - t) > math.radians(8):
            return None

    def snap(vals):
        vs = sorted(vals)
        groups = [[vs[0]]]
        for v in vs[1:]:
            if v - groups[-1][-1] < 0.3:
                groups[-1].append(v)
            else:
                groups.append([v])
        return {v: sum(g) / len(g) for g in groups for v in g}
    sx, sy = snap([p.x for p in poly]), snap([p.y for p in poly])
    return tidy([Vector((sx[p.x], sy[p.y])) for p in poly])


def convex(poly):
    n = len(poly)
    for i in range(n):
        a, b, c = poly[i - 1], poly[i], poly[(i + 1) % n]
        if (b - a).x * (c - b).y - (b - a).y * (c - b).x < -1e-6:
            return False
    return True


def rectangles(poly):
    """Split a square footprint into rectangles, largest first (each gets
    its own roof; where they meet, the roofs run into each other the way
    cross gables do)."""
    xs = sorted({p.x for p in poly})
    ys = sorted({p.y for p in poly})
    nx, ny = len(xs) - 1, len(ys) - 1
    cell = [[inside(((xs[i] + xs[i + 1]) / 2, (ys[j] + ys[j + 1]) / 2), poly) for j in range(ny)] for i in range(nx)]
    used = [[False] * ny for _ in range(nx)]
    out = []
    while True:
        best = None
        for i0 in range(nx):
            for j0 in range(ny):
                if not cell[i0][j0] or used[i0][j0]:
                    continue
                for i1 in range(i0, nx):
                    if not cell[i1][j0] or used[i1][j0]:
                        break
                    for j1 in range(j0, ny):
                        if not all(cell[i][j1] and not used[i][j1] for i in range(i0, i1 + 1)):
                            break
                        ar = (xs[i1 + 1] - xs[i0]) * (ys[j1 + 1] - ys[j0])
                        if best is None or ar > best[0]:
                            best = (ar, i0, i1, j0, j1)
        if best is None:
            return out
        _, i0, i1, j0, j1 = best
        for i in range(i0, i1 + 1):
            for j in range(j0, j1 + 1):
                used[i][j] = True
        out.append((xs[i0], xs[i1 + 1], ys[j0], ys[j1 + 1]))


def clip(poly, a, b):
    """Keep the part of a 2D polygon where a . p <= b."""
    out = []
    n = len(poly)
    for i in range(n):
        p, q = poly[i], poly[(i + 1) % n]
        fp, fq = a.dot(p) - b, a.dot(q) - b
        if fp <= 0:
            out.append(p)
        if (fp < 0 < fq) or (fq < 0 < fp):
            out.append(p + (q - p) * (fp / (fp - fq)))
    return out


# ---------------------------------------------------------------- choices

def choose(style, seed, levels, poly):
    """Everything about a house that must stay the same at every level of
    detail, picked once from its seed."""
    st = STYLES[style]
    r = random.Random(seed)
    roof = r.choice(st['roof'])
    p = dict(
        st=st, levels=levels, roof=roof,
        wall_colour=r.randrange(len(st['wall_colours'])),
        roof_colour=r.randrange(len(st['roof_colours'])) if roof != 'clay-tiles' else 0,
        pitch=math.tan(math.radians(r.uniform(*st['pitch']))),
        hip=r.random() < st['hip'],
        win_w=r.uniform(*st['win_w']), win_h=r.uniform(*st['win_h']),
        chimney=r.random() < st['chimney'], chimney_at=(r.choice((-1, 1)) * r.uniform(0.3, 0.6), r.choice((-1, 1))),
        veranda=r.random() < st['veranda'], door=r.choice(DOORS), shutter=r.choice(SHUTTERS),
        garden=r.choice(st['garden']), yard=r.uniform(4.0, 6.5), door_at=r.uniform(0.35, 0.65),
        hedge_h=r.uniform(1.1, 1.6), seed=seed,
        curtain=r.randrange(len(CURTAINS)), aerial=r.random() < 0.55, pipes=r.random(),
    )
    p['floor'] = st['floor']
    p['top'] = st['floor'] + levels * LEVEL + 0.1
    return p


def mats(p):
    st = p['st']
    name = st['label'].split()[0].lower()
    wc = st['wall_colours'][p['wall_colour']]
    rc = st['roof_colours'][p['roof_colour']] if p['roof'] != 'clay-tiles' else (1, 1, 1)
    m = dict(
        wall=K.mat(f'wall-{name}-{p["wall_colour"]}', st['wall'], wc, tile=st['wall_tile'], rough=0.85),
        roof=K.mat(f'roof-{p["roof"]}-{p["roof_colour"]}', p['roof'], rc, tile=st['roof_tile'],
                   rough=st['roof_rough'], metal=st['roof_metal'], two_sided=True, normal=1.0),
        frame=K.paint(f'frame-{name}', st['frame'], rough=0.4),
        glass=K.glass(),
        door=K.paint(f'door-{p["door"]}', p['door'], rough=0.35),
        fascia=K.paint(f'fascia-{name}', st['frame'] if name == 'nz' else (0.85, 0.84, 0.8), rough=0.45),
        gutter=K.paint('gutter', (0.3, 0.3, 0.3), rough=0.35, metal=0.4),
        chimney=K.mat(f'chimney-{st["chimney_mat"]}', st['chimney_mat'], None, tile=1.1 if st['chimney_mat'] == 'brick' else 2.0),
        pot=K.paint('pot', (0.55, 0.28, 0.18), rough=0.8),
        deck=K.mat('deck', 'timber', (0.75, 0.6, 0.45), tile=1.5, rough=0.8),
        concrete=K.mat('concrete', 'concrete', None, tile=1.5, rough=0.9),
        shutter=K.paint(f'shutter-{p["shutter"]}', p['shutter'], rough=0.5),
        sill=K.paint('stone-sill', (0.78, 0.75, 0.68), rough=0.8) if name != 'nz' else K.paint(f'frame-{name}', st['frame'], rough=0.4),
        # fabric seen through glass: its colour, glass's shine
        curtain=K.paint(f'curtain-{p["curtain"]}', CURTAINS[p['curtain']], rough=0.12),
        handle=K.paint('door-handle', (0.75, 0.62, 0.35), rough=0.3, metal=1.0),
    )
    m['reveal'] = m['frame'] if st['reveal'] == 'frame' else m['wall']
    m['base'] = K.mat(f'base-{name}-{p["wall_colour"]}', st['wall'], st['base'], tile=st['wall_tile'], rough=0.9) if st['base'] else m['wall']
    m['veranda'] = K.mat(f'roof-corrugated-iron-{p["roof_colour"]}', 'corrugated-iron', rc, tile=st['roof_tile'],
                         rough=0.45, metal=0.35, two_sided=True, normal=1.0) if name == 'nz' else m['roof']
    return m


# ---------------------------------------------------------------- the house

def house(footprint, levels, style, seed, lod, front=(0, -1), name='house'):
    """A house from a map footprint. Returns (house, garden, info): two
    objects placed on the map, and where its gate and letterbox go."""
    poly = tidy([Vector(q) for q in footprint])
    if area2(poly) < 0:
        poly.reverse()
    local, ang, centre = frame(poly)
    sq = square_up(local)
    if sq is not None:
        local = sq
    fr = rot2(Vector(front).normalized(), -ang)
    p = choose(style, seed, levels, local)
    m = mats(p)
    me = K.Mesh(f'{name}-lod{lod}')
    edges = walls_and_openings(me, local, p, m, fr, lod)
    if sq is not None:
        rect_roofs(me, local, p, m, lod)
    elif convex(local):
        plane_roof(me, local, p, m, lod)
    else:
        flat_roof(me, local, p, m, lod)
    if p['chimney'] and lod < 3:
        chimney(me, local, p, m, lod)
    if lod == 0 and p['aerial'] and p['st']['reveal'] == 'frame' and 'ridge' in p:
        aerial(me, p, m)
    front_edge = edges['front']
    if p['veranda'] and front_edge and front_edge['len'] >= 5.5:
        veranda(me, front_edge, p, m, lod)
    elif front_edge and p['floor'] > 0.3 and lod < 2:
        door = front_edge['door'] if front_edge['door'] is not None else front_edge['len'] / 2
        steps(me, front_edge, door, p, m)
    obj = me.finish()
    g, info = garden(local, p, edges, lod, f'{name}-garden-lod{lod}')
    for o in (obj, g):
        o.location = (centre.x, centre.y, 0)
        o.rotation_euler = (0, 0, ang)
    for k in ('gate', 'letterbox'):
        if info.get(k) is not None:
            q = rot2(info[k], ang) + centre
            info[k] = Vector((q.x, q.y, 0))
    info['letterbox_yaw'] = ang + info.get('letterbox_yaw', 0.0)
    info['garden'] = p['garden']
    return obj, g, info


def levels_from_height(height):
    """Map data gives a building's height (to the top of its roof), not its
    levels: under 6.5 m is one level with its roof, under 9.5 m two, else
    three. No height (or 0): one."""
    h = height or 0.0
    return 1 if h < 6.5 else 2 if h < 9.5 else 3


def house_from_map(ring, height, front, style, seed=None, lod=0, name='house', levels=None):
    """A house straight from the corridor's map data: `ring` the outline in
    the route's metres (x east, y north), `height` in metres, `front` the
    unit vector toward its road (None, for houses far from one: south),
    `style` by region, `levels` when the map gives them (else from the
    height; this kit builds up to three). `seed`: the corridor's (from the map's id);
    without one it is made from the centroid rounded to 0.1 m, so a house
    comes out the same every ride."""
    if seed is None:
        cx = sum(q[0] for q in ring) / len(ring)
        cy = sum(q[1] for q in ring) / len(ring)
        seed = (round(cx * 10) * 73856093 ^ round(cy * 10) * 19349663) & 0x7fffffff
    lv = int(round(levels)) if levels else levels_from_height(height)
    return house(ring, max(1, min(3, lv)), style, seed, lod, front=front or (0, -1), name=name)


def unit(style, kind, lod, seed=1, name=None):
    """One opening on its own, for a renderer that builds the walls itself:
    a window or door with its reveals, frame, bars, sill, facings and
    shutters as the style makes them. Its bottom middle is at the origin on
    the wall's outer face, the wall runs along x and its outside faces -y.
    Returns the object and the hole it needs (width, height); a window's
    hole starts at the style's sill height above the floor."""
    p = choose(style, seed, 1, None)
    m = mats(p)
    st = p['st']
    door = kind == 'door'
    w = 0.9 if door else p['win_w']
    h = (2.5 if st['fanlight'] else 2.1) if door else p['win_h']
    a, b = Vector((-w / 2 - 1.0, 0)), Vector((w / 2 + 1.0, 0))
    ln, d, n, P = wall_frame(a, b)
    e = dict(a=a, b=b, len=ln, d=d, n=n, P=P, door=None)
    me = K.Mesh(name or f'{kind}-{style}-lod{lod}')
    opening(me, e, dict(s0=1.0, s1=1.0 + w, z0=0.0, z1=h, kind=kind), p, m, lod)
    return me.finish(), (w, h)


def wall_frame(a, b):
    d = (b - a)
    ln = d.length
    d = d / ln
    n = Vector((d.y, -d.x))  # outward for a counter-clockwise polygon

    def P(s, z, depth=0.0):
        q = a + d * s - n * depth
        return Vector((q.x, q.y, z))
    return ln, d, n, P


def walls_and_openings(me, poly, p, m, fr, lod):
    st = p['st']
    fl, top = p['floor'], p['top']
    # the front: the longest wall facing the road
    cands = []
    for i, (a, b) in enumerate(zip(poly, poly[1:] + poly[:1])):
        ln, d, n, _ = wall_frame(a, b)
        if n.dot(fr) > 0.7:
            cands.append((ln, i))
    front_i = max(cands)[1] if cands else None
    edges = {'front': None, 'list': []}
    s_run = 0.0
    for i, (a, b) in enumerate(zip(poly, poly[1:] + poly[:1])):
        ln, d, n, P = wall_frame(a, b)
        opens = []
        n_slots = int((ln - 0.6) / st['spacing'])
        if n_slots == 0 and ln >= 1.9:
            n_slots = 1
        door_slot = None
        if i == front_i:
            n_slots = max(n_slots, 1)
            target = ln * p['door_at']
            door_slot = min(range(n_slots), key=lambda k: abs(ln * (k + 0.5) / n_slots - target))
        for lev in range(p['levels']):
            z0 = fl + lev * LEVEL
            for k in range(n_slots):
                s = ln * (k + 0.5) / n_slots
                if lev == 0 and k == door_slot:
                    w = 0.9
                    h = 2.5 if st['fanlight'] else 2.1
                    opens.append(dict(s0=s - w / 2, s1=s + w / 2, z0=z0, z1=z0 + h, kind='door'))
                else:
                    w = min(p['win_w'], ln - 0.7)
                    if w < 0.6:
                        continue
                    z1 = z0 + st['sill'] + p['win_h']
                    opens.append(dict(s0=s - w / 2, s1=s + w / 2, z0=z0 + st['sill'], z1=z1, kind='window'))
        e = dict(a=a, b=b, len=ln, d=d, n=n, P=P, door=None)
        for o in opens:
            if o['kind'] == 'door':
                e['door'] = (o['s0'] + o['s1']) / 2
        edges['list'].append(e)
        if i == front_i:
            edges['front'] = e
        wall(me, e, opens, p, m, lod, s_run)
        for o in opens:
            opening(me, e, o, p, m, lod)
        s_run += ln
    if st['reveal'] == 'frame' and lod < 2:
        corner_boards(me, edges['list'], p, m)
    return edges


def corner_boards(me, es, p, m):
    """Weatherboard houses: a board up each outside corner, over the ends of
    the weatherboards."""
    for prev, cur in zip(es[-1:] + es[:-1], es):
        if prev['d'].x * cur['d'].y - prev['d'].y * cur['d'].x <= 0:
            continue  # an inside corner
        for e, s0, s1 in ((cur, 0.0, 0.12), (prev, prev['len'] - 0.12, prev['len'])):
            yaw = math.atan2(e['d'].y, e['d'].x)
            me.box(e['P']((s0 + s1) / 2, (p['top'] - 0.3) / 2, -0.014), (0.12, 0.028, p['top'] + 0.3),
                   m['frame'], rot=yaw, bottom=False)


def wall(me, e, opens, p, m, lod, s_run):
    """One wall: at full detail with holes for its windows and doors."""
    P, ln = e['P'], e['len']
    fl, top = p['floor'], p['top']
    bottom = -0.3

    def quad(s0, s1, z0, z1, mat):
        me.face([P(s0, z0), P(s1, z0), P(s1, z1), P(s0, z1)], mat,
                uvs=[(s_run + s0, z0), (s_run + s1, z0), (s_run + s1, z1), (s_run + s0, z1)])
    if lod == 2:
        quad(0, ln, bottom, top, m['wall'])
        return
    if lod == 1:
        quad(0, ln, bottom, fl, m['base'])
        quad(0, ln, fl, top, m['wall'])
        return
    ss = sorted({0.0, ln, *[o['s0'] for o in opens], *[o['s1'] for o in opens]})
    zs = sorted({bottom, fl, top, *[o['z0'] for o in opens], *[o['z1'] for o in opens]})
    for s0, s1 in zip(ss, ss[1:]):
        for z0, z1 in zip(zs, zs[1:]):
            sm, zm = (s0 + s1) / 2, (z0 + z1) / 2
            if any(o['s0'] < sm < o['s1'] and o['z0'] < zm < o['z1'] for o in opens):
                continue
            quad(s0, s1, z0, z1, m['base'] if zm < fl else m['wall'])


def opening(me, e, o, p, m, lod):
    st = p['st']
    P, d, n = e['P'], e['d'], e['n']
    s0, s1, z0, z1 = o['s0'], o['s1'], o['z0'], o['z1']
    w, h = s1 - s0, z1 - z0
    door = o['kind'] == 'door'
    yaw = math.atan2(d.y, d.x)

    def rect(a0, a1, b0, b1, depth, mat):
        me.face([P(a0, b0, depth), P(a1, b0, depth), P(a1, b1, depth), P(a0, b1, depth)], mat)
    if lod == 2:
        rect(s0, s1, z0, z1, -0.02, m['door'] if door else m['glass'])
        return
    fw = 0.07
    if lod == 1:
        rect(s0 - fw, s1 + fw, z0 - (0 if door else fw), z1 + fw, -0.012, m['frame'])
        if door:
            dz = z0 + 2.1 if st['fanlight'] else z1
            rect(s0, s1, z0, dz, -0.018, m['door'])
            if st['fanlight']:
                rect(s0 + 0.05, s1 - 0.05, dz + 0.06, z1 - 0.05, -0.018, m['glass'])
        else:
            rect(s0, s1, z0, z1, -0.016, m['glass'])
            bars(rect, s0, s1, z0, z1, st['bars'], -0.02, m['frame'])
            if st['shutters'] and random.Random(p['seed']).random() < st['shutters']:
                rect(s0 - w / 2 - 0.05, s0 - 0.05, z0, z1, -0.025, m['shutter'])
                rect(s1 + 0.05, s1 + w / 2 + 0.05, z0, z1, -0.025, m['shutter'])
        return
    def bx(a0, a1, b0, b1, d0, d1, mat):  # a box in the wall's frame, d inward
        me.box(P((a0 + a1) / 2, (b0 + b1) / 2, (d0 + d1) / 2), (a1 - a0, abs(d1 - d0), b1 - b0), mat, rot=yaw)
    r = st['recess']
    nz = st['reveal'] == 'frame'
    if nz:  # facings round the opening and a hood over it
        fc = 0.11
        bx(s0 - fc, s0, z0 - (0 if door else 0.02), z1 + fc, -0.022, 0.0, m['frame'])
        bx(s1, s1 + fc, z0 - (0 if door else 0.02), z1 + fc, -0.022, 0.0, m['frame'])
        bx(s0, s1, z1, z1 + fc, -0.022, 0.0, m['frame'])
        bx(s0 - fc - 0.05, s1 + fc + 0.05, z1 + fc, z1 + fc + 0.06, -0.07, 0.0, m['frame'])
    # reveals: the sides of the hole, back to the frame
    me.face([P(s0, z0, 0), P(s0, z0, r), P(s0, z1, r), P(s0, z1, 0)], m['reveal'])
    me.face([P(s1, z0, r), P(s1, z0, 0), P(s1, z1, 0), P(s1, z1, r)], m['reveal'])
    me.face([P(s0, z1, 0), P(s0, z1, r), P(s1, z1, r), P(s1, z1, 0)], m['reveal'])
    if not door:
        me.face([P(s1, z0, 0), P(s1, z0, r), P(s0, z0, r), P(s0, z0, 0)], m['reveal'])
    f0, f1 = r - 0.06, r + 0.01  # frame members: 6 cm proud of the glass

    def member(a0, a1, b0, b1, depth, mat):  # bars() calls this: a box, not a flat strip
        bx(a0, a1, b0, b1, r - 0.035, r, mat)
    if door:
        dz = z0 + 2.1 if st['fanlight'] else z1
        rect(s0, s1, z0, dz, r, m['door'])
        # panels: raised, with a rail between
        for a, b in ((z0 + 0.15, z0 + 0.95), (z0 + 1.1, dz - 0.15)):
            bx(s0 + 0.13, s1 - 0.13, a, b, r - 0.022, r, m['door'])
        me.blob(P(s1 - 0.12, z0 + 1.0, r - 0.07), 0.03, m['handle'], subdiv=1)
        bx(s1 - 0.14, s1 - 0.1, z0 + 0.93, z0 + 1.07, r - 0.04, r, m['handle'])
        if st['fanlight']:
            rect(s0, s1, dz, z1, r, m['glass'])
            bx(s0, s1, dz - 0.03, dz + 0.05, f0, f1, m['frame'])
        for a0, a1, b0, b1 in ((s0, s0 + fw, z0, z1), (s1 - fw, s1, z0, z1), (s0, s1, z1 - fw, z1)):
            bx(a0, a1, b0, b1, f0, f1, m['frame'])
        return
    # the pane, with curtains drawn part way across some windows
    rr = random.Random(hash((p['seed'], round(s0, 2), round(z0, 2), round(e['a'].x, 2))))
    cl = rr.uniform(0.12, 0.38) if rr.random() < 0.65 else 0.0
    cr = rr.uniform(0.12, 0.38) if rr.random() < 0.65 else 0.0
    ga, gb = s0 + cl * w, s1 - cr * w
    if cl:
        rect(s0, ga, z0, z1, r + 0.004, m['curtain'])
    if cr:
        rect(gb, s1, z0, z1, r + 0.004, m['curtain'])
    rect(ga, gb, z0, z1, r, m['glass'])
    for a0, a1, b0, b1 in ((s0, s1, z0, z0 + fw), (s0, s1, z1 - fw, z1), (s0, s0 + fw, z0 + fw, z1 - fw),
                           (s1 - fw, s1, z0 + fw, z1 - fw)):
        bx(a0, a1, b0, b1, f0, f1, m['frame'])
    bars(member, s0 + fw, s1 - fw, z0 + fw, z1 - fw, st['bars'], 0, m['frame'])
    # sill, proud of the wall; an apron under it on weatherboard houses
    c = P((s0 + s1) / 2, z0 - 0.035, -0.05)
    me.box(c, (w + (0.36 if nz else 0.16), 0.16, 0.07), m['sill'], rot=yaw)
    if nz:
        bx(s0 - 0.05, s1 + 0.05, z0 - 0.2, z0 - 0.07, -0.02, 0.0, m['frame'])
    if st['label'].startswith('European'):
        me.box(P((s0 + s1) / 2, z1 + 0.11, -0.015), (w + 0.3, 0.05, 0.22), m['sill'], rot=yaw)
    if st['shutters'] and random.Random(p['seed']).random() < st['shutters']:
        for sc in (s0 - w / 4 - 0.04, s1 + w / 4 + 0.04):
            me.box(P(sc, (z0 + z1) / 2, -0.03), (w / 2, 0.035, h), m['shutter'], rot=yaw)
            for zz in (z0 + h * 0.3, z0 + h * 0.7):
                rect(sc - w / 4 + 0.04, sc + w / 4 - 0.04, zz - 0.02, zz + 0.02, -0.05, m['shutter'])


def bars(rect, s0, s1, z0, z1, kind, depth, mat):
    b = 0.025
    if kind == 'sash':  # double-hung: the meeting rail
        zm = z0 + (z1 - z0) * 0.52
        rect(s0, s1, zm - b, zm + b, depth, mat)
    elif kind == 'alu':  # a fixed pane and an opening one, a top light
        if s1 - s0 > 1.3:
            sm = (s0 + s1) / 2
            rect(sm - b, sm + b, z0, z1, depth, mat)
        zt = z0 + (z1 - z0) * 0.72
        rect(s0, s1, zt - b, zt + b, depth, mat)
    elif kind == 'cross':  # casement: centre post and glazing bars
        sm = (s0 + s1) / 2
        rect(sm - b, sm + b, z0, z1, depth, mat)
        for t in (0.33, 0.66):
            zz = z0 + (z1 - z0) * t
            rect(s0, s1, zz - b * 0.6, zz + b * 0.6, depth, mat)


# ---------------------------------------------------------------- roofs

class Plane:
    """A roof plane: rises inward from a wall line with downhill direction n
    (2D, outward) at slope t: z = top + t (c - n.p)."""

    def __init__(self, n, c, t):
        self.n, self.c, self.t = n, c, t

    def z(self, top, q):
        return top + self.t * (self.c - self.n.dot(q))


def roof_planes(me, outline, planes, top, to_local, m, lod, fascia_skip=(), soffit=None):
    """Faces of a roof made of planes over an outline (2D, in the planes'
    frame): each plane's face is where it is lowest. Fascia boards under
    the free edges, gutters under the level ones, soffit underneath."""
    eps = 1e-4
    out_edges = list(zip(outline, outline[1:] + outline[:1]))
    for k, pk in enumerate(planes):
        face = outline
        for j, pj in enumerate(planes):
            if j != k and face:
                # keep where plane k is lowest: z_k <= z_j
                face = clip(face, pj.t * pj.n - pk.t * pk.n, pj.t * pj.c - pk.t * pk.c)
        if len(face) < 3 or abs(area2(face)) < 1e-4:
            continue
        pts = [to_local(q, pk.z(top, q)) for q in face]
        me.face(pts, m['roof'])
        if lod == 2:
            continue
        # fascia: under each face edge that lies on the outline
        for a, b in zip(face, face[1:] + face[:1]):
            for i, (oa, ob) in enumerate(out_edges):
                if i in fascia_skip:
                    continue
                dd = (ob - oa)
                nn = Vector((dd.y, -dd.x)).normalized()
                if abs(nn.dot(a - oa)) < eps and abs(nn.dot(b - oa)) < eps:
                    za, zb = pk.z(top, a), pk.z(top, b)
                    f = 0.2
                    pa, pb = to_local(a, za), to_local(b, zb)
                    me.face([pa, to_local(a, za - f), to_local(b, zb - f), pb], m['fascia'])
                    if lod == 0 and abs(za - zb) < 1e-3:
                        mid = (to_local(a, za - f) + to_local(b, zb - f)) / 2
                        dl = to_local(b, 0) - to_local(a, 0)
                        out = Vector((dl.y, -dl.x, 0)).normalized()
                        me.box(mid + out * 0.07 + Vector((0, 0, 0.05)), (dl.length, 0.13, 0.1), m['gutter'],
                               rot=math.atan2(dl.y, dl.x), top=False, bottom=True)
                    break
    if soffit and lod == 0:
        z = soffit[1]
        pts = [to_local(q, z) for q in soffit[0]]
        me.face(pts[::-1], m['fascia'])


def rect_roofs(me, poly, p, m, lod):
    st = p['st']
    top = p['top']
    o, ob = st['overhang'], st['barge']
    rects = rectangles(poly)
    main_b = None
    for idx, (x0, x1, y0, y1) in enumerate(rects):
        cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
        hx, hy = (x1 - x0) / 2, (y1 - y0) / 2

        def joins(dx, dy, h):
            return inside((cx + dx * (h + 0.3), cy + dy * (h + 0.3)), poly)
        jx = joins(1, 0, hx) or joins(-1, 0, hx)
        jy = joins(0, 1, hy) or joins(0, -1, hy)
        if idx == 0 or jx == jy:
            along_x = hx >= hy
        else:
            along_x = jx
        a, b = (hx, hy) if along_x else (hy, hx)

        def to_local(q, z, cx=cx, cy=cy, along_x=along_x):
            return Vector((cx + q.x, cy + q.y, z)) if along_x else Vector((cx - q.y, cy + q.x, z))
        t = p['pitch']
        if main_b is None:
            main_b = b
        elif b > main_b:
            t = t * main_b / b  # a wide wing keeps its ridge under the main one
        ends = []
        for sgn in (1, -1):
            if (joins(sgn, 0, hx) if along_x else joins(0, sgn, hy)):
                ends.append('join')
            elif idx == 0:
                ends.append('hip' if p['hip'] else 'gable')
            else:
                ends.append({'gable': 'gable', 'hip': 'hip'}.get(st['wing_end']))
        ext = {'join': a + b + 0.3, 'hip': a + o, 'gable': a + ob}
        u1, u0 = ext[ends[0]], -ext[ends[1]]
        B = b + o
        outline = [Vector((u0, -B)), Vector((u1, -B)), Vector((u1, B)), Vector((u0, B))]
        planes = [Plane(Vector((0, 1)), b, t), Plane(Vector((0, -1)), b, t)]
        if ends[0] == 'hip':
            planes.append(Plane(Vector((1, 0)), a, t))
        if ends[1] == 'hip':
            planes.append(Plane(Vector((-1, 0)), a, t))
        skip = [i for i, e in ((1, ends[0]), (3, ends[1])) if e == 'join']
        sa1 = a + o if ends[0] == 'hip' else a
        sa0 = -(a + o) if ends[1] == 'hip' else -a
        soffit = ([Vector((sa0, -B)), Vector((sa1, -B)), Vector((sa1, B)), Vector((sa0, B))], top - o * t - 0.2)
        roof_planes(me, outline, planes, top, to_local, m, lod, fascia_skip=skip, soffit=soffit)
        for sgn, e in ((1, ends[0]), (-1, ends[1])):
            if e == 'gable':
                tri = [Vector((sgn * a, -b)), Vector((sgn * a, b)), Vector((sgn * a, 0))]
                pts = [to_local(tri[0], top), to_local(tri[1], top), to_local(tri[2], top + t * b)]
                me.face(pts if sgn > 0 else pts[::-1], m['wall'])
        if idx == 0:
            p['ridge'] = (to_local, a, b, t, ends)
        if lod == 0:
            caps(me, to_local, a, b, t, ends, top, o, ob, p, m)
            if idx == 0:
                downpipes(me, to_local, a, b, t, top, o, p, m)


def caps(me, to_local, a, b, t, ends, top, o, ob, p, m):
    """Ridge and hip caps: folded flashing on iron, round ridge tiles on
    tiles and slate."""
    zr = top + t * b
    r0 = {'hip': -(a - b), 'gable': -(a + ob), 'join': -a}[ends[1]]
    r1 = {'hip': a - b, 'gable': a + ob, 'join': a}[ends[0]]
    lines = []
    if r1 - r0 > 0.05:
        lines.append((Vector((r0, 0)), zr, Vector((r1, 0)), zr))
    for sgn, e in ((1, ends[0]), (-1, ends[1])):
        if e == 'hip':
            for side in (-1, 1):
                lines.append((Vector((sgn * max(0.0, a - b), 0)), zr,
                              Vector((sgn * (a + o), side * (b + o))), top - t * o))
    iron = p['roof'] == 'corrugated-iron'
    for qa, za, qb, zb in lines:
        pa, pb = to_local(qa, za + 0.03), to_local(qb, zb + 0.03)
        if iron:
            run = pb - pa
            side = run.cross(Vector((0, 0, 1)))
            if side.length < 1e-6:
                continue
            side.normalize()
            drop = Vector((0, 0, -0.12 * t / math.sqrt(1 + t * t)))
            for sg in (-1, 1):
                sd = side * (0.12 * sg)
                q = [pa, pb, pb + sd + drop, pa + sd + drop]
                me.face(q if sg < 0 else q[::-1], m['roof'])
        else:
            me.tube([pa, pb], [0.1, 0.1], 8, m['roof'], cap=True, squash=1.0)


def downpipes(me, to_local, a, b, t, top, o, p, m):
    """Down from the gutter at two or four corners of the main roof."""
    ze = top - t * o  # the eave edge; the gutter hangs from it, the soffit is 0.2 under it
    corners = [(1, 1), (-1, -1)] if p['pipes'] < 0.6 else [(1, 1), (-1, -1), (1, -1), (-1, 1)]
    for su, sv in corners:
        u = su * (a - 0.25)
        path = [to_local(Vector((u, sv * (b + 0.07))), z) for z in (0.0, ze - 0.6)]
        path += [to_local(Vector((u, sv * (b + o + 0.07))), ze - 0.32), to_local(Vector((u, sv * (b + o + 0.07))), ze - 0.18)]
        me.tube(path, [0.045] * 4, 8, m['gutter'])
        me.box(path[0] + Vector((0, 0, 0.4)), (0.11, 0.11, 0.05), m['gutter'])  # a bracket


def plane_roof(me, poly, p, m, lod):
    """A convex footprint that is not square: hipped, every wall's plane
    rising inward."""
    st = p['st']
    o = st['overhang']
    planes, lines = [], []
    for a, b in zip(poly, poly[1:] + poly[:1]):
        d = (b - a).normalized()
        n = Vector((d.y, -d.x))
        planes.append(Plane(n, n.dot(a), p['pitch']))
        lines.append((a + n * o, d))
    outline = []
    for (p0, d0), (p1, d1) in zip(lines[-1:] + lines[:-1], lines):
        den = d0.x * d1.y - d0.y * d1.x
        t = ((p1 - p0).x * d1.y - (p1 - p0).y * d1.x) / den
        outline.append(p0 + d0 * t)
    roof_planes(me, outline, planes, p['top'], lambda q, z: Vector((q.x, q.y, z)), m, lod,
                soffit=(outline, p['top'] - o * p['pitch'] - 0.2))


def flat_roof(me, poly, p, m, lod):
    """Any other shape: a flat roof behind a low parapet."""
    top = p['top']
    me.prism([(q.x, q.y) for q in poly], top, top + 0.5, m['wall'], top=False)
    me.face([(q.x, q.y, top + 0.3) for q in poly], m['roof'])
    if lod == 0:
        me.prism([(q.x, q.y) for q in poly], top + 0.5, top + 0.58, m['sill'], top=False)


def chimney(me, poly, p, m, lod):
    if 'ridge' not in p:
        return
    to_local, a, b, t, ends = p['ridge']
    u = p['chimney_at'][0] * a
    v = p['chimney_at'][1] * min(0.6, b * 0.3)
    big = 0.75 if p['st']['chimney_mat'] == 'stone' else 0.55
    ridge = p['top'] + t * b
    z0 = p['top'] + t * (b - abs(v)) - 0.6
    z1 = ridge + 0.9
    c = to_local(Vector((u, v)), (z0 + z1) / 2)
    me.box(c, (big, big * 0.8, z1 - z0), m['chimney'])
    if lod < 2:
        me.box(to_local(Vector((u, v)), z1 + 0.04), (big + 0.12, big * 0.8 + 0.12, 0.08), m['chimney'])
    if lod == 0:  # a band of corbelled brick or stone under the cap
        me.box(to_local(Vector((u, v)), z1 - 0.22), (big + 0.08, big * 0.8 + 0.08, 0.12), m['chimney'])
    if lod == 0 and p['st']['chimney_mat'] == 'brick':
        for k in (-1, 1):
            q = to_local(Vector((u + k * big * 0.22, v)), z1 + 0.08)
            me.tube([q, q + Vector((0, 0, 0.32))], [0.08, 0.07], 8, m['pot'], cap=True)


def aerial(me, p, m):
    """The NZ roof's TV aerial: a mast off the ridge and a Yagi."""
    to_local, a, b, t, ends = p['ridge']
    u = -p['chimney_at'][0] * a * 0.5
    zr = p['top'] + t * b
    base = to_local(Vector((u, 0)), zr)
    tip = base + Vector((0, 0, 1.9))
    me.tube([base, tip], [0.022, 0.018], 6, m['gutter'])
    boom = to_local(Vector((u + 0.7, 0)), zr + 1.75) - to_local(Vector((u - 0.7, 0)), zr + 1.75)
    me.tube([tip - Vector((0, 0, 0.15)) - boom / 2, tip - Vector((0, 0, 0.15)) + boom / 2], [0.012, 0.012], 4, m['gutter'])
    side = boom.cross(Vector((0, 0, 1))).normalized()
    for k in range(7):
        c = tip - Vector((0, 0, 0.15)) + boom * (k / 6 - 0.5)
        half = 0.32 - 0.025 * k
        me.tube([c - side * half, c + side * half], [0.006, 0.006], 4, m['gutter'])


def veranda(me, e, p, m, lod):
    """The NZ villa's front veranda: deck, posts and a curved iron roof."""
    P, ln, d, n = e['P'], e['len'], e['d'], e['n']
    yaw = math.atan2(d.y, d.x)
    fl = p['floor']
    depth = 1.9
    s0, s1 = 0.35, ln - 0.35
    o = p['st']['overhang']
    hi = p['top'] - o * p['pitch'] - 0.28
    lo = hi - 0.45
    if lod < 2:
        me.box(P((s0 + s1) / 2, fl - 0.1, -depth / 2), (s1 - s0, depth, 0.2), m['deck'], rot=yaw)
        posts = max(2, round((s1 - s0) / 2.4) + 1)
        for k in range(posts):
            s = s0 + 0.08 + (s1 - s0 - 0.16) * k / (posts - 1)
            if lod == 0:  # turned posts
                prof = [(0.0, 0.07), (0.25, 0.07), (0.27, 0.05), (0.45, 0.045), (0.5, 0.055), (0.53, 0.04),
                        (0.85, 0.036), (0.88, 0.05), (0.92, 0.05), (0.94, 0.06), (1.0, 0.06)]
                pts = [P(s, fl + (lo - fl) * f, -depth + 0.1) for f, _ in prof]
                me.tube(pts, [rr for _, rr in prof], 8, m['frame'], cap=True)
            else:
                me.box(P(s, (fl + lo) / 2, -depth + 0.1), (0.1, 0.1, lo - fl), m['frame'], rot=yaw)
            if lod == 0:  # brackets
                for sgn in (-1, 1):
                    q = [P(s, lo - 0.02, -depth + 0.1), P(s + sgn * 0.35, lo - 0.02, -depth + 0.1),
                         P(s, lo - 0.35, -depth + 0.1)]
                    me.face(q, m['frame'])
                    me.face(q[::-1], m['frame'])
        # beam along the posts
        me.box(P((s0 + s1) / 2, lo - 0.08, -depth + 0.1), (s1 - s0, 0.12, 0.16), m['frame'], rot=yaw)
    # roof: bullnose curve at full detail, a straight sheet further off
    segs = {0: 6, 1: 2, 2: 1}[lod]
    prof = []
    for k in range(segs + 1):
        t = k / segs
        if segs > 1:
            ang = t * math.pi / 2
            prof.append((depth * 0.55 * math.sin(ang) + depth * 0.5 * t, hi - (hi - lo) * (1 - math.cos(ang)) * 0.95 - 0.08 * t))
        else:
            prof.append((depth * t + 0.1 * t, hi - (hi - lo) * t))
    for (x0, z0), (x1, z1) in zip(prof, prof[1:]):
        me.face([P(s1, z0, -x0), P(s0, z0, -x0), P(s0, z1, -x1), P(s1, z1, -x1)][::-1], m['veranda'])
    if lod < 2:
        door = e['door'] if e['door'] is not None else ln / 2
        steps(me, e, door, p, m, out=depth)


def steps(me, e, at, p, m, out=0.0):
    P, d = e['P'], e['d']
    yaw = math.atan2(d.y, d.x)
    fl = p['floor']
    n = max(1, round(fl / 0.18))
    rise = fl / (n + 1) if out else fl / n
    for k in range(n):
        z = rise * (k + 1)
        me.box(P(at, z / 2, -out - (n - k) * 0.28 + 0.14), (1.3, 0.28, z), m['deck'] if out else m['concrete'], rot=yaw)


# ---------------------------------------------------------------- gardens

def picket_image():
    """The picket pattern for the lighter fences: one picket a repeat."""
    import numpy as np
    img = bpy.data.images.get('pickets')
    if img:
        return img
    w, h = 64, 256
    a = np.zeros((h, w, 4), dtype=np.float32)
    a[..., :3] = 1.0
    xs = np.arange(w) / w
    zs = (np.arange(h) + 0.5) / h * 1.06
    pick = (np.abs(xs - 0.5) < 0.29)[None, :] & (zs[:, None] < 1.0 - 0.12 * np.abs(xs - 0.5)[None, :] / 0.29)
    rails = ((np.abs(zs - 0.3) < 0.045) | (np.abs(zs - 0.85) < 0.045))[:, None] & np.ones((1, w), bool)
    a[..., 3] = (pick | rails).astype(np.float32)
    a[..., :3] *= np.where(rails[..., None] & ~pick[..., None], 0.85, 1.0)
    img = bpy.data.images.new('pickets', w, h, alpha=True)
    img.pixels.foreach_set(a.ravel())
    import os
    import lookdev as L
    path = os.path.join(L.OUT, 'cards', 'pickets.png')
    os.makedirs(os.path.dirname(path), exist_ok=True)
    img.filepath_raw = path
    img.file_format = 'PNG'
    img.save()
    return img


def picket_panel_mat(colour):
    key = f'picket-panel-{colour}'
    if key in K.MATS:
        return K.MATS[key]
    mt = K.paint(key, colour, rough=0.6, two_sided=True)
    nt = mt.node_tree
    bsdf = nt.nodes['Principled BSDF']
    t = nt.nodes.new('ShaderNodeTexImage')
    t.image = picket_image()
    t.interpolation = 'Closest'
    mul = nt.nodes.new('ShaderNodeMix')
    mul.data_type = 'RGBA'
    mul.blend_type = 'MULTIPLY'
    mul.inputs['Factor'].default_value = 1.0
    nt.links.new(t.outputs['Color'], mul.inputs['A'])
    mul.inputs['B'].default_value = (*colour, 1)
    nt.links.new(mul.outputs['Result'], bsdf.inputs['Base Color'])
    cut = nt.nodes.new('ShaderNodeMath')
    cut.operation = 'GREATER_THAN'
    cut.inputs[1].default_value = 0.5
    nt.links.new(t.outputs['Alpha'], cut.inputs[0])
    nt.links.new(cut.outputs[0], bsdf.inputs['Alpha'])
    return mt


def garden(poly, p, edges, lod, name):
    """The front fence, wall or hedge, with a gap for the gate, and short
    returns down each side."""
    e = edges['front']
    me = K.Mesh(name)
    info = {}
    if e is None:
        return me.finish(), info
    fn = e['n']
    sa = Vector((-fn.y, fn.x))
    dmax = max(q.dot(fn) for q in poly)
    ss = [q.dot(sa) for q in poly]
    smin, smax = min(ss) - 2.5, max(ss) + 2.5
    line = dmax + p['yard']
    gate = (e['a'] + e['d'] * e['door']).dot(sa) if e['door'] is not None else (smin + smax) / 2
    gw = 0.6

    def at(s, dd):
        return fn * dd + sa * s
    runs = [(at(smin, line), at(gate - gw, line)), (at(gate + gw, line), at(smax, line))]
    if lod < 2:
        back = dmax - 1.5
        runs += [(at(smin, back), at(smin, line)), (at(smax, line), at(smax, back))]
    kind = p['garden']
    r = random.Random(p['seed'] + 7)
    for a, b in runs:
        {'picket': picket, 'hedge': hedge, 'brickwall': brickwall, 'stonewall': stonewall}[kind](me, a, b, p, lod, r)
    if kind in ('brickwall', 'stonewall') and lod < 2:
        for s in (gate - gw - 0.2, gate + gw + 0.2):
            me.box(Vector((*at(s, line), 0.6)), (0.4, 0.4, 1.2), wall_mat(kind), rot=math.atan2(sa.y, sa.x))
    info['gate'] = at(gate, line + 0.5)
    info['letterbox'] = at(gate + gw + 0.6, line + 0.35)
    info['letterbox_yaw'] = math.atan2(sa.y, sa.x)
    return me.finish(), info


def wall_mat(kind):
    return (K.mat('garden-brick', 'brick', (0.9, 0.82, 0.78), tile=1.1, rough=0.85) if kind == 'brickwall'
            else K.mat('garden-stone', 'stone', None, tile=2.0, rough=0.9))


def run_frame(a, b):
    d = b - a
    ln = d.length
    d = d / ln
    return ln, d, math.atan2(d.y, d.x)


def picket(me, a, b, p, lod, r):
    ln, d, yaw = run_frame(a, b)
    if ln < 0.2:
        return
    colour = (0.94, 0.94, 0.91) if p['wall_colour'] % 2 == 0 else p['st']['frame']
    paint_ = K.paint(f'picket-{colour}', colour, rough=0.6)
    n = Vector((d.y, -d.x))

    def P(s, z, off=0.0):
        q = a + d * s + n * off
        return Vector((q.x, q.y, z))
    if lod == 0:
        posts = max(1, math.ceil(ln / 2.4))
        for k in range(posts + 1):
            me.box(P(ln * k / posts, 0.6), (0.1, 0.1, 1.2), paint_, rot=yaw)
        for z in (0.3, 0.85):
            me.box(P(ln / 2, z, -0.06), (ln, 0.04, 0.09), paint_, rot=yaw)
        cnt = int(ln / 0.125)
        for k in range(cnt):
            s = (k + 0.5) * ln / cnt
            hw, th = 0.037, 0.011
            prof = [(-hw, 0.05), (hw, 0.05), (hw, 1.0), (0, 1.07), (-hw, 1.0)]
            front = [P(s + x, z, th) for x, z in prof]
            backf = [P(s + x, z, -th) for x, z in prof]
            me.face(front, paint_)
            me.face(backf[::-1], paint_)
            for i in range(5):
                j = (i + 1) % 5
                me.face([front[j], front[i], backf[i], backf[j]], paint_)
        return
    if lod == 1:
        posts = max(1, math.ceil(ln / 2.4))
        for k in range(posts + 1):
            me.box(P(ln * k / posts, 0.6), (0.1, 0.1, 1.2), paint_, rot=yaw)
    rep = 0.125
    me.face([P(0, 0.05), P(ln, 0.05), P(ln, 1.11), P(0, 1.11)], picket_panel_mat(colour),
            uvs=[(0, 0), (ln / rep, 0), (ln / rep, 1), (0, 1)])


def hedge(me, a, b, p, lod, r):
    ln, d, yaw = run_frame(a, b)
    if ln < 0.3:
        return
    h = p['hedge_h']
    n = Vector((d.y, -d.x))
    hm = K.mat('hedge', 'hedge', (0.62, 0.72, 0.5), tile=1.2, rough=0.9, normal=1.0)
    if lod == 2:
        me.box(Vector((*(a + d * ln / 2), h / 2)), (ln, 0.8, h), hm, rot=yaw)
        return
    sec = [(-0.42, 0), (-0.45, h * 0.55), (-0.38, h * 0.9), (0, h), (0.38, h * 0.9), (0.45, h * 0.55), (0.42, 0)]
    if lod == 1:
        sec = [(-0.42, 0), (-0.42, h * 0.85), (0, h), (0.42, h * 0.85), (0.42, 0)]
    steps_ = max(1, round(ln / (0.5 if lod == 0 else 1.5)))
    rows, uvs = [], []
    for k in range(steps_ + 1):
        s = ln * k / steps_
        row, uvr = [], []
        acc = 0.0
        for i, (x, z) in enumerate(sec):
            q = a + d * s + n * x
            jig = 0.07 * K.noise_at(q.x * 1.7, q.y * 1.7, z * 1.7) if lod == 0 and 0 < i < len(sec) - 1 else 0
            v = Vector((q.x, q.y, z)) + Vector((n.x, n.y, 0)) * jig * (1 if x >= 0 else -1) + Vector((0, 0, jig * 0.5))
            if i:
                acc += (Vector(sec[i]) - Vector(sec[i - 1])).length
            row.append(v)
            uvr.append((s, acc))
        rows.append(row)
        uvs.append(uvr)
    me.quad_strip(rows, hm, uvs)
    if lod == 0:
        leaves = K.mat('hedge-leaves', 'hedge-leaves', None, alpha=True, two_sided=True, rough=0.6, leaf=True)
        for k in range(int(ln * 5)):
            s = r.uniform(0.2, ln - 0.2)  # whole cards inside the run, so runs butt cleanly
            side = r.choice((-1, 1))
            z = r.uniform(0.3, h)
            x = side * (0.42 if z < h * 0.85 else 0.3)
            q = a + d * s + n * x
            me.card((q.x, q.y, z - 0.15), 0.4, 0.4, leaves, yaw=yaw + (0 if side > 0 else math.pi) + r.uniform(-0.6, 0.6),
                    tilt=r.uniform(-0.6, 0.3), bend=0.3)


def brickwall(me, a, b, p, lod, r, run=False):
    """`run`: a length laid end to end, so one pier, at its start and inside
    it; the next length's pier closes the gap."""
    ln, d, yaw = run_frame(a, b)
    if ln < 0.2:
        return
    bm = wall_mat('brickwall')
    mid = a + d * ln / 2
    me.box(Vector((mid.x, mid.y, 0.45)), (ln, 0.23, 0.9), bm, rot=yaw)
    if lod < 2:
        piers = max(1, round(ln / 3.0))
        for s in ([0.175] if run else [ln * k / piers for k in range(piers + 1)]):
            q = a + d * s
            me.box(Vector((q.x, q.y, 0.52)), (0.35, 0.35, 1.04), bm, rot=yaw)
    if lod == 0:
        cap = K.paint('capping', (0.72, 0.7, 0.66), rough=0.85)
        me.box(Vector((mid.x, mid.y, 0.93)), (ln, 0.3, 0.06), cap, rot=yaw)


def stonewall(me, a, b, p, lod, r):
    ln, d, yaw = run_frame(a, b)
    if ln < 0.2:
        return
    sm = wall_mat('stonewall')
    mid = a + d * ln / 2
    me.box(Vector((mid.x, mid.y, 0.5)), (ln, 0.45, 1.0), sm, rot=yaw)
    if lod < 2:
        me.box(Vector((mid.x, mid.y, 1.05)), (ln, 0.5, 0.1), sm, rot=yaw)


# ---------------------------------------------------------------- road furniture

LETTERBOX_COLOURS = [(0.6, 0.08, 0.06), (0.1, 0.3, 0.18), (0.12, 0.2, 0.42), (0.08, 0.08, 0.09), (0.9, 0.9, 0.87)]


def letterbox(lod, colour=0, name='letterbox'):
    """A New Zealand letterbox on a timber post; the slot faces the road
    (-y)."""
    me = K.Mesh(f'{name}-lod{lod}')
    box = K.paint(f'letterbox-{colour}', LETTERBOX_COLOURS[colour], rough=0.35, metal=0.2)
    post = K.mat('post', 'timber', (0.7, 0.62, 0.52), tile=1.0, rough=0.85)
    me.box((0, 0.05, 0.5), (0.09, 0.09, 1.0), post, top=False)
    w, dd, h, z0 = 0.34, 0.44, 0.24, 1.0
    if lod == 2:
        me.box((0, 0, z0 + h / 2 + 0.06), (w, dd, h + 0.12), box, bottom=True)
        return me.finish()
    me.box((0, 0, z0 + h / 2), (w, dd, h), box, top=False, bottom=True)
    segs = 8 if lod == 0 else 3
    arc = [(w / 2 * math.cos(math.pi * k / segs), z0 + h + w / 2 * math.sin(math.pi * k / segs)) for k in range(segs + 1)]
    for (x0, z0_), (x1, z1_) in zip(arc, arc[1:]):
        me.face([(x1, -dd / 2, z1_), (x0, -dd / 2, z0_), (x0, dd / 2, z0_), (x1, dd / 2, z1_)], box, smooth=True)
    for y, rev in ((-dd / 2, False), (dd / 2, True)):
        pts = [(x, y, z) for x, z in arc]
        me.face(pts[::-1] if rev else pts, box)
    if lod == 0:
        dark = K.paint('slot', (0.02, 0.02, 0.02), rough=0.9)
        me.face([(-0.11, -dd / 2 - 0.003, z0 + h - 0.06), (0.11, -dd / 2 - 0.003, z0 + h - 0.06),
                 (0.11, -dd / 2 - 0.003, z0 + h - 0.025), (-0.11, -dd / 2 - 0.003, z0 + h - 0.025)], dark)
        num = K.paint('house-number', (0.95, 0.95, 0.92), rough=0.4)
        me.face([(-0.06, -dd / 2 - 0.003, z0 + 0.04), (0.06, -dd / 2 - 0.003, z0 + 0.04),
                 (0.06, -dd / 2 - 0.003, z0 + 0.15), (-0.06, -dd / 2 - 0.003, z0 + 0.15)], num)
        me.box((0, dd / 2 + 0.01, z0 + h / 2 + 0.05), (w - 0.06, 0.02, h - 0.02), box)
        # a hood over the slot, the bearer under the box, the door's knob
        me.box((0, -dd / 2 - 0.012, z0 + h - 0.012), (0.26, 0.024, 0.012), box)
        me.box((0, 0.0, z0 - 0.025), (0.12, dd - 0.06, 0.05), post, bottom=True)
        me.box((0, dd / 2 + 0.03, z0 + h / 2 + 0.08), (0.04, 0.02, 0.04), box)
    return me.finish()


def kerb(lod, length=4.0, name='kerb-footpath', sump=False):
    """Kerb and channel, grass berm and concrete footpath: a 4 m length
    along +y, the road on the +x side (its edge at x = 0, road level z = 0).
    `sump`: a stormwater sump in the middle, its grate in the channel and
    its inlet in the kerb face."""
    me = K.Mesh(f'{name}-lod{lod}')
    conc = K.mat('concrete', 'concrete', None, tile=1.5, rough=0.9)
    path = K.mat('footpath', 'concrete', (0.93, 0.92, 0.9), tile=1.5, rough=0.9)
    grass = K.mat('berm', 'ground', None, tile=3.0, rough=0.95, normal=0.8)
    if lod == 0:
        kerb_full(me, length, conc, path, grass, sump)
        return me.finish()
    if lod == 1:
        prof = [(0, 0, conc), (-0.34, -0.015, conc), (-0.38, 0.15, conc), (-0.5, 0.15, grass), (-2.4, 0.17, path),
                (-3.9, 0.185, grass), (-4.4, 0.17, None)]
    else:
        prof = [(0, 0, conc), (-0.45, 0.15, grass), (-2.4, 0.17, path), (-3.9, 0.18, grass), (-4.4, 0.17, None)]
    acc = 0.0
    for (x0, z0, mt), (x1, z1, _) in zip(prof, prof[1:]):
        seg = math.hypot(x1 - x0, z1 - z0)
        me.face([(x0, 0, z0), (x0, length, z0), (x1, length, z1), (x1, 0, z1)], mt,
                uvs=[(acc, 0), (acc, length), (acc + seg, length), (acc + seg, 0)])
        acc += seg
    if sump:  # the grate and the inlet, drawn on
        iron = K.paint('cast-iron', (0.1, 0.1, 0.1), rough=0.55, metal=0.7)
        y0, y1 = length / 2 - 0.45, length / 2 + 0.45
        me.face([(-0.04, y0, 0.002), (-0.04, y1, 0.002), (-0.33, y1, 0.002), (-0.33, y0, 0.002)], iron,
                out_from=(-0.2, length / 2, -1.0))
        if lod == 1:
            # just proud of the kerb face, turned toward the road
            me.face([(-0.344, y0, 0.02), (-0.344, y1, 0.02), (-0.366, y1, 0.11), (-0.366, y0, 0.11)], iron,
                     out_from=(-1, length / 2, 0.06))
    return me.finish()


def kerb_full(me, length, conc, path, grass, sump):
    """Kerb and channel at full detail: a dished channel, a battered kerb
    face with a rounded nose, the berm rising gently to a footpath with
    eased edges and saw cuts; with `sump`, a grated pit and a kerb inlet."""
    def strip(prof, mt, ys, u0=0.0):
        """A smooth sheet along y over a profile of (x, z) points."""
        acc, us = u0, []
        for k, (x, z) in enumerate(prof):
            if k:
                acc += math.hypot(x - prof[k - 1][0], z - prof[k - 1][1])
            us.append(acc)
        ys = ys[::-1]  # rows toward -y, so the faces look up
        me.quad_strip([[Vector((x, y, z)) for x, z in prof] for y in ys], mt,
                      [[(u, y) for u in us] for y in ys])
        return acc
    chan = [(-0.34 * k / 6, -0.03 * math.sin(math.pi * k / 6) - 0.012 * k / 6) for k in range(7)]
    nose = [(-0.4 + 0.03 * math.cos(math.pi / 2 * k / 3), 0.12 + 0.03 * math.sin(math.pi / 2 * k / 3)) for k in range(4)]
    face_ = [(-0.34, -0.012)] + nose + [(-0.475, 0.15), (-0.49, 0.147), (-0.5, 0.14)]
    berm = [(-0.5, 0.14), (-0.9, 0.148), (-1.45, 0.155), (-2.0, 0.158), (-2.38, 0.16)]
    foot = [(-2.38, 0.16), (-2.4, 0.18), (-2.41, 0.185), (-3.89, 0.185), (-3.9, 0.18), (-3.92, 0.165)]
    back = [(-3.92, 0.165), (-4.15, 0.168), (-4.4, 0.17)]
    ends = (0.0, length)
    if sump:
        y0, y1 = length / 2 - 0.45, length / 2 + 0.45
        iron = K.paint('cast-iron', (0.1, 0.1, 0.1), rough=0.55, metal=0.7)
        pit = K.paint('sump-dark', (0.02, 0.02, 0.02), rough=0.9)
        for ys in ((0.0, y0), (y1, length)):
            strip(chan, conc, ys)
        # grate frame flush with the channel, bars across the flow, the pit below
        x0, x1, zt = -0.03, -0.33, -0.022
        me.face([(x0, y0, -0.3), (x0, y1, -0.3), (x1, y1, -0.3), (x1, y0, -0.3)], pit, out_from=(-0.17, length / 2, -1.0))
        for a, b in (((x0, y0), (x0, y1)), ((x1, y1), (x1, y0))):
            mx = (a[0] + b[0]) / 2
            me.face([(a[0], a[1], zt), (b[0], b[1], zt), (b[0], b[1], -0.3), (a[0], a[1], -0.3)], pit,
                    out_from=(2 * mx + 0.18, length / 2, -0.15))
        for y, s in ((y0, -1), (y1, 1)):  # the channel's dish closed down to the pit
            me.face([(x, y, z) for x, z in chan] + [(-0.34, y, -0.3), (0, y, -0.3)], conc,
                    out_from=(-0.17, y + s, -0.15))
        below = (-0.17, length / 2, -1.0)  # the slips either side of the grate look up
        me.face([(0, y0, 0), (0, y1, 0), (x0, y1, zt), (x0, y0, zt)], conc, out_from=below)
        me.face([(x1, y0, zt), (x1, y1, zt), (-0.34, y1, -0.012), (-0.34, y0, -0.012)], conc, out_from=below)
        for k in range(10):
            y = y0 + 0.03 + (y1 - y0 - 0.06) * k / 9
            me.box((-0.18, y, zt - 0.02), (0.3, 0.025, 0.04), iron, bottom=False)
        for x in (x0 - 0.005, x1 + 0.005):
            me.box((x, length / 2, zt - 0.02), (0.012, y1 - y0, 0.04), iron)
        # the kerb: whole either side, the inlet between under a steel lintel
        for ys in ((0.0, y0), (y1, length)):
            strip(face_, conc, ys)
        lip = [(-0.34, -0.012), (-0.345, 0.02)]
        strip(lip, conc, (y0, y1))
        top = [(-0.37, 0.11)] + nose + face_[5:]
        strip(top, conc, (y0, y1))
        me.box((-0.36, length / 2, 0.1), (0.03, y1 - y0, 0.03), iron, bottom=True)
        # the inlet: a dark recess back under the lintel, every face turned
        # toward the road or into the recess (from behind they are culled)
        xb = -0.46
        inside = (-0.4, length / 2, 0.065)
        me.face([(-0.345, y0, 0.02), (-0.345, y1, 0.02), (xb, y1, 0.02), (xb, y0, 0.02)], pit, out_from=(-0.4, length / 2, -1))
        me.face([(xb, y0, 0.02), (xb, y1, 0.02), (xb, y1, 0.11), (xb, y0, 0.11)], pit, out_from=(-1, length / 2, 0.065))
        me.face([(-0.37, y0, 0.11), (-0.37, y1, 0.11), (xb, y1, 0.11), (xb, y0, 0.11)], pit, out_from=(-0.4, length / 2, 1))
        for y, s in ((y0, 1), (y1, -1)):
            me.face([(-0.345, y, 0.02), (-0.37, y, 0.11), (xb, y, 0.11), (xb, y, 0.02)], conc,
                    out_from=(inside[0], y - s, inside[2]))
    else:
        strip(chan, conc, ends)
        strip(face_, conc, ends)
    strip(berm, grass, ends)
    strip(foot, path, ends)
    strip(back, grass, ends)
    cut = K.paint('saw-cut', (0.25, 0.25, 0.24), rough=0.9)
    for k in range(3):  # saw cuts across the footpath
        y = 1.5 * k + 0.5
        me.face([(-2.41, y, 0.1855), (-3.89, y, 0.1855), (-3.89, y + 0.012, 0.1855), (-2.41, y + 0.012, 0.1855)][::-1], cut)


def power_pole(lod, transformer=False, name='power-pole'):
    """A New Zealand concrete power pole: high-voltage crossarm on top, the
    low-voltage one below. Returns (object, where the wires hold on, in the
    pole's own coordinates)."""
    me = K.Mesh(f'{name}-lod{lod}')
    conc = K.mat('pole-concrete', 'concrete', (0.85, 0.85, 0.83), tile=1.5, rough=0.85)
    arm = K.mat('crossarm', 'timber', (0.6, 0.55, 0.5), tile=1.0, rough=0.9)
    ins = K.paint('insulator', (0.55, 0.42, 0.33), rough=0.3)
    steel = K.paint('galv', (0.6, 0.62, 0.62), rough=0.4, metal=0.8)
    sides = {0: 12, 1: 6, 2: 4}[lod]
    rings = {0: 6, 1: 2, 2: 2}[lod]
    H = 11.0
    me.tube([(0, 0, H * k / (rings - 1)) for k in range(rings)],
            [0.17 - 0.06 * k / (rings - 1) for k in range(rings)], sides, conc, cap=True)
    holds = []
    for z, half, xs in ((10.6, 1.2, (-1.05, 0.4, 1.05)), (9.4, 1.0, (-0.9, -0.45, 0.45, 0.9))):
        me.box((0, -0.16, z), (2 * half, 0.1, 0.1), arm, bottom=True)
        for x in xs:
            if lod == 2:
                holds.append(Vector((x, -0.16, z + 0.05)))
                continue
            s = 8 if lod == 0 else 4
            if lod == 0:
                me.tube([(x, -0.16, z + 0.05), (x, -0.16, z + 0.1), (x, -0.16, z + 0.12), (x, -0.16, z + 0.18),
                         (x, -0.16, z + 0.2), (x, -0.16, z + 0.25)], [0.025, 0.06, 0.06, 0.045, 0.045, 0.03], s, ins, cap=True)
            else:
                me.tube([(x, -0.16, z + 0.05), (x, -0.16, z + 0.25)], [0.05, 0.035], s, ins, cap=True)
            holds.append(Vector((x, -0.16, z + 0.25)))
        if lod == 0:
            for sgn in (-1, 1):
                me.box((sgn * 0.35, -0.14, z - 0.32), (0.04, 0.02, 0.75), steel, top=False)
    if transformer:
        tank = K.paint('transformer', (0.42, 0.47, 0.44), rough=0.5, metal=0.3)
        tside = {0: 16, 1: 8, 2: 6}[lod]
        me.tube([(0, -0.55, 7.0), (0, -0.55, 8.0)], [0.32, 0.32], tside, tank, cap=True)
        if lod < 2:
            me.box((0, -0.2, 7.6), (0.12, 0.3, 0.3), steel)
    return me.finish(), holds


def wires(a_pts, b_pts, lod, name='power-lines', sag=0.7):
    """Wires hanging between matching hold points (world coordinates)."""
    me = K.Mesh(f'{name}-lod{lod}')
    wire = K.paint('wire', (0.18, 0.18, 0.19), rough=0.4, metal=0.6)
    segs = {0: 20, 1: 10, 2: 5}[lod]
    for a, b in zip(a_pts, b_pts):
        path = []
        for k in range(segs + 1):
            t = k / segs
            q = a.lerp(b, t)
            q.z -= sag * 4 * t * (1 - t) * (a - b).length / 40.0
            path.append(q)
        if lod == 2:
            me.ribbon(path, [0.03] * len(path), wire, hint=Vector((0, 0, 1)))
        else:
            me.tube(path, [0.012] * len(path), 4 if lod == 0 else 3, wire, smooth=True)
    return me.finish()


def road_sign(lod, name='road-sign-50'):
    """New Zealand 50 km/h speed limit sign, facing -y."""
    me = K.Mesh(f'{name}-lod{lod}')
    steel = K.paint('galv', (0.6, 0.62, 0.62), rough=0.4, metal=0.8)
    red = K.paint('sign-red', (0.62, 0.03, 0.03), rough=0.35)
    white = K.paint('sign-white', (0.92, 0.92, 0.9), rough=0.35)
    black = K.paint('sign-black', (0.02, 0.02, 0.02), rough=0.4)
    back = K.paint('sign-back', (0.5, 0.52, 0.52), rough=0.5, metal=0.5)
    me.tube([(0, 0.03, 0), (0, 0.03, 2.55)], [0.03, 0.03], {0: 10, 1: 6, 2: 4}[lod], steel, cap=True)
    zc, R, r_in = 2.2, 0.3, 0.235
    segs = {0: 40, 1: 20, 2: 10}[lod]
    ring = [(math.cos(2 * math.pi * k / segs), math.sin(2 * math.pi * k / segs)) for k in range(segs)]
    for k in range(segs):
        (c0, s0), (c1, s1) = ring[k], ring[(k + 1) % segs]
        me.face([(R * c0, 0, zc + R * s0), (R * c1, 0, zc + R * s1), (r_in * c1, 0, zc + r_in * s1),
                 (r_in * c0, 0, zc + r_in * s0)], red)
        me.face([(R * c1, 0.012, zc + R * s1), (R * c1, 0, zc + R * s1), (R * c0, 0, zc + R * s0),
                 (R * c0, 0.012, zc + R * s0)], back)
    me.face([(r_in * c, 0, zc + r_in * s) for c, s in ring], white)
    me.face([(R * c, 0.012, zc + R * s) for c, s in ring][::-1], back)
    if lod < 2:
        text_into(me, '50', black, size=0.28, at=Vector((0, -0.002, zc - 0.1)), resolution=4 if lod == 0 else 1)
    if lod == 0:
        for z in (zc - 0.15, zc + 0.15):
            me.box((0, 0.025, z), (0.08, 0.03, 0.04), steel)
    return me.finish()


def text_into(me, text, material, size, at, resolution=4):
    """Letters (Blender's own font) laid on the face of a sign facing -y."""
    cu = bpy.data.curves.new('txt', 'FONT')
    cu.body = text
    cu.size = size
    cu.align_x = 'CENTER'
    cu.resolution_u = resolution
    tob = bpy.data.objects.new('txt', cu)
    bpy.context.scene.collection.objects.link(tob)
    dg = bpy.context.evaluated_depsgraph_get()
    tm = bpy.data.meshes.new_from_object(tob.evaluated_get(dg))
    bpy.data.objects.remove(tob)
    before = set(me.bm.faces)
    me.bm.from_mesh(tm)
    mi = me.mi(material)
    rot = Matrix.Rotation(math.pi / 2, 4, 'X')
    new = [f for f in me.bm.faces if f not in before]
    verts = {v for f in new for v in f.verts}
    for v in verts:
        v.co = (rot @ v.co.to_4d()).to_3d() + at
    for f in new:
        f.material_index = mi
        f.normal_update()
        if f.normal.y > 0:
            f.normal_flip()
    bpy.data.meshes.remove(tm)


def street_lamp(lod, name='street-lamp'):
    """A galvanised street-light pole with an outreach arm and an LED head
    reaching over the road (+x)."""
    me = K.Mesh(f'{name}-lod{lod}')
    steel = K.paint('galv', (0.6, 0.62, 0.62), rough=0.4, metal=0.8)
    head = K.paint('lamp-head', (0.32, 0.34, 0.35), rough=0.45, metal=0.5)
    lens = K.mat('lamp-lens', None, (0.75, 0.75, 0.7), rough=0.15)
    sides = {0: 12, 1: 6, 2: 4}[lod]
    H = 8.0
    me.tube([(0, 0, 0), (0, 0, H * 0.5), (0, 0, H)], [0.085, 0.07, 0.055], sides, steel)
    if lod == 0:
        me.box((0, 0, 0.02), (0.32, 0.32, 0.04), steel)
        me.box((0, 0, 0.35), (0.2, 0.2, 0.7), steel, top=False)
        door = K.paint('galv-door', (0.55, 0.57, 0.57), rough=0.5, metal=0.8)
        me.box((0.105, 0, 0.38), (0.012, 0.13, 0.42), door)
        for sx in (-1, 1):  # hold-down bolts
            for sy in (-1, 1):
                me.box((sx * 0.12, sy * 0.12, 0.05), (0.025, 0.025, 0.03), steel)
        me.tube([(0, 0, H - 0.3), (0, 0, H - 0.12)], [0.075, 0.075], sides, steel, cap=True)
    segs = {0: 8, 1: 4, 2: 2}[lod]
    arm = []
    for k in range(segs + 1):
        a = (math.pi / 2) * k / segs
        arm.append((0.6 * (1 - math.cos(a)) + 0.9 * k / segs, 0, H + 0.6 * math.sin(a) - 0.05 * k / segs))
    me.tube([(0, 0, H - 0.2)] + arm, [0.05] + [0.04] * (segs + 1), max(4, sides - 4), steel)
    hx = arm[-1][0] + 0.32
    hz = arm[-1][2]
    if lod == 2:
        me.box((hx, 0, hz), (0.65, 0.26, 0.1), head, bottom=True)
        return me.finish()
    # head: tapered body, lens underneath
    pts = [(-0.33, -0.12, 0.06), (0.33, -0.1, 0.03), (0.33, 0.1, 0.03), (-0.33, 0.12, 0.06),
           (-0.33, -0.13, -0.04), (0.33, -0.11, -0.03), (0.33, 0.11, -0.03), (-0.33, 0.13, -0.04)]
    q = [Vector((hx + x, y, hz + z)) for x, y, z in pts]
    mid = sum(q, Vector()) / 8
    for f in ((0, 1, 2, 3), (4, 0, 3, 7), (1, 5, 6, 2), (0, 4, 5, 1), (3, 2, 6, 7)):
        me.face([q[i] for i in f], head, out_from=mid)
    me.face([q[4], q[5], q[6], q[7]], lens, out_from=mid)
    return me.finish()
