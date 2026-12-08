"""PedalMate look-dev scene and assets, built by script in Blender (5.2).

Run headless:
  blender -b --factory-startup -P lookdev.py -- --tex <textures dir> --out <out dir>
          --what scene|assets --style real|stylised [--time day|sunset]
          [--engine eevee|cycles] [--size 2560x1440] [--view road|wide]

--what assets  builds the tree (3 variants) and the dry-stone wall, each at
               three levels of detail, exports them as .glb and writes their
               triangle counts to <out>/assets-<style>.json, then renders a
               close look at them.
--what scene   builds a Valley-Loop-like stretch (road, verge, walls, fields,
               trees, hills, sky) and renders one still.

Textures come from the art pipeline (`tools/art/textures`): for each material
<name>-<style>-albedo.png and <name>-<style>-height.png. Missing textures fall
back to plain colours, so the scene still builds.
"""

import bpy
import bmesh
import json
import math
import os
import random
import sys
from mathutils import Vector, Matrix, noise

# ---------------------------------------------------------------- arguments

argv = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []


def arg(name, default=None):
    if '--' + name in argv:
        return argv[argv.index('--' + name) + 1]
    return default


TEX = arg('tex', '')
OUT = arg('out', '.')
WHAT = arg('what', 'scene')
STYLE = arg('style', 'real')
TIME = arg('time', 'day')
ENGINE = arg('engine', 'eevee')
VIEW = arg('view', 'road')
SKIP = set(arg('skip', '').split(','))  # for finding faults: grass, haze, trees, walls
W, H = (int(v) for v in arg('size', '2560x1440').split('x'))
os.makedirs(OUT, exist_ok=True)
REAL = STYLE == 'real'

# ---------------------------------------------------------------- the land

def road_x(y):
    """Where the road runs: a gentle S along +y."""
    return 38.0 * math.sin(y / 140.0) + 12.0 * math.sin(y / 53.0)


def road_z(y):
    return 6.0 * math.sin(y / 210.0) + 0.012 * y


def fbm(x, y, octaves=5):
    s, a, f = 0.0, 1.0, 1.0
    for _ in range(octaves):
        s += a * noise.noise(Vector((x * f, y * f, 0.37)))
        a *= 0.5
        f *= 2.03
    return s


def ground(x, y):
    """Land height: flat by the road, rolling fields, hills rising far off."""
    d = abs(x - road_x(y))
    fields = 6.0 * fbm(x / 170.0, y / 170.0, 4)
    far = max(0.0, min(1.0, (math.hypot(x * 1.3, y - 250.0) - 140.0) / 520.0))
    hills = (45.0 + 170.0 * far) * max(0.0, fbm(x / 650.0 + 3.1, y / 650.0 - 1.7, 5) + 0.25) * far
    z = road_z(y) + fields + hills
    t = max(0.0, min(1.0, (d - 6.0) / 22.0))
    t = t * t * (3 - 2 * t)
    return road_z(y) - 0.15 + (z - road_z(y) + 0.15) * t


# ---------------------------------------------------------------- materials

def tex_path(name, kind):
    p = os.path.join(TEX, f'{name}-{STYLE}-{kind}.png')
    return p if TEX and os.path.exists(p) else None


def image(path, colour=True):
    img = bpy.data.images.load(path, check_existing=True)
    if not colour:
        img.colorspace_settings.name = 'Non-Color'
    return img


