"""PedalMate biome kits: build, export and render (Blender 5.2, headless).

  blender -b --factory-startup -P kits.py -- --tex <textures dir> --out <out dir>
          --what town|jungle|farm|town-close|trees-close|town-scene|jungle-scene [--size 2560x1440] [--quick]

--what town     every town piece (seven example houses with their gardens, and
                the road furniture) at levels of detail 0, 1 and 2 plus a far
                card; each exported as .glb with its sidecar .json
                (<out>/town/glb, pictures in <out>/town/textures), triangles
                counted in <out>/town-kit.json; renders town-houses,
                town-furniture and town-lods (.png) at golden hour.
--what jungle   the same for the jungle kit: jungle-plants, jungle-lods.
--what farm     the same for the farmland kit: farm-pieces, farm-lods.
--what town-close  three houses at full detail, close up.
--what trees-close  each kit tree at full detail from the road, sun behind
                the rider and then ahead (nothing exported).
--what town-scene / jungle-scene
                a road through a small New Zealand town / through jungle, at
                golden hour, as a rider sees it.
--what town-map --map <folder> --area <name> [--centre x,y] [--radius m]
                a real town from the corridor's map data (its footprint and
                road dumps), every house made by the generator, from the air.
--quick         small and fast, for checking the script.

Near-real look only. Textures come from the art pipeline
(textures/make_textures.py --config kits.json, plus the first round's
ground, asphalt, rock, bark and leaves); a missing one falls back to a
plain colour.
"""

import math
import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import bpy  # noqa: E402
from mathutils import Matrix, Vector  # noqa: E402

import lookdev as L  # noqa: E402

L.TIME = 'sunset'  # lookdev's low-sun exposure and warm haze; the sun itself is set below
QUICK = '--quick' in L.argv

import kit_common as K  # noqa: E402
import town as T  # noqa: E402

COUNTS = {}


# ---------------------------------------------------------------- light

def golden(elev, az):
    """Golden hour: the sun `elev` degrees up, toward compass angle `az`
    (degrees from +x, counter-clockwise; 90 = straight down the road)."""
    L.sun_angles = lambda: (math.radians(elev), math.radians(az))
    L.setup_world()
    sun = bpy.data.objects['sun']
    sun.data.color = (1.0, 0.7, 0.45)
    sun.data.energy = 3.8
    return sun


def crisp(energy=5.5, shadow=0.01, sky_fill=0.35):
    """For small sets (sheets, close-ups): the sun lamp alone lights from the
    sun's direction (the sky's own sun disc is light no shadow can stop), the
    sky only fills the shade (`sky_fill` of its strength), and the shadows
    are sharp. A scene may use it with shadow=None (its shadows stay at the
    default resolution): kilometre-long shadows at fine resolution lose
    Eevee's GL context on SimRig."""
    nodes = bpy.context.scene.world.node_tree.nodes
    sky = next((n for n in nodes if n.type == 'TEX_SKY'), None)
    if sky is not None and hasattr(sky, 'sun_disc'):
        sky.sun_disc = False
    nodes['Background'].inputs['Strength'].default_value *= sky_fill
    sun = bpy.data.objects['sun']
    sun.data.energy = energy
    if shadow is not None and hasattr(sun.data, 'shadow_maximum_resolution'):
        sun.data.shadow_maximum_resolution = shadow


def camera(pos, look, lens):
    sc = bpy.context.scene
    cam = bpy.data.objects.new('cam', bpy.data.cameras.new('cam'))
    sc.collection.objects.link(cam)
    sc.camera = cam
    cam.location = pos
    cam.rotation_euler = (Vector(look) - Vector(pos)).to_track_quat('-Z', 'Y').to_euler()
    cam.data.lens = lens
    cam.data.clip_end = 9000
    return cam


def render(name):
    sc = bpy.context.scene
    if QUICK:
        sc.render.resolution_percentage = 35
        if hasattr(sc.eevee, 'taa_render_samples'):
            sc.eevee.taa_render_samples = 16
    sc.render.filepath = os.path.join(L.OUT, name + '.png')
    bpy.ops.render.render(write_still=True)
    print('WROTE', sc.render.filepath, flush=True)


# ---------------------------------------------------------------- building pieces

LICENCE = 'MIT'  # the repository's own; every shape and picture is made by these scripts


def piece(kit, name, build, kind, card=True, leaf=False, length_m=None, wire_points=None, turn=0.0):
    """Build a piece at lod 0, 1 and 2 (build(lod) gives an object or a list
    of objects, joined into one), make the far card from lod 0, export the
    lot as one .glb (nodes <name>-lod0, -lod1, -lod2, -card) with its
    sidecar and count each one's triangles. `kind` is the renderer's (tree,
    palm, shrub, groundcover, prop, roadside, building-module, building);
    `length_m` for a piece laid in runs (x 0..length_m, road side toward -y
    here, which is glTF's +z); `wire_points` where a pole's wires leave it,
    in glTF's frame; `turn` spins the mesh about z before export. `leaf`: a
    plant, whose card lets light through and sways. Returns {lod: [object]}
    with lod 1, 2 and the card hidden."""
    out, c, nodes = {}, {}, {}
    for lod in (0, 1, 2):
        objs = build(lod)
        objs = list(objs) if isinstance(objs, (list, tuple)) else [objs]
        o = K.join(objs, f'{name}-lod{lod}')
        if turn:
            o.data.transform(Matrix.Rotation(turn, 4, 'Z'))
        out[lod] = [o]
        nodes[o.name] = o
        c[f'lod{lod}'] = K.tris([o])
    if card:
        cd = K.far_card(out[0], f'{name}-card', leaf=leaf)
        cd.name = f'{name}-card'
        out['card'] = [cd]
        nodes[cd.name] = cd
        c['card'] = K.tris([cd])
    folder = kit.split('-')[0]  # town-parts go in town
    side = {'kind': kind, 'biomes': [folder], 'licence': LICENCE,
            'source': f'own (tools/art/blender/{folder}.py)', 'credit': ''}
    if length_m:
        side['length_m'] = length_m
    if wire_points:
        side['wire_points'] = wire_points
    K.export_piece(nodes, name, folder, side)
    for k, objs in out.items():
        if k:
            K.hide(objs)
    COUNTS.setdefault(kit, {})[name] = c
    print('PIECE', kit, name, c, flush=True)
    return out


def move(objs, dx, dy, dz=0.0, yaw=None):
    for o in objs:
        o.location.x += dx
        o.location.y += dy
        o.location.z += dz
        if yaw is not None:
            o.rotation_euler.z += yaw


def floor(size, mat):
    me = K.Mesh('floor')
    h = size / 2
    me.face([(-h, -h, 0), (h, -h, 0), (h, h, 0), (-h, h, 0)], mat)
    return me.finish()


# ---------------------------------------------------------------- town

HOUSES = [
    # name, style, levels, footprint (front toward -y)
    ('nz-villa', 'nz', 1, [(-6, -4.5), (1.4, -4.5), (1.4, -6.9), (6, -6.9), (6, 4.5), (-6, 4.5)]),
    ('nz-bungalow', 'nz', 1, [(-6.5, -4.2), (6.5, -4.2), (6.5, 4.2), (-6.5, 4.2)]),
    ('nz-odd-lot', 'nz', 1, [(-5.5, -4.5), (5.0, -4.0), (6.2, 4.5), (-5.0, 4.8)]),
    ('brick-t', 'brick', 1, [(-7.5, -1.5), (-2.5, -1.5), (-2.5, -5.5), (2.5, -5.5), (2.5, -1.5), (7.5, -1.5),
                             (7.5, 4.5), (-7.5, 4.5)]),
    ('brick-two-storey', 'brick', 2, [(-5.5, -4.3), (5.5, -4.3), (5.5, 4.3), (-5.5, 4.3)]),
    ('stone-house', 'stone', 2, [(-6, -3.8), (6, -3.8), (6, 3.8), (-6, 3.8)]),
    ('stone-l', 'stone', 2, [(-6, -3.5), (6, -3.5), (6, 3.5), (2, 3.5), (2, 8.5), (-3, 8.5), (-3, 3.5), (-6, 3.5)]),
]