def material(name, base, rough=0.8, tile=4.0, bump=0.4, alpha_tex=None, two_sided=False, macro=False):
    """A material from the pipeline's textures, projected from the object's
    own coordinates (box projection), so no UVs are needed."""
    m = bpy.data.materials.new(f'{name}-{STYLE}')
    m.use_nodes = True
    nt = m.node_tree
    n = nt.nodes
    bsdf = n['Principled BSDF']
    bsdf.inputs['Roughness'].default_value = rough
    albedo = tex_path(name, 'albedo')
    height = tex_path(name, 'height')
    coord = n.new('ShaderNodeTexCoord')
    mapping = n.new('ShaderNodeMapping')
    mapping.inputs['Scale'].default_value = (1 / tile, 1 / tile, 1 / tile)
    nt.links.new(coord.outputs['Object'], mapping.inputs['Vector'])
    if albedo:
        t = n.new('ShaderNodeTexImage')
        t.image = image(albedo)
        t.projection = 'BOX'
        t.projection_blend = 0.3
        nt.links.new(mapping.outputs['Vector'], t.inputs['Vector'])
        col = t.outputs['Color']
        if base is not None:
            mix = n.new('ShaderNodeMix')
            mix.data_type = 'RGBA'
            mix.blend_type = 'MULTIPLY'
            mix.inputs['Factor'].default_value = 1.0
            nt.links.new(col, mix.inputs['A'])
            mix.inputs['B'].default_value = (*base, 1)
            col = mix.outputs['Result']
        if macro:
            # break up the repeat: the same texture at a second, odd scale
            # mixed by slow noise, then large patches lighter and darker
            t2 = n.new('ShaderNodeTexImage')
            t2.image = t.image
            t2.projection = 'BOX'
            t2.projection_blend = 0.3
            m2 = n.new('ShaderNodeMapping')
            m2.inputs['Scale'].default_value = (0.37 / tile,) * 3
            m2.inputs['Rotation'].default_value = (0, 0, 0.7)
            nt.links.new(coord.outputs['Object'], m2.inputs['Vector'])
            nt.links.new(m2.outputs['Vector'], t2.inputs['Vector'])
            nz = n.new('ShaderNodeTexNoise')
            nz.inputs['Scale'].default_value = 0.04
            nz.inputs['Detail'].default_value = 3
            nt.links.new(coord.outputs['Object'], nz.inputs['Vector'])
            mx = n.new('ShaderNodeMix')
            mx.data_type = 'RGBA'
            nt.links.new(nz.outputs['Fac'], mx.inputs['Factor'])
            nt.links.new(col, mx.inputs['A'])
            nt.links.new(t2.outputs['Color'], mx.inputs['B'])
            nz2 = n.new('ShaderNodeTexNoise')
            nz2.inputs['Scale'].default_value = 0.012
            nt.links.new(coord.outputs['Object'], nz2.inputs['Vector'])
            ramp = n.new('ShaderNodeValToRGB')
            ramp.color_ramp.elements[0].color = (0.72, 0.7, 0.55, 1)
            ramp.color_ramp.elements[1].color = (1.15, 1.1, 0.95, 1)
            nt.links.new(nz2.outputs['Fac'], ramp.inputs['Fac'])
            mul = n.new('ShaderNodeMix')
            mul.data_type = 'RGBA'
            mul.blend_type = 'MULTIPLY'
            mul.inputs['Factor'].default_value = 1.0
            nt.links.new(mx.outputs['Result'], mul.inputs['A'])
            nt.links.new(ramp.outputs['Color'], mul.inputs['B'])
            col = mul.outputs['Result']
        surface_colour = col
    else:
        surface_colour = None
        bsdf.inputs['Base Color'].default_value = (*(base or (0.5, 0.5, 0.5)), 1)
    if height and bump > 0:
        h = n.new('ShaderNodeTexImage')
        h.image = image(height, colour=False)
        h.projection = 'BOX'
        h.projection_blend = 0.3
        nt.links.new(mapping.outputs['Vector'], h.inputs['Vector'])
        b = n.new('ShaderNodeBump')
        b.inputs['Strength'].default_value = bump
        b.inputs['Distance'].default_value = 0.05
        nt.links.new(h.outputs['Color'], b.inputs['Height'])
        nt.links.new(b.outputs['Normal'], bsdf.inputs['Normal'])
    if alpha_tex:
        a = n.new('ShaderNodeTexImage')
        a.image = image(alpha_tex)
        uv = n.new('ShaderNodeUVMap')
        nt.links.new(uv.outputs['UV'], a.inputs['Vector'])
        surface_colour = a.outputs['Color']
        nt.links.new(a.outputs['Alpha'], bsdf.inputs['Alpha'])
        if REAL:
            bsdf.inputs['Subsurface Weight'].default_value = 0.0
            tr = bsdf.inputs.get('Transmission Weight')
            if tr:
                tr.default_value = 0.0
    if surface_colour is not None:
        if REAL:
            nt.links.new(surface_colour, bsdf.inputs['Base Color'])
        else:
            toon(nt, surface_colour, bsdf)
    elif not REAL:
        toon(nt, None, bsdf)
    if hasattr(m, 'surface_render_method'):
        m.surface_render_method = 'DITHERED'
    m.use_backface_culling = not two_sided
    return m


def toon(nt, colour, bsdf):
    """Stylised: light in three flat bands (Eevee's Shader to RGB), colour kept
    flat and a touch more saturated."""
    n = nt.nodes
    out = n['Material Output']
    diff = n.new('ShaderNodeBsdfDiffuse')
    if bsdf.inputs['Normal'].links:
        nt.links.new(bsdf.inputs['Normal'].links[0].from_socket, diff.inputs['Normal'])
    s2r = n.new('ShaderNodeShaderToRGB')
    nt.links.new(diff.outputs['BSDF'], s2r.inputs['Shader'])
    ramp = n.new('ShaderNodeValToRGB')
    ramp.color_ramp.interpolation = 'CONSTANT'
    e = ramp.color_ramp.elements
    e[0].position, e[0].color = 0.0, (0.42, 0.45, 0.62, 1)
    e[1].position, e[1].color = 0.12, (0.78, 0.76, 0.80, 1)
    e3 = e.new(0.45)
    e3.color = (1.05, 1.0, 0.92, 1)
    # the light reaching a surface runs to about 4 in full sun: scale it so
    # the bands fall at shade, half light and full light
    lum = n.new('ShaderNodeRGBToBW')
    nt.links.new(s2r.outputs['Color'], lum.inputs['Color'])
    scale = n.new('ShaderNodeMath')
    scale.operation = 'MULTIPLY'
    scale.inputs[1].default_value = 0.22 if TIME == 'day' else 0.32
    nt.links.new(lum.outputs['Val'], scale.inputs[0])
    nt.links.new(scale.outputs[0], ramp.inputs['Fac'])
    mul = n.new('ShaderNodeMix')
    mul.data_type = 'RGBA'
    mul.blend_type = 'MULTIPLY'
    mul.inputs['Factor'].default_value = 1.0
    if colour is not None:
        hsv = n.new('ShaderNodeHueSaturation')
        hsv.inputs['Saturation'].default_value = 1.1
        nt.links.new(colour, hsv.inputs['Color'])
        nt.links.new(hsv.outputs['Color'], mul.inputs['A'])
    else:
        mul.inputs['A'].default_value = bsdf.inputs['Base Color'].default_value
    nt.links.new(ramp.outputs['Color'], mul.inputs['B'])
    em = n.new('ShaderNodeEmission')
    nt.links.new(mul.outputs['Result'], em.inputs['Color'])
    shader = em.outputs['Emission']
    if bsdf.inputs['Alpha'].links:
        tr = n.new('ShaderNodeBsdfTransparent')
        mix = n.new('ShaderNodeMixShader')
        nt.links.new(bsdf.inputs['Alpha'].links[0].from_socket, mix.inputs['Fac'])
        nt.links.new(tr.outputs['BSDF'], mix.inputs[1])
        nt.links.new(shader, mix.inputs[2])
        shader = mix.outputs['Shader']
    nt.links.new(shader, out.inputs['Surface'])