def town_kit():
    golden(12, 235)
    crisp()
    L.setup_render()
    pal = {'grass': L.material('ground', None, rough=0.95, tile=3.0, bump=0.5, macro=True)}
    houses = {}
    for i, (name, style, levels, fp) in enumerate(HOUSES):
        def build(lod, fp=fp, style=style, levels=levels, i=i, name=name):
            h, g, info = T.house(fp, levels, style, seed=100 + i, lod=lod, name=name)
            # A hedge or picket fence brings texture sets of its own, which take
            # a house over the renderer's 4 a level: left out, and the renderer
            # lays fence-hedge / fence-picket runs. Walls share the house's brick or stone.
            if info['garden'] in ('hedge', 'picket'):
                bpy.data.objects.remove(g)
                return [h]
            return [h, g]
        houses[name] = piece('town', name, build, 'building')
    # Poles are built with the crossarm along x, for scenes whose roads run
    # along y; turned like the kerbs, the arm runs across a road along x.
    # Where the wires leave, after the turn, in glTF's frame (x, z up, -y toward the road).
    pole_turn = -math.pi / 2
    tmp, holds = T.power_pole(0, name='holds')
    bpy.data.objects.remove(tmp)
    holds = [Matrix.Rotation(pole_turn, 4, 'Z') @ h for h in holds]
    wire_points = [[round(h.x, 3), round(h.z, 3), round(-h.y, 3)] for h in holds]
    furn = {
        'letterbox': piece('town', 'letterbox', lambda lod: T.letterbox(lod, 0), 'prop'),
        # kerbs are built along +y with the road at +x: turned to run along +x, road toward -y
        'kerb-footpath': piece('town', 'kerb-footpath', lambda lod: T.kerb(lod), 'roadside', card=False,
                               length_m=4.0, turn=-math.pi / 2),
        'kerb-sump': piece('town', 'kerb-sump', lambda lod: T.kerb(lod, sump=True, name='kerb-sump'), 'roadside',
                           card=False, length_m=4.0, turn=-math.pi / 2),
        'power-pole': piece('town', 'power-pole', lambda lod: T.power_pole(lod)[0], 'prop', wire_points=wire_points,
                            turn=pole_turn),
        'power-pole-transformer': piece('town', 'power-pole-transformer',
                                        lambda lod: T.power_pole(lod, transformer=True, name='power-pole-transformer')[0],
                                        'prop', wire_points=wire_points, turn=pole_turn),
        'road-sign-50': piece('town', 'road-sign-50', lambda lod: T.road_sign(lod), 'prop'),
        'street-lamp': piece('town', 'street-lamp', lambda lod: T.street_lamp(lod), 'prop'),
    }
    K.save_counts(COUNTS['town'], 'town-kit')
    town_parts()
    K.glow_leaves()
    L.haze()

    # sheet 1: the houses, with their gardens
    fl = floor(400, pal['grass'])
    spots = [(-33, 12), (-11, 12), (11, 12), (33, 12), (-22, -14), (0, -14), (22, -14)]
    labels = []
    for (name, style, levels, fp), (x, y) in zip(HOUSES, spots):
        move(houses[name][0], x, y)
        labels.append(K.label(f'{name}  ({T.STYLES[style]["label"]}, {levels} level{"s" * (levels > 1)})',
                              (x, y - 14.5, 0.2), size=0.9))
    for k in furn:
        K.hide(furn[k][0])
    camera((0, -75, 34), (0, 4, 2), 32)
    render('town-houses')
    for (name, *_), (x, y) in zip(HOUSES, spots):
        K.hide(houses[name][0])
    K.hide(labels)

    # sheet 2: road furniture, on a stretch of kerb and footpath (the road
    # behind, toward +y: each length turned round, so it runs back from its origin)
    kerbs = []
    for k in range(6):
        o = bpy.data.objects.new(f'kerb.{k}', furn['kerb-sump' if k == 2 else 'kerb-footpath'][0][0].data)
        o.location = (-6 + 4 * k, 0, 0)
        o.rotation_euler = (0, 0, math.pi)
        bpy.context.scene.collection.objects.link(o)
        kerbs.append(o)
    road = K.Mesh('road')
    asphalt = L.material('asphalt', (0.3, 0.3, 0.31), rough=0.85, tile=4.0, bump=0.3, macro=True)
    road.face([(-12, 0, 0), (16, 0, 0), (16, 8, 0), (-12, 8, 0)], asphalt)
    road = road.finish()
    fl.location.z = -0.02
    pole = furn['power-pole'][0]
    move(pole, -8, -1.0)
    pole2 = furn['power-pole-transformer'][0]
    move(pole2, 12, -1.0)
    K.hide(pole + pole2, False)
    wires = T.wires([h + Vector((-8, -1.0, 0)) for h in holds], [h + Vector((12, -1.0, 0)) for h in holds], 0)
    lamp = furn['street-lamp'][0]
    move(lamp, 4, -1.0, yaw=math.pi / 2)
    sign = furn['road-sign-50'][0]
    move(sign, -3, -1.0)
    lb = furn['letterbox'][0]
    move(lb, 1.0, -4.15, 0.17)  # at the back of the footpath
    K.hide(lamp + sign + lb, False)
    fences = []
    for k, kind in enumerate(('picket', 'hedge', 'brickwall', 'stonewall')):
        me = K.Mesh(f'fence-{kind}')
        p = T.choose('nz', 3 + k, 1, None)
        # a row of their own in front, low enough that the footpath behind shows
        getattr(T, kind)(me, Vector((-8.0 + 4.0 * k, -8.0)), Vector((-4.4 + 4.0 * k, -8.0)), p, 0, random.Random(k))
        fences.append(me.finish())
    camera((-2, -24, 6.0), (1, 2, 3.0), 28)
    render('town-furniture')
    K.hide(kerbs + [road, wires] + pole + pole2 + lamp + sign + lb + fences)

    # sheet 3: levels of detail, side by side
    name = 'nz-villa'
    row = [houses[name][0], houses[name][1], houses[name][2], houses[name]['card']]
    for k, objs in enumerate(row):
        for o in objs:
            o.location = (-27 + 18 * k, 10, 0)
        K.hide(objs, False)
        lab = ('lod 0', 'lod 1', 'lod 2', 'far card')[k]
        n = COUNTS['town'][name]['card' if k == 3 else f'lod{k}']
        K.label(f'{lab}: {n:,} triangles', (-27 + 18 * k, -7.5, 0.05), size=1.0)
    for k, objs in enumerate([furn['street-lamp'][0], furn['street-lamp'][1], furn['street-lamp'][2],
                              furn['street-lamp']['card']]):
        for o in objs:
            o.location = (-27 + 18 * k + 7, -3.5, 0)
            o.rotation_euler.z = math.pi / 2
        K.hide(objs, False)
    camera((0, -48, 16), (0, 6, 3.5), 30)
    render('town-lods')


def town_parts():
    """The generator's parts on their own, for a renderer that fits them to
    footprints itself: each style's window and door unit (see T.unit), and
    2.4 m runs of each garden boundary. Exported like the pieces, no card."""
    parts = {}
    for style in ('nz', 'brick', 'stone'):
        for kind in ('window', 'door'):
            nm = f'{kind}-{style}'
            parts[nm] = piece('town-parts', nm, lambda lod, s=style, k=kind, nm=nm:
                              T.unit(s, k, lod, name=f'{nm}-lod{lod}')[0], 'building-module', card=False)
    for k, kind in enumerate(('picket', 'hedge', 'brickwall', 'stonewall')):
        nm = f'fence-{kind}-2.4m'

        def run(lod, kind=kind, nm=nm, k=k):
            me = K.Mesh(f'{nm}-lod{lod}')
            args = (me, Vector((0, 0)), Vector((2.4, 0)), T.choose('nz', 3 + k, 1, None), lod, random.Random(k))
            getattr(T, kind)(*args, **({'run': True} if kind == 'brickwall' else {}))
            return me.finish()
        parts[nm] = piece('town-parts', nm, run, 'roadside', card=False, length_m=2.4)
    for objs in parts.values():
        K.hide(objs[0])
    K.save_counts(COUNTS['town-parts'], 'town-parts')


def town_close():
    """Three houses at full detail, close, as a rider at the kerb sees them;
    then the kerb itself, with a sump, a letterbox, a street light and the
    50 sign."""
    golden(10, 200)
    crisp()
    L.setup_render()
    grass = L.material('ground', None, rough=0.95, tile=3.0, bump=0.5, macro=True)
    fl = floor(400, grass)
    made = []
    for i, (name, style, levels, fp) in enumerate(HOUSES):
        if name in ('nz-villa', 'brick-t', 'stone-house'):
            made.append((name, T.house(fp, levels, style, seed=100 + i, lod=0, name=name)[:2]))
    street = kerb_set(grass)
    K.glow_leaves()
    L.haze()
    for name, objs in made:
        K.hide([o for _, os_ in made for o in os_] + street)
        K.hide(objs, False)
        camera((-9.5, -17.5, 1.6), (0.8, -1.0, 2.3), 30)
        render(f'town-close-{name}')
    K.hide([o for _, os_ in made for o in os_])
    K.hide(street, False)
    fl.location.z = -0.4
    camera((1.7, -3.2, 1.45), (-1.2, 6.0, 0.45), 30)
    render('town-close-kerb')