def flat(name, colour, rough=0.6):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    bsdf = m.node_tree.nodes['Principled BSDF']
    bsdf.inputs['Base Color'].default_value = (*colour, 1)
    bsdf.inputs['Roughness'].default_value = rough
    if not REAL:
        toon(m.node_tree, None, bsdf)
    return m


# ---------------------------------------------------------------- mesh helpers

def obj_from_bm(name, bm, mats=()):
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    for m in mats:
        me.materials.append(m)
    o = bpy.data.objects.new(name, me)
    bpy.context.scene.collection.objects.link(o)
    return o


def tube(bm, p0, p1, r0, r1, sides, mat=0):
    axis = (p1 - p0).normalized()
    side = axis.orthogonal().normalized()
    up = axis.cross(side)
    rings = []
    for p, r in ((p0, r0), (p1, r1)):
        ring = []
        for i in range(sides):
            a = 2 * math.pi * i / sides
            ring.append(bm.verts.new(p + (side * math.cos(a) + up * math.sin(a)) * r))
        rings.append(ring)
    for i in range(sides):
        j = (i + 1) % sides
        f = bm.faces.new((rings[0][i], rings[0][j], rings[1][j], rings[1][i]))
        f.material_index = mat
        f.smooth = True


def triangles(o):
    dg = bpy.context.evaluated_depsgraph_get()
    me = o.evaluated_get(dg).to_mesh()
    n = sum(len(p.vertices) - 2 for p in me.polygons)
    o.evaluated_get(dg).to_mesh_clear()
    return n


# ---------------------------------------------------------------- the tree

LEAF_PNG = None


def leaf_material():
    p = tex_path('leaves', 'albedo')
    if not REAL:
        # stylised: flat green blobs; the toon light does the shaping
        return flat('leaves-flat', (0.16, 0.42, 0.1))
    if p:
        return material('leaves', None, rough=0.7, alpha_tex=p, two_sided=True, bump=0)
    return flat('leaves-flat', (0.12, 0.3, 0.07))


def tree(seed, lod, bark, leaves):
    """A broadleaf tree: recursive tapered branches; leaf cards (real) or
    leaf clumps (stylised) at the twigs. lod 0 full, 1 lighter."""
    rnd = random.Random(seed)
    sides = (10, 5)[lod]
    depth = (4, 3)[lod]
    bm = bmesh.new()
    uv = bm.loops.layers.uv.new('UVMap')
    tips = []

    def grow(p, d, length, r, level):
        bend = Vector((rnd.uniform(-0.15, 0.15), rnd.uniform(-0.15, 0.15), 0))
        mid = p + (d + bend).normalized() * length * 0.5
        end = mid + (d - bend * 0.5).normalized() * length * 0.5
        tube(bm, p, mid, r, r * 0.85, sides)
        tube(bm, mid, end, r * 0.85, r * 0.7, sides)
        if level >= depth:
            tips.append((end, d))
            return
        kids = rnd.randint(3, 4) if level else rnd.randint(4, 5)
        for k in range(kids):
            at = rnd.uniform(0.55, 1.0) if level else rnd.uniform(0.5, 0.95)
            base = p.lerp(end, at)
            yaw = 2 * math.pi * (k + rnd.random() * 0.6) / kids
            pitch = math.radians(rnd.uniform(30, 58))
            nd = (d * math.cos(pitch) + Vector((math.cos(yaw), math.sin(yaw), 0)) * math.sin(pitch)).normalized()
            nd.z = max(nd.z, 0.15)
            grow(base, nd.normalized(), length * rnd.uniform(0.55, 0.7), r * 0.55, level + 1)

    grow(Vector((0, 0, -0.3)), Vector((0, 0, 1)), rnd.uniform(5.5, 7.5), 0.32, 0)
    keep = (tips if lod == 0 else tips[::2]) if REAL else tips[::3 + 2 * lod]
    for end, d in keep:
        if REAL:
            for _ in range(5 if lod == 0 else 4):
                c = end + Vector((rnd.uniform(-.6, .6), rnd.uniform(-.6, .6), rnd.uniform(-.3, .5)))
                s = rnd.uniform(1.0, 1.6) * (1.0 if lod == 0 else 1.35)
                rot = Matrix.Rotation(rnd.uniform(0, 6.28), 3, 'Z') @ Matrix.Rotation(rnd.uniform(-1.1, 1.1), 3, 'X')
                vs = [bm.verts.new(c + rot @ Vector(q) * s) for q in ((-.5, 0, -.5), (.5, 0, -.5), (.5, 0, .5), (-.5, 0, .5))]
                f = bm.faces.new(vs)
                f.material_index = 1
                for loop, t in zip(f.loops, ((0, 0), (1, 0), (1, 1), (0, 1))):
                    loop[uv].uv = t
        else:
            ret = bmesh.ops.create_icosphere(bm, subdivisions=(2, 1)[lod], radius=rnd.uniform(1.9, 2.6))
            c = end + Vector((0, 0, 0.4))
            for v in ret['verts']:
                v.co = c + Vector((v.co.x, v.co.y, v.co.z * 0.8)) * (1 + 0.18 * noise.noise(v.co * 1.7 + Vector((seed, 0, 0))))
            for f in {f for v in ret['verts'] for f in v.link_faces}:
                f.material_index = 1
                f.smooth = True
    return obj_from_bm(f'tree{seed}-lod{lod}', bm, (bark, leaves))


def tree_card(src, name, res=512):
    """LOD 2: two crossed quads showing a picture of the tree, rendered from
    the side on a clear background."""
    sc = bpy.context.scene
    keep = (sc.camera, sc.render.resolution_x, sc.render.resolution_y, sc.render.film_transparent, sc.render.filepath)
    others = [o for o in sc.objects if o is not src and o.type == 'MESH' and not o.hide_render]
    for o in others:
        o.hide_render = True
    bb = [src.matrix_world @ Vector(c) for c in src.bound_box]
    hgt = max(v.z for v in bb) - min(v.z for v in bb)
    wid = max(max(v.x for v in bb) - min(v.x for v in bb), max(v.y for v in bb) - min(v.y for v in bb))
    size = max(hgt, wid) * 1.05
    cz = (max(v.z for v in bb) + min(v.z for v in bb)) / 2
    cam = bpy.data.objects.new('cardcam', bpy.data.cameras.new('cardcam'))
    sc.collection.objects.link(cam)
    cam.data.type = 'ORTHO'
    cam.data.ortho_scale = size
    cam.location = (src.location.x, src.location.y - 60, cz)
    cam.rotation_euler = (math.pi / 2, 0, 0)
    sc.camera = cam
    sc.render.resolution_x = sc.render.resolution_y = res
    sc.render.film_transparent = True
    path = os.path.join(OUT, f'{name}.png')
    sc.render.filepath = path
    bpy.ops.render.render(write_still=True)
    for o in others:
        o.hide_render = False
    sc.camera, sc.render.resolution_x, sc.render.resolution_y, sc.render.film_transparent, sc.render.filepath = keep
    bpy.data.objects.remove(cam)
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    bsdf = nt.nodes['Principled BSDF']
    t = nt.nodes.new('ShaderNodeTexImage')
    t.image = bpy.data.images.load(path)
    nt.links.new(t.outputs['Color'], bsdf.inputs['Base Color'])
    nt.links.new(t.outputs['Alpha'], bsdf.inputs['Alpha'])
    bsdf.inputs['Roughness'].default_value = 0.9
    bm = bmesh.new()
    uv = bm.loops.layers.uv.new('UVMap')
    z0 = cz - size / 2
    for ang in (0, math.pi / 2):
        dx, dy = math.cos(ang) * size / 2, math.sin(ang) * size / 2
        vs = [bm.verts.new(v) for v in ((-dx, -dy, z0), (dx, dy, z0), (dx, dy, z0 + size), (-dx, -dy, z0 + size))]
        f = bm.faces.new(vs)
        for loop, tt in zip(f.loops, ((0, 0), (1, 0), (1, 1), (0, 1))):
            loop[uv].uv = tt
    o = obj_from_bm(name, bm, (m,))
    return o


# ---------------------------------------------------------------- the wall

def wall(seed, length, lod, rock):
    """A dry-stone wall section along +x: two faces of stones in courses,
    upright cope stones on top."""
    rnd = random.Random(seed)
    bm = bmesh.new()
    sub = (2, 1, 0)[lod]
    x = 0.0
    rows = (0.0, 0.32, 0.6)
    stones = []
    for zi, z in enumerate(rows):
        x = rnd.uniform(-0.2, 0)
        while x < length:
            w = rnd.uniform(0.35, 0.6) * (1.0 if lod < 2 else 1.6)
            stones.append((Vector((x + w / 2, 0, z + 0.16)), (w * 0.55, 0.32 - zi * 0.05, 0.17)))
            x += w * 0.92
    x = 0.0
    while x < length and lod < 2:
        w = rnd.uniform(0.12, 0.2)
        stones.append((Vector((x + w, 0, 0.98)), (w * 0.6, 0.2, 0.2)))
        x += w * 1.8
    if lod == 2:
        stones.append((Vector((length / 2, 0, 0.98)), (length / 2, 0.2, 0.16)))
    for c, (sx, sy, sz) in stones:
        ret = bmesh.ops.create_icosphere(bm, subdivisions=sub + 1, radius=1.0)
        for v in ret['verts']:
            p = v.co.copy()
            d = 1 + 0.22 * noise.noise(p * 1.9 + Vector((c.x * 3.1, seed, c.z * 5)))
            p = Vector((math.copysign(abs(p.x) ** 0.35, p.x), math.copysign(abs(p.y) ** 0.4, p.y), math.copysign(abs(p.z) ** 0.45, p.z)))
            v.co = c + Vector((p.x * sx, p.y * sy, p.z * sz)) * d
        for f in {f for v in ret['verts'] for f in v.link_faces}:
            f.smooth = lod < 2
    return obj_from_bm(f'wall{seed}-lod{lod}', bm, (rock,))


# ---------------------------------------------------------------- grass

def grass_tuft(mat):
    rnd = random.Random(7)
    bm = bmesh.new()
    blades = 14 if REAL else 7
    for i in range(blades):
        a = rnd.uniform(0, 6.28)
        lean = Vector((math.cos(a), math.sin(a), 0)) * rnd.uniform(0.05, 0.18)
        h = rnd.uniform(0.18, 0.34) if REAL else rnd.uniform(0.22, 0.3)
        w = 0.012 if REAL else 0.035
        base = Vector((rnd.uniform(-.06, .06), rnd.uniform(-.06, .06), 0))
        side = Vector((-math.sin(a), math.cos(a), 0)) * w
        mid = base + lean * 0.5 + Vector((0, 0, h * 0.55))
        top = base + lean + Vector((0, 0, h))
        v = [bm.verts.new(p) for p in (base - side, base + side, mid + side * 0.7, mid - side * 0.7, top)]
        bm.faces.new((v[0], v[1], v[2], v[3]))
        bm.faces.new((v[3], v[2], v[4]))
    o = obj_from_bm('tuft', bm, (mat,))
    return o