def kerb_set(grass):
    """A stretch of street edge at full detail, road on +x, hidden."""
    asphalt = L.material('asphalt', (0.3, 0.3, 0.31), rough=0.85, tile=4.0, bump=0.3, macro=True)
    me = K.Mesh('kerb-road')
    me.face([(0, -10, 0), (9, -10, 0), (9, 130, 0), (0, 130, 0)], asphalt)
    me.face([(9, -10, 0), (60, -10, 0), (60, 130, 0), (9, 130, 0)], grass)
    me.face([(-60, -10, 0.17), (-4.4, -10, 0.17), (-4.4, 130, 0.17), (-60, 130, 0.17)], grass)
    objs = [me.finish()]
    plain = T.kerb(0, name='kerb-plain')
    sump = T.kerb(0, sump=True, name='kerb-sumpy')
    for k in range(32):
        src = sump if k == 2 else plain
        o = bpy.data.objects.new(f'kerb.{k}', src.data)
        o.location = (0, -8 + 4 * k, 0)
        bpy.context.scene.collection.objects.link(o)
        objs.append(o)
    bpy.data.objects.remove(plain)
    bpy.data.objects.remove(sump)
    lb = T.letterbox(0, 0)
    lb.location = (-4.15, 6.5, 0.17)
    lamp = T.street_lamp(0)
    lamp.location = (-0.75, 9.0, 0.15)
    sign = T.road_sign(0)
    sign.location = (-0.7, 15.0, 0.15)
    pole, _ = T.power_pole(0, name='kerb-pole')
    pole.location = (-0.85, 24.0, 0.15)
    objs += [lb, lamp, sign, pole]
    K.hide(objs)
    return objs


def town_scene():
    golden(8, 38)
    L.setup_render()
    import scenes
    T_scene = scenes.Town()
    T_scene.build()
    K.glow_leaves()
    L.haze()
    camera(T_scene.CAM, T_scene.LOOK, 24)
    render('town-scene')


def town_map():
    """A real town from the corridor's map data (--map <folder> --area <name>
    [--centre x,y] [--radius m]), seen from the air at golden hour."""
    golden(9, 230)
    L.setup_render()
    import scenes
    cen = L.arg('centre')
    M = scenes.MapTown(L.arg('map'), L.arg('area', 'arrowtown'),
                       tuple(float(v) for v in cen.split(',')) if cen else None, float(L.arg('radius', '260')))
    M.build(M.CAM)
    K.glow_leaves()
    L.haze()
    for m in bpy.data.materials:  # from the air the haze is thinner: half as much a metre
        for n in (m.node_tree.nodes if m.node_tree else ()):
            if n.type == 'MATH' and n.operation == 'MULTIPLY' and -0.01 < n.inputs[1].default_value < 0:
                n.inputs[1].default_value *= 0.5
    camera(M.CAM, M.LOOK, 32)
    render(f'town-map-{L.arg("area", "arrowtown")}')


# ---------------------------------------------------------------- jungle

# (name, seed, the renderer's kind). The vines hang from the buttress tree's
# branches: the renderer takes no piece that hangs on its own, so `J.vines`
# (a curtain under a branch) is only drawn in the jungle scene.
PLANTS = [('palm-coconut', 10, 'palm'), ('palm-nikau', 11, 'palm'), ('tree-fern', 12, 'palm'),
          ('banana', 13, 'palm'), ('buttress-tree', 14, 'tree'), ('undergrowth-broadleaf', 16, 'shrub'),
          ('undergrowth-fern', 17, 'groundcover'), ('undergrowth-shrub', 18, 'shrub')]


def jungle_kit():
    import jungle as J
    golden(12, 235)
    crisp()
    L.setup_render()
    floor_mat = K.mat('forest-floor', 'forest-floor', None, tile=2.5, rough=0.95, normal=1.0)
    plants = {}
    for name, seed, kind in PLANTS:
        fn = getattr(J, name.replace('-', '_'))
        plants[name] = piece('jungle', name, lambda lod, fn=fn, seed=seed, name=name: fn(lod, seed=seed, name=name),
                             kind, leaf=True)
    K.save_counts(COUNTS['jungle'], 'jungle-kit')
    K.glow_leaves()
    L.haze()
    floor(400, floor_mat)
    spots = {'buttress-tree': (-6, 30), 'palm-coconut': (-24, 14), 'palm-nikau': (-13, 10), 'tree-fern': (-2, 8),
             'banana': (8, 7), 'undergrowth-broadleaf': (-14, -3), 'undergrowth-fern': (-4, -4),
             'undergrowth-shrub': (6, -4)}
    for name, (x, y) in spots.items():
        move(plants[name][0], x, y)
        K.label(name, (x, y - 2.8, 0.05), size=0.7)
    camera((0, -34, 9), (0, 10, 9), 26)
    render('jungle-plants')
    for name in spots:
        K.hide(plants[name][0])
    for o in [o for o in bpy.data.objects if o.name.startswith('label:')]:
        K.hide([o])
    for y, name in ((10, 'palm-coconut'), (0, 'tree-fern'), (-8, 'undergrowth-broadleaf')):
        for k, key in enumerate((0, 1, 2, 'card')):
            objs = plants[name][key]
            for o in objs:
                o.location = (-21 + 14 * k, y, 0)
            K.hide(objs, False)
            n = COUNTS['jungle'][name]['card' if key == 'card' else f'lod{key}']
            K.label(f'{name} {"far card" if key == "card" else f"lod {key}"}: {n:,}',
                    (-21 + 14 * k, objs[0].location.y - 2.5, 0.05), size=0.55)
    camera((0, -44, 11), (0, 0, 5), 30)
    render('jungle-lods')


# ---------------------------------------------------------------- farmland

# name, farm.py builder, kind, piece() options; runs go x 0..length_m, road toward -y
FARM = [('fence-post-wire-5m', 'fence_post_wire', 'roadside', dict(card=False, length_m=5.0)),
        ('farm-gate-3.6m', 'farm_gate', 'roadside', dict(card=False, length_m=3.6)),
        ('hay-bale-wrapped', 'hay_bale_wrapped', 'prop', {}),
        ('hay-bale-straw', 'hay_bale_straw', 'prop', {}),
        ('water-trough', 'water_trough', 'prop', {}),
        ('farm-letterbox', 'farm_letterbox', 'prop', {}),
        ('hay-barn', 'hay_barn', 'building', {}),
        ('macrocarpa', 'macrocarpa', 'tree', dict(leaf=True)),
        ('cabbage-tree', 'cabbage_tree', 'palm', dict(leaf=True)),
        ('flax', 'flax', 'shrub', dict(leaf=True))]