def scatter_grass(target, tuft, density):
    """Geometry nodes: tufts on the target's faces, density from its
    'grass' vertex group."""
    mod = target.modifiers.new('grass', 'NODES')
    ng = bpy.data.node_groups.new('grass', 'GeometryNodeTree')
    ng.interface.new_socket('Geometry', in_out='INPUT', socket_type='NodeSocketGeometry')
    ng.interface.new_socket('Geometry', in_out='OUTPUT', socket_type='NodeSocketGeometry')
    n, L = ng.nodes, ng.links
    gi, go = n.new('NodeGroupInput'), n.new('NodeGroupOutput')
    dist = n.new('GeometryNodeDistributePointsOnFaces')
    dist.inputs['Density'].default_value = density
    attr = n.new('GeometryNodeInputNamedAttribute')
    attr.data_type = 'FLOAT'
    attr.inputs['Name'].default_value = 'grass'
    L.new(attr.outputs['Attribute'], dist.inputs['Density Factor'] if 'Density Factor' in dist.inputs else dist.inputs['Selection'])
    oi = n.new('GeometryNodeObjectInfo')
    oi.inputs['Object'].default_value = tuft
    inst = n.new('GeometryNodeInstanceOnPoints')
    def socket(sockets, name, kind):
        return next(s for s in sockets if s.name == name and s.type == kind)

    rv = n.new('FunctionNodeRandomValue')
    rv.data_type = 'FLOAT_VECTOR'
    socket(rv.inputs, 'Min', 'VECTOR').default_value = (0, 0, 0)
    socket(rv.inputs, 'Max', 'VECTOR').default_value = (0, 0, 6.28)
    sc = n.new('FunctionNodeRandomValue')
    sc.data_type = 'FLOAT'
    socket(sc.inputs, 'Min', 'VALUE').default_value = 0.7
    socket(sc.inputs, 'Max', 'VALUE').default_value = 1.4
    join = n.new('GeometryNodeJoinGeometry')
    L.new(gi.outputs[0], dist.inputs['Mesh'])
    L.new(dist.outputs['Points'], inst.inputs['Points'])
    L.new(oi.outputs['Geometry'], inst.inputs['Instance'])
    L.new(socket(rv.outputs, 'Value', 'VECTOR'), inst.inputs['Rotation'])
    L.new(socket(sc.outputs, 'Value', 'VALUE'), inst.inputs['Scale'])
    L.new(gi.outputs[0], join.inputs[0])
    L.new(inst.outputs['Instances'], join.inputs[0])
    L.new(join.outputs[0], go.inputs[0])
    mod.node_group = ng


# ---------------------------------------------------------------- world, light, render

def setup_render():
    sc = bpy.context.scene
    if ENGINE == 'cycles':
        sc.render.engine = 'CYCLES'
        prefs = bpy.context.preferences.addons['cycles'].preferences
        for kind in ('HIP', 'CUDA', 'OPTIX'):
            try:
                prefs.compute_device_type = kind
                prefs.get_devices()
                want = [d for d in prefs.devices if d.type == kind]
                # on a PC with a built-in graphics chip too, use the big card only
                big = [d for d in want if 'Radeon(TM) Graphics' not in d.name] or want
                if big:
                    for d in prefs.devices:
                        d.use = d in big
                    sc.cycles.device = 'GPU'
                    break
            except TypeError:
                continue
        sc.cycles.samples = 96
        sc.cycles.use_denoising = True
    else:
        sc.render.engine = 'BLENDER_EEVEE' if 'BLENDER_EEVEE' in {e.identifier for e in bpy.types.RenderSettings.bl_rna.properties['engine'].enum_items} else 'BLENDER_EEVEE_NEXT'
        ee = sc.eevee
        for k, v in (('taa_render_samples', 64), ('use_shadows', True), ('use_raytracing', REAL),
                     ('shadow_resolution_scale', 1.0), ('use_volumetric_shadows', True)):
            if hasattr(ee, k):
                setattr(ee, k, v)
        if REAL and hasattr(ee, 'ray_tracing_options'):
            ee.ray_tracing_options.resolution_scale = '2'
        if hasattr(ee, 'fast_gi_method'):
            pass
    sc.render.resolution_x, sc.render.resolution_y = W, H
    sc.render.resolution_percentage = 100
    sc.view_settings.view_transform = 'AgX' if REAL else 'Standard'
    sc.view_settings.exposure = (-0.9 if REAL else -0.3) + (0.5 if TIME == 'sunset' else 0.0)
    try:
        sc.view_settings.look = 'AgX - Medium High Contrast' if REAL else 'None'
    except TypeError:
        pass
    sc.render.image_settings.file_format = 'PNG'
    if not REAL and WHAT == 'assets':  # the scene uses ink_shell
        sc.render.use_freestyle = True
        sc.render.line_thickness_mode = 'ABSOLUTE'
        sc.render.line_thickness = 1.4
        vl = sc.view_layers[0]
        vl.use_freestyle = True
        ls = vl.freestyle_settings.linesets[0] if vl.freestyle_settings.linesets else vl.freestyle_settings.linesets.new('lines')
        ls.select_by_visibility = True
        ls.select_silhouette, ls.select_border, ls.select_crease = True, False, False
        if ls.linestyle is None:
            ls.linestyle = bpy.data.linestyles.new('lines')
        ls.linestyle.color = (0.08, 0.1, 0.14)
        ls.linestyle.alpha = 0.75
        if hasattr(vl.freestyle_settings, 'crease_angle'):
            vl.freestyle_settings.crease_angle = math.radians(120)


def sun_angles():
    return {'day': (math.radians(42), math.radians(150)), 'sunset': (math.radians(6), math.radians(118))}[TIME]