def farm_kit():
    import farm as F
    golden(12, 235)
    crisp()
    L.setup_render()
    grass = L.material('ground', None, rough=0.95, tile=3.0, bump=0.5, macro=True)
    pcs = {}
    for i, (name, fn, kind, opts) in enumerate(FARM):
        build = getattr(F, fn)
        pcs[name] = piece('farm', name, lambda lod, b=build, s=20 + i, n=name: b(lod, seed=s, name=n), kind, **opts)
    K.save_counts(COUNTS['farm'], 'farm-kit')
    K.glow_leaves()
    L.haze()
    floor(400, grass)

    # sheet 1: a farm road's edge: fence runs with a gate, the letterbox at
    # the road, bales, trough, barn and the plants behind
    def run(name, x, y):
        src = pcs[name][0][0]
        o = bpy.data.objects.new(f'{name}@{x}', src.data)
        o.location = (x, y, 0)
        bpy.context.scene.collection.objects.link(o)
        return o
    runs = [run('fence-post-wire-5m', x, 0) for x in (-16.0, -11.0, -6.0)]
    runs += [run('farm-gate-3.6m', -1.0, 0)]
    runs += [run('fence-post-wire-5m', x, 0) for x in (2.6, 7.6, 12.6)]
    for name in ('fence-post-wire-5m', 'farm-gate-3.6m'):
        K.hide(pcs[name][0])
    spots = {'farm-letterbox': (4.0, -1.6), 'hay-bale-wrapped': (8.0, 6.0), 'hay-bale-straw': (11.0, 5.0),
             'water-trough': (-9.0, 5.5), 'flax': (-3.5, 4.0), 'cabbage-tree': (-15.0, 8.0),
             'hay-barn': (9.0, 18.0), 'macrocarpa': (-8.0, 22.0)}
    for name, (x, y) in spots.items():
        move(pcs[name][0], x, y)
    road = K.Mesh('road')
    road.face([(-30, -9, 0.01), (30, -9, 0.01), (30, -3, 0.01), (-30, -3, 0.01)],
              L.material('asphalt', (0.3, 0.3, 0.31), rough=0.85, tile=4.0, bump=0.3, macro=True))
    road = road.finish()
    camera((-1, -30, 6.5), (0, 8, 4.5), 26)
    render('farm-pieces')
    for name in spots:
        K.hide(pcs[name][0])
    K.hide(runs + [road])

    # sheet 2: the plants (and the barn) at each level of detail and the far card
    for y, name, sp in ((30, 'macrocarpa', 19), (12, 'hay-barn', 16), (0, 'cabbage-tree', 11), (-9, 'flax', 7)):
        for k, key in enumerate((0, 1, 2, 'card')):
            objs = pcs[name][key]
            for o in objs:
                o.location = ((k - 1.5) * sp, y, 0)
            K.hide(objs, False)
            n = COUNTS['farm'][name]['card' if key == 'card' else f'lod{key}']
            K.label(f'{name} {"far card" if key == "card" else f"lod {key}"}: {n:,}',
                    ((k - 1.5) * sp, y - 3.0 - (4.0 if name in ('macrocarpa', 'hay-barn') else 0.0), 0.05), size=0.6)
    camera((0, -52, 16), (0, 10, 6), 30)
    render('farm-lods')


TREES = [('macrocarpa', 'farm', 27), ('cabbage-tree', 'farm', 28), ('buttress-tree', 'jungle', 14),
         ('palm-coconut', 'jungle', 10)]


def trees_close():
    """Each kit tree at full detail as a rider sees it from the road: once
    with the low sun behind the rider (tree-<name>-front) and once looking
    into it (tree-<name>-back), where leaves show whether they let light
    through. Nothing is exported."""
    import farm as F
    import jungle as J
    golden(14, 235)
    crisp()
    L.setup_render()
    floor(600, L.material('ground', None, rough=0.95, tile=3.0, bump=0.5, macro=True))
    made = []
    for name, kit, seed in TREES:
        o = getattr(F if kit == 'farm' else J, name.replace('-', '_'))(0, seed=seed, name=name)
        made.append((name, K.join(o if isinstance(o, list) else [o], name)))
    K.glow_leaves()
    L.haze()
    for name, o in made:
        K.hide([p for _, p in made])
        K.hide([o], False)
        h = max((o.matrix_world @ Vector(c)).z for c in o.bound_box)
        d = 1.45 * h + 2.0
        for side, (cx, cy) in (('front', (-0.3 * d, -d)), ('back', (0.3 * d, d))):
            camera((cx, cy, 1.6), (0, 0, 0.45 * h), 24)
            render(f'tree-{name}-{side}')


def jungle_scene():
    golden(9, 80)
    # under a canopy the sky's sun disc lights through every leaf: off, so
    # the sun comes through the gaps and the shade stays shade
    crisp(energy=5.0, shadow=None, sky_fill=0.55)
    L.setup_render()
    import scenes
    J_scene = scenes.Jungle()
    J_scene.build()
    K.glow_leaves(0.5)
    L.haze()
    camera(J_scene.CAM, J_scene.LOOK, 24)
    render('jungle-scene')


# ---------------------------------------------------------------- main

def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    os.makedirs(os.path.join(L.OUT, 'cards'), exist_ok=True)
    {'town': town_kit, 'jungle': jungle_kit, 'farm': farm_kit, 'town-close': town_close, 'town-scene': town_scene,
     'jungle-scene': jungle_scene, 'town-map': town_map, 'trees-close': trees_close}[L.WHAT]()


if __name__ == '__main__':  # blender -P runs it as __main__; try_pieces.py imports its lists
    main()