def setup_world():
    sc = bpy.context.scene
    elev, rot = sun_angles()
    w = bpy.data.worlds.new('sky')
    sc.world = w
    w.use_nodes = True
    nt = w.node_tree
    n = nt.nodes
    bg = n['Background']
    if REAL:
        sky = n.new('ShaderNodeTexSky')
        for t in ('MULTIPLE_SCATTERING', 'SINGLE_SCATTERING', 'NISHITA'):
            try:
                sky.sky_type = t
                break
            except TypeError:
                continue
        for k, v in (('sun_elevation', elev), ('sun_rotation', (math.pi / 2 - rot) % (2 * math.pi)), ('sun_disc', True),
                     ('altitude', 300.0), ('air_density', 1.0), ('aerosol_density', 1.6), ('dust_density', 1.6),
                     ('ozone_density', 1.0)):
            if hasattr(sky, k):
                setattr(sky, k, v)
        nt.links.new(sky.outputs['Color'], bg.inputs['Color'])
        bg.inputs['Strength'].default_value = 0.35 if TIME == 'day' else 0.7
    else:
        tc = n.new('ShaderNodeTexCoord')
        sep = n.new('ShaderNodeSeparateXYZ')
        ramp = n.new('ShaderNodeValToRGB')
        nt.links.new(tc.outputs['Generated'], sep.inputs['Vector'])
        nt.links.new(sep.outputs['Z'], ramp.inputs['Fac'])
        e = ramp.color_ramp.elements
        if TIME == 'day':
            e[0].position, e[0].color = 0.0, (0.86, 0.9, 0.95, 1)
            e[1].position, e[1].color = 0.4, (0.32, 0.55, 0.92, 1)
        else:
            e[0].position, e[0].color = 0.0, (1.0, 0.62, 0.38, 1)
            e[1].position, e[1].color = 0.35, (0.36, 0.38, 0.72, 1)
        nt.links.new(ramp.outputs['Color'], bg.inputs['Color'])
        bg.inputs['Strength'].default_value = 1.0
    sun =bpy.data.objects.new('sun', bpy.data.lights.new('sun', 'SUN'))
    sc.collection.objects.link(sun)
    sun.rotation_euler = (math.pi / 2 - elev, 0, rot + math.pi / 2)
    sun.data.angle = math.radians(0.6 if REAL else 2.5)
    if TIME == 'day':
        sun.data.energy = 4.5 if REAL else 3.0
        sun.data.color = (1.0, 0.97, 0.92)
    else:
        sun.data.energy = 3.5 if REAL else 2.6
        sun.data.color = (1.0, 0.62, 0.36)
    if hasattr(sun.data, 'shadow_maximum_resolution'):
        # a low sun casts long shadows over kilometres of land: coarser shadow
        # pages keep one frame's work short enough for the graphics driver
        sun.data.shadow_maximum_resolution = 0.01 if TIME == 'day' else 0.06


def haze():
    """Aerial haze, worked into every material: the farther a surface is from
    the camera, the more it takes the colour of the sky near the horizon.
    (A haze volume broke Eevee's renders on SimRig, and a volume on the world
    itself swallows the sun and sky, which are infinitely far.)"""
    if REAL:
        colour, strength = ((0.72, 0.8, 0.95), 2.2) if TIME == 'day' else ((1.0, 0.66, 0.45), 1.4)
        per_m = 0.00045 if TIME == 'day' else 0.0007
    else:
        colour, strength = ((0.86, 0.9, 0.95), 1.0) if TIME == 'day' else ((1.0, 0.62, 0.38), 1.0)
        per_m = 0.0009 if TIME == 'day' else 0.0012
    for m in bpy.data.materials:
        nt = m.node_tree
        if nt is None:
            continue
        out = next((n for n in nt.nodes if n.type == 'OUTPUT_MATERIAL'), None)
        if out is None or not out.inputs['Surface'].links:
            continue
        src = out.inputs['Surface'].links[0].from_socket
        cam = nt.nodes.new('ShaderNodeCameraData')
        k = nt.nodes.new('ShaderNodeMath')
        k.operation = 'MULTIPLY'
        k.inputs[1].default_value = -per_m
        nt.links.new(cam.outputs['View Distance'], k.inputs[0])
        e = nt.nodes.new('ShaderNodeMath')
        e.operation = 'EXPONENT'
        nt.links.new(k.outputs[0], e.inputs[0])
        f = nt.nodes.new('ShaderNodeMath')
        f.operation = 'SUBTRACT'
        f.inputs[0].default_value = 1.0
        nt.links.new(e.outputs[0], f.inputs[1])
        em = nt.nodes.new('ShaderNodeEmission')
        em.inputs['Color'].default_value = (*colour, 1)
        em.inputs['Strength'].default_value = strength
        fac = f.outputs[0]
        cut = next((n.inputs['Alpha'].links[0].from_socket for n in nt.nodes
                    if n.type == 'BSDF_PRINCIPLED' and n.inputs['Alpha'].links), None)
        if cut is not None:
            # leaf cards: no haze where the card is see-through
            ma = nt.nodes.new('ShaderNodeMath')
            ma.operation = 'MULTIPLY'
            nt.links.new(fac, ma.inputs[0])
            nt.links.new(cut, ma.inputs[1])
            fac = ma.outputs[0]
        mix = nt.nodes.new('ShaderNodeMixShader')
        nt.links.new(fac, mix.inputs['Fac'])
        nt.links.new(src, mix.inputs[1])
        nt.links.new(em.outputs['Emission'], mix.inputs[2])
        nt.links.new(mix.outputs['Shader'], out.inputs['Surface'])


# ---------------------------------------------------------------- materials for this style

def style_materials():
    pal = {}
    if REAL:
        pal['grass'] = material('ground', None, rough=0.95, tile=3.0, bump=0.5, macro=True)
        pal['asphalt'] = material('asphalt', (0.3, 0.3, 0.31), rough=0.85, tile=4.0, bump=0.3, macro=True)
        pal['rock'] = material('rock', (0.72, 0.68, 0.6), rough=0.9, tile=1.2, bump=0.8)
        pal['bark'] = material('bark', (0.62, 0.52, 0.42), rough=0.9, tile=1.0, bump=1.0)
        pal['tuft'] = flat('tuft', (0.11, 0.2, 0.05), rough=0.7)
        pal['paint'] = flat('paint', (0.85, 0.85, 0.8), rough=0.5)
        pal['hills'] = material('ground', (0.75, 0.82, 0.7), rough=0.95, tile=40.0, bump=0)
    else:
        pal['grass'] = material('ground', None, rough=1, tile=3.0, bump=0, macro=True)
        pal['asphalt'] = material('asphalt', (0.65, 0.65, 0.7), rough=1, tile=4.0, bump=0)
        pal['rock'] = material('rock', (0.85, 0.8, 0.72), rough=1, tile=1.2, bump=0)
        pal['bark'] = material('bark', None, rough=1, tile=1.0, bump=0)
        pal['tuft'] = flat('tuft', (0.2, 0.45, 0.1))
        pal['paint'] = flat('paint', (0.95, 0.93, 0.85))
        pal['hills'] = material('ground', (0.8, 0.9, 0.75), rough=1, tile=40.0, bump=0)
    pal['leaves'] = leaf_material()
    return pal


# ---------------------------------------------------------------- the scene

def build_land(pal):
    # near land: 900 m x 1300 m at 3 m; far land: 6 km at 40 m, dropped where the near land is
    def grid(name, x0, x1, y0, y1, step, mat, hole=None):
        bm = bmesh.new()
        nx, ny = int((x1 - x0) / step) + 1, int((y1 - y0) / step) + 1
        vs = [[bm.verts.new((x0 + i * step, y0 + j * step, ground(x0 + i * step, y0 + j * step))) for i in range(nx)] for j in range(ny)]
        for j in range(ny - 1):
            for i in range(nx - 1):
                q = (vs[j][i], vs[j][i + 1], vs[j + 1][i + 1], vs[j + 1][i])
                if hole and all(hole(v.co.x, v.co.y) for v in q):
                    continue
                f = bm.faces.new(q)
                f.smooth = True
        return obj_from_bm(name, bm, (mat,))

    near = grid('land-near', -450, 450, -200, 1100, 3.0, pal['grass'])
    far = grid('land-far', -3000, 3000, -1500, 4500, 40.0, pal['hills'],
         hole=lambda x, y: -440 < x < 440 and -190 < y < 1090)
    far.visible_shadow = False
    # grass where the camera can see it: near the road ahead, not on it
    vg = near.vertex_groups.new(name='grass')
    for v in near.data.vertices:
        x, y = v.co.x, v.co.y
        d = abs(x - road_x(y))
        if -110 < y < 170 and 4.2 < d < 60:
            # thins out towards every edge of the patch, so no edge shows
            def ramp(a, b, t):
                return max(0.0, min(1.0, (t - a) / (b - a)))
            w = ramp(-110, -60, y) * (1 - ramp(110, 170, y)) * (1 - ramp(30, 60, d))
            vg.add([v.index], w * max(0.25, 1 - max(0.0, y) / 220), 'REPLACE')
    return near


def build_road(pal):
    bm = bmesh.new()
    paint = bmesh.new()
    prev = None
    for k in range(-100, 551):
        y = k * 2.0
        x = road_x(y)
        dx = (road_x(y + 0.5) - road_x(y - 0.5))
        n = Vector((1, -dx, 0)).normalized()
        c = Vector((x, y, road_z(y) + 0.02))
        row = [bm.verts.new(c + n * o + Vector((0, 0, -0.08 * abs(o) / 3.5))) for o in (-3.6, -1.2, 1.2, 3.6)]
        if prev:
            for i in range(3):
                bm.faces.new((prev[i], prev[i + 1], row[i + 1], row[i]))
        prev = row
        if k % 6 < 3:
            q = [paint.verts.new(c + n * o + Vector((0, 0, 0.012)) + Vector((0, 2.0 * t, 0))) for o, t in ((-0.06, 0), (0.06, 0), (0.06, 1), (-0.06, 1))]
            paint.faces.new(q)
    obj_from_bm('road', bm, (pal['asphalt'],))
    obj_from_bm('lines', paint, (pal['paint'],))


def place_instances(src, where):
    for i, (loc, rz, s) in enumerate(where):
        o = bpy.data.objects.new(f'{src.name}.{i}', src.data)
        o.location, o.rotation_euler, o.scale = loc, (0, 0, rz), (s, s, s)
        # far off, shadows are lost in the haze: only things near the road
        # cast them (a low sun over everything was too much for one frame)
        o.visible_shadow = math.hypot(loc.x - road_x(0.0), loc.y - 60.0) < 320
        bpy.context.scene.collection.objects.link(o)


def ink_shell(o, width):
    """Outline the way a game does: a slightly bigger copy of the mesh, turned
    inside out and drawn dark on its back faces only, so it shows just round
    the edges. Baked into the mesh, so every copy placed shares it. (Blender's
    own outline pass, Freestyle, ran out of memory on the whole scene.)"""
    ink = bpy.data.materials.get('ink')
    if ink is None:
        ink = bpy.data.materials.new('ink')
        ink.use_nodes = True
        nt = ink.node_tree
        nt.nodes.remove(nt.nodes['Principled BSDF'])
        em = nt.nodes.new('ShaderNodeEmission')
        em.inputs['Color'].default_value = (0.03, 0.04, 0.06, 1)
        nt.links.new(em.outputs[0], nt.nodes['Material Output'].inputs['Surface'])
        ink.use_backface_culling = True
    n = len(o.data.materials)
    for _ in range(n):
        o.data.materials.append(ink)
    m = o.modifiers.new('ink', 'SOLIDIFY')
    m.thickness, m.offset = width, 1.0
    m.use_flip_normals = True
    m.material_offset = n
    dg = bpy.context.evaluated_depsgraph_get()
    me = bpy.data.meshes.new_from_object(o.evaluated_get(dg))
    o.modifiers.remove(m)
    o.data = me


def build_scene():
    pal = style_materials()
    near = build_land(pal)
    build_road(pal)
    tuft = grass_tuft(pal['tuft'])
    tuft.hide_render = tuft.hide_viewport = True
    if 'grass' not in SKIP:
        scatter_grass(near, tuft, 22.0 if REAL else 9.0)
    rnd = random.Random(11)
    trees = [tree(s, 0, pal['bark'], pal['leaves']) for s in (1, 2, 3)]
    for t in trees:
        t.hide_render = True
        if not REAL:
            ink_shell(t, 0.09)
    spots = {0: [], 1: [], 2: []}
    for _ in range(4500):
        x, y = rnd.uniform(-440, 440), rnd.uniform(-150, 1080)
        d = abs(x - road_x(y))
        if d < 9:
            continue
        clump = noise.noise(Vector((x / 90, y / 90, 2.2)))
        if clump < 0.15 and rnd.random() > 0.04:
            continue
        spots[rnd.randint(0, 2)].append((Vector((x, y, ground(x, y) - 0.2)), rnd.uniform(0, 6.28), rnd.uniform(0.8, 1.3)))
    for k, t in enumerate(trees):
        place_instances(t, spots[k])
    w = wall(5, 4.0, 0, pal['rock'])
    w.hide_render = True
    if not REAL:
        ink_shell(w, 0.03)
    runs = []
    for side in (-1, 1):
        y = -40.0
        while y < 420:
            x0, x1 = road_x(y) + side * 5.2, road_x(y + 3.9) + side * 5.2
            ang = math.atan2(3.9, x1 - x0)
            runs.append((Vector((x0, y, ground(x0, y) - 0.1)), ang, 1.0))
            y += 3.9
    place_instances(w, runs)
    return near


def camera():
    sc = bpy.context.scene
    cam = bpy.data.objects.new('cam', bpy.data.cameras.new('cam'))
    sc.collection.objects.link(cam)
    sc.camera = cam
    if VIEW == 'wide':
        # over the road, high enough to see the fields, walls and hills
        y = -70.0
        pos = Vector((road_x(y), y, road_z(y) + 26))
        look = Vector((road_x(230), 230, road_z(230) + 2))
        cam.data.lens = 24
    else:
        y = 0.0
        pos = Vector((road_x(y) + 1.6, y, road_z(y) + 1.55))
        look = Vector((road_x(45) + 1.4, 45, road_z(45) + 0.9))
        cam.data.lens = 22
    cam.location = pos
    cam.rotation_euler = (look - pos).to_track_quat('-Z', 'Y').to_euler()
    cam.data.clip_end = 8000


def look_at_assets():
    """Assets row: three trees and a wall, from a few metres off."""
    sc = bpy.context.scene
    pal = style_materials()
    bm = bmesh.new()
    bmesh.ops.create_grid(bm, x_segments=1, y_segments=1, size=60)
    obj_from_bm('floor', bm, (pal['grass'],))
    counts = {}
    xs = (-9.0, 0.0, 9.0)
    for s, x in zip((1, 2, 3), xs):
        t0 = tree(s, 0, pal['bark'], pal['leaves'])
        t1 = tree(s, 1, pal['bark'], pal['leaves'])
        card = tree_card(t0, f'tree{s}-card-{STYLE}')
        counts[f'tree{s}'] = {'lod0': triangles(t0), 'lod1': triangles(t1), 'card': triangles(card)}
        for o in (t0, t1, card):
            export(o, f'tree{s}-{o.name.split("-")[-1] if o is not card else "card"}-{STYLE}')
        t0.location.x = x
        t1.hide_render = card.hide_render = True
        t1.location.x = card.location.x = 200
    ws = [wall(5, 4.0, lod, pal['rock']) for lod in (0, 1, 2)]
    counts['wall-4m'] = {f'lod{i}': triangles(o) for i, o in enumerate(ws)}
    for i, o in enumerate(ws):
        export(o, f'wall-lod{i}-{STYLE}')
        o.location = (-6 + i * 4.6, -9, 0)
    tuft = grass_tuft(pal['tuft'])
    counts['grass-tuft'] = triangles(tuft)
    tuft.location = (8, -9, 0)
    with open(os.path.join(OUT, f'assets-{STYLE}.json'), 'w') as f:
        json.dump(counts, f, indent=1)
    cam = bpy.data.objects.new('cam', bpy.data.cameras.new('cam'))
    sc.collection.objects.link(cam)
    sc.camera = cam
    cam.location = (0, -30, 5.5)
    cam.rotation_euler = (Vector((0, 0, 3.4)) - cam.location).to_track_quat('-Z', 'Y').to_euler()
    cam.data.lens = 30
    print('COUNTS', json.dumps(counts))


def export(o, name):
    for x in bpy.context.scene.objects:
        x.select_set(False)
    o.select_set(True)
    bpy.context.view_layer.objects.active = o
    bpy.ops.export_scene.gltf(filepath=os.path.join(OUT, 'glb', name + '.glb'), use_selection=True,
                              export_format='GLB', export_apply=True)


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    os.makedirs(os.path.join(OUT, 'glb'), exist_ok=True)
    setup_render()
    setup_world()
    if WHAT == 'assets':
        look_at_assets()
        name = f'assets-{STYLE}'
    else:
        build_scene()
        if 'haze' not in SKIP:
            haze()
        camera()
        name = f'scene-{VIEW}-{STYLE}-{TIME}'
    sc = bpy.context.scene
    sc.render.filepath = os.path.join(OUT, name + '.png')
    bpy.ops.render.render(write_still=True)
    print('WROTE', sc.render.filepath)


if __name__ == '__main__':  # kits.py imports this file for its helpers
    main()
