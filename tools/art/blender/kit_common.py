"""Shared pieces for the biome kits (town.py, jungle.py, run by kits.py).

Materials sit on each mesh's own UVs, so the exported .glb models carry
their textures. Mesh builders write UVs in metres; `Mesh.finish` divides
them by the material's tile size (metres per repeat). Leaf and card
materials use 0..1 UVs (tile 1).
"""

import json
import math
import os

import bpy
import bmesh
from mathutils import Vector, noise

import lookdev as L

Z = Vector((0, 0, 1))


# ---------------------------------------------------------------- materials

def tex(name, kind='albedo'):
    p = os.path.join(L.TEX, f'{name}-real-{kind}.png')
    return p if L.TEX and os.path.exists(p) else None


MATS = {}


def mat(key, texname=None, colour=None, tile=1.0, rough=0.8, normal=0.6, alpha=False,
        two_sided=False, metal=0.0, leaf=False, fallback=None):
    """A near-real material. `colour` multiplies the texture (or is the plain
    colour when there is no texture). Alpha is cut at 0.5, so the model
    exports as a cut-out (glTF MASK). `leaf` marks leaves, which get light
    through them from behind in renders (see glow_leaves)."""
    if key in MATS:
        return MATS[key]
    m = bpy.data.materials.new(key)
    m.use_nodes = True
    nt = m.node_tree
    n = nt.nodes
    bsdf = n['Principled BSDF']
    bsdf.inputs['Roughness'].default_value = rough
    bsdf.inputs['Metallic'].default_value = metal
    m['tile'] = tile
    m['leaf'] = leaf
    alb = tex(texname) if texname else None
    if alb:
        t = n.new('ShaderNodeTexImage')
        t.image = L.image(alb)
        col = t.outputs['Color']
        if colour is not None:
            mix = n.new('ShaderNodeMix')
            mix.data_type = 'RGBA'
            mix.blend_type = 'MULTIPLY'
            mix.inputs['Factor'].default_value = 1.0
            nt.links.new(col, mix.inputs['A'])
            mix.inputs['B'].default_value = (*colour, 1)
            col = mix.outputs['Result']
        nt.links.new(col, bsdf.inputs['Base Color'])
        if alpha:
            cut = n.new('ShaderNodeMath')
            cut.operation = 'GREATER_THAN'
            cut.inputs[1].default_value = 0.5
            nt.links.new(t.outputs['Alpha'], cut.inputs[0])
            nt.links.new(cut.outputs[0], bsdf.inputs['Alpha'])
        nrm = tex(texname, 'normal')
        if nrm and normal > 0:
            tn = n.new('ShaderNodeTexImage')
            tn.image = L.image(nrm, colour=False)
            nm = n.new('ShaderNodeNormalMap')
            nm.inputs['Strength'].default_value = normal
            nt.links.new(tn.outputs['Color'], nm.inputs['Color'])
            nt.links.new(nm.outputs['Normal'], bsdf.inputs['Normal'])
    else:
        bsdf.inputs['Base Color'].default_value = (*(fallback or colour or (0.5, 0.5, 0.5)), 1)
    m.surface_render_method = 'DITHERED'
    m.use_backface_culling = not two_sided
    MATS[key] = m
    return m


def paint(key, colour, rough=0.55, metal=0.0, two_sided=False):
    return mat(key, None, colour, rough=rough, metal=metal, two_sided=two_sided)


def glass():
    return mat('glass', None, (0.015, 0.02, 0.025), rough=0.04)


def emissive(key, colour, strength=1.0):
    m = bpy.data.materials.get(key)
    if m:
        return m
    m = bpy.data.materials.new(key)
    m.use_nodes = True
    nt = m.node_tree
    nt.nodes.remove(nt.nodes['Principled BSDF'])
    em = nt.nodes.new('ShaderNodeEmission')
    em.inputs['Color'].default_value = (*colour, 1)
    em.inputs['Strength'].default_value = strength
    nt.links.new(em.outputs[0], nt.nodes['Material Output'].inputs['Surface'])
    return m


def glow_leaves(amount=0.4):
    """Renders only (after export): leaves let some light through, so they
    glow when the low sun is behind them. Cut-out stays cut out."""
    for m in bpy.data.materials:
        if not m.get('leaf') or m.get('glowing'):
            continue
        nt = m.node_tree
        n = nt.nodes
        out = n['Material Output']
        bsdf = n['Principled BSDF']
        tr = n.new('ShaderNodeBsdfTranslucent')
        col = bsdf.inputs['Base Color']
        if col.links:
            warm = n.new('ShaderNodeMix')
            warm.data_type = 'RGBA'
            warm.blend_type = 'MULTIPLY'
            warm.inputs['Factor'].default_value = 1.0
            nt.links.new(col.links[0].from_socket, warm.inputs['A'])
            warm.inputs['B'].default_value = (1.0, 1.0, 0.55, 1)
            nt.links.new(warm.outputs['Result'], tr.inputs['Color'])
        else:
            tr.inputs['Color'].default_value = col.default_value
        mix = n.new('ShaderNodeMixShader')
        mix.inputs['Fac'].default_value = amount
        nt.links.new(bsdf.outputs['BSDF'], mix.inputs[1])
        nt.links.new(tr.outputs['BSDF'], mix.inputs[2])
        shader = mix.outputs['Shader']
        if bsdf.inputs['Alpha'].links:
            clear = n.new('ShaderNodeBsdfTransparent')
            cut = n.new('ShaderNodeMixShader')
            nt.links.new(bsdf.inputs['Alpha'].links[0].from_socket, cut.inputs['Fac'])
            nt.links.new(clear.outputs['BSDF'], cut.inputs[1])
            nt.links.new(shader, cut.inputs[2])
            shader = cut.outputs['Shader']
        nt.links.new(shader, out.inputs['Surface'])
        m['glowing'] = True


# ---------------------------------------------------------------- mesh builder

def noise_at(x, y, z):
    return noise.noise(Vector((x, y, z)))


def newell(pts):
    nrm = Vector()
    for i, p in enumerate(pts):
        q = pts[(i + 1) % len(pts)]
        nrm += Vector(((p.y - q.y) * (p.z + q.z), (p.z - q.z) * (p.x + q.x), (p.x - q.x) * (p.y + q.y)))
    return nrm


def plane_axes(pts):
    """Horizontal and up-the-face directions for a face (for its UVs): along
    a wall and up it; along a roof's eave and up its slope; x and y on the
    flat."""
    nrm = newell(pts)
    if nrm.length < 1e-9 or abs(nrm.normalized().z) > 0.985:
        return Vector((1, 0, 0)), Vector((0, 1, 0))
    nrm.normalize()
    h = Z.cross(nrm).normalized()
    return h, nrm.cross(h).normalized()


class Mesh:
    def __init__(self, name):
        self.name = name
        self.bm = bmesh.new()
        self.uv = self.bm.loops.layers.uv.new('UVMap')
        self.mats = []

    def mi(self, material):
        if material not in self.mats:
            self.mats.append(material)
        return self.mats.index(material)

    def face(self, pts, material, uvs=None, smooth=False, origin=None, out_from=None):
        """One face from points. Without uvs, a planar projection in metres
        (offset by `origin`, a (u, v) pair, to continue a pattern). With
        out_from, turned to face away from that point."""
        pts = [Vector(p) for p in pts]
        if out_from is not None:
            c = sum(pts, Vector()) / len(pts)
            if newell(pts).dot(c - Vector(out_from)) < 0:
                pts.reverse()
                if uvs is not None:
                    uvs = list(reversed(uvs))
        if uvs is None:
            h, v = plane_axes(pts)
            o = origin or (0.0, 0.0)
            uvs = [(p.dot(h) + o[0], p.dot(v) + o[1]) for p in pts]
        f = self.bm.faces.new([self.bm.verts.new(p) for p in pts])
        f.material_index = self.mi(material)
        f.smooth = smooth
        for loop, t in zip(f.loops, uvs):
            loop[self.uv].uv = t
        return f

    def quad_strip(self, rows, material, uvs, smooth=True):
        """Faces between rows of points that share vertices (a smooth sheet).
        rows: list of lists of Vector; uvs: matching list of lists of (u, v)."""
        vs = [[self.bm.verts.new(p) for p in r] for r in rows]
        mi = self.mi(material)
        for i in range(len(rows) - 1):
            for j in range(len(rows[i]) - 1):
                f = self.bm.faces.new((vs[i][j], vs[i][j + 1], vs[i + 1][j + 1], vs[i + 1][j]))
                f.material_index = mi
                f.smooth = smooth
                for loop, (a, b) in zip(f.loops, ((i, j), (i, j + 1), (i + 1, j + 1), (i + 1, j))):
                    loop[self.uv].uv = uvs[a][b]
        return vs

    def box(self, c, size, material, rot=0.0, top=True, bottom=False, sides=True):
        """An axis box (turned by rot about z) centred on c."""
        c = Vector(c)
        sx, sy, sz = (s / 2 for s in size)
        ca, sa = math.cos(rot), math.sin(rot)

        def p(x, y, z):
            return c + Vector((x * ca - y * sa, x * sa + y * ca, z))
        corners = [p(-sx, -sy, -sz), p(sx, -sy, -sz), p(sx, sy, -sz), p(-sx, sy, -sz),
                   p(-sx, -sy, sz), p(sx, -sy, sz), p(sx, sy, sz), p(-sx, sy, sz)]
        faces = []
        if sides:
            faces += [(0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)]
        if top:
            faces.append((4, 5, 6, 7))
        if bottom:
            faces.append((3, 2, 1, 0))
        for f in faces:
            self.face([corners[i] for i in f], material)

    def prism(self, poly, z0, z1, material, top=True):
        """Upright prism over a counter-clockwise polygon (x, y)."""
        s = 0.0
        for i, a in enumerate(poly):
            b = poly[(i + 1) % len(poly)]
            ln = (Vector(b) - Vector(a)).length
            self.face([(a[0], a[1], z0), (b[0], b[1], z0), (b[0], b[1], z1), (a[0], a[1], z1)], material,
                      uvs=[(s, z0), (s + ln, z0), (s + ln, z1), (s, z1)])
            s += ln
        if top:
            self.face([(p[0], p[1], z1) for p in poly], material)

    def tube(self, path, radii, sides, material, cap=False, smooth=True, squash=1.0):
        """A tube along a path, frames carried along it (no twist). UVs in
        metres along, and round it a whole number of texture repeats."""
        n = len(path)
        path = [Vector(p) for p in path]
        tang = [(path[min(i + 1, n - 1)] - path[max(i - 1, 0)]).normalized() for i in range(n)]
        side = tang[0].orthogonal().normalized()
        tile = material.get('tile', 1.0)
        rings, along = [], 0.0
        for i in range(n):
            if i:
                side = (side - tang[i] * side.dot(tang[i])).normalized()
                along += (path[i] - path[i - 1]).length
            up = tang[i].cross(side)
            rings.append([path[i] + (side * math.cos(2 * math.pi * k / sides) * squash
                                     + up * math.sin(2 * math.pi * k / sides)) * radii[i] for k in range(sides + 1)])
        rings_uv = []
        along = 0.0
        for i in range(n):
            if i:
                along += (path[i] - path[i - 1]).length
            circ = max(1, round(2 * math.pi * radii[i] / tile)) * tile
            rings_uv.append([(circ * k / sides, along) for k in range(sides + 1)])
        vs = self.quad_strip(rings, material, rings_uv, smooth=smooth)
        # the seam column sits on the first column: weld it (UVs stay apart)
        bmesh.ops.weld_verts(self.bm, targetmap={r[-1]: r[0] for r in vs})
        if cap:
            self.face(rings[-1][:-1], material)

    def ribbon(self, spine, widths, material, hint=Z, fold=0.0, v0=0.0, v1=1.0, smooth=True):
        """A leaf strip along a spine: three points across (edge, middle,
        edge) so it can fold along its middle (fold > 0 lifts the edges along
        `hint`). UVs 0..1 across, v0..v1 along: for leaf pictures."""
        n = len(spine)
        spine = [Vector(p) for p in spine]
        rows, uvs = [], []
        for i in range(n):
            t = (spine[min(i + 1, n - 1)] - spine[max(i - 1, 0)]).normalized()
            s = t.cross(hint)
            if s.length < 1e-4:
                s = t.orthogonal()
            s.normalize()
            up = s.cross(t).normalized()
            w = widths[i]
            lift = up * fold * w
            rows.append([spine[i] - s * w / 2 + lift, spine[i], spine[i] + s * w / 2 + lift])
            v = v0 + (v1 - v0) * i / (n - 1)
            uvs.append([(0.0, v), (0.5, v), (1.0, v)])
        return self.quad_strip(rows, material, uvs, smooth=smooth)

    def card(self, c, w, h, material, yaw=0.0, tilt=0.0, bend=0.0, uv=(0, 0, 1, 1)):
        """A leaf card standing up from c (its bottom middle), turned by yaw,
        leaning by tilt, curled by bend (two rows, so it can cup)."""
        c = Vector(c)
        rot = _rot(yaw, tilt)
        rows, uvs = [], []
        for k in range(3):
            t = k / 2
            z = h * t
            curl = bend * h * (t - 0.5) ** 2
            rows.append([c + rot @ Vector((x * w / 2, curl, z)) for x in (-1, 0, 1)])
            uvs.append([(uv[0] + (uv[2] - uv[0]) * a, uv[1] + (uv[3] - uv[1]) * t) for a in (0, 0.5, 1)])
        return self.quad_strip(rows, material, uvs)

    def blob(self, c, r, material, subdiv=1, scale=(1, 1, 1)):
        """A small round thing (fruit, berries): an icosphere."""
        ret = bmesh.ops.create_icosphere(self.bm, subdivisions=subdiv, radius=1.0)
        mi = self.mi(material)
        c = Vector(c)
        for v in ret['verts']:
            v.co = c + Vector((v.co.x * r * scale[0], v.co.y * r * scale[1], v.co.z * r * scale[2]))
        for f in {f for v in ret['verts'] for f in v.link_faces}:
            f.material_index = mi
            f.smooth = True

    def finish(self, weld=False):
        for f in self.bm.faces:
            t = self.mats[f.material_index].get('tile', 1.0)
            if t != 1.0:
                for loop in f.loops:
                    loop[self.uv].uv = loop[self.uv].uv / t
        if weld:
            bmesh.ops.remove_doubles(self.bm, verts=self.bm.verts, dist=1e-4)
        return L.obj_from_bm(self.name, self.bm, self.mats)


def _rot(yaw, tilt):
    from mathutils import Matrix
    return Matrix.Rotation(yaw, 3, 'Z') @ Matrix.Rotation(tilt, 3, 'X')


# ---------------------------------------------------------------- far cards

def studio_world():
    w = bpy.data.worlds.get('studio')
    if w is None:
        w = bpy.data.worlds.new('studio')
        w.use_nodes = True
        bg = w.node_tree.nodes['Background']
        bg.inputs['Color'].default_value = (1, 1, 1, 1)
        bg.inputs['Strength'].default_value = 1.0
    return w


def far_card(srcs, name, res=512):
    """The far level of detail: two crossed quads, one with a picture of the
    piece from the front, one from the side. Pictures are taken under even
    white light with no tone curve, so they hold the colours (and the
    shading of the piece's own nooks), and the game lights them again."""
    sc = bpy.context.scene
    keep = (sc.camera, sc.render.resolution_x, sc.render.resolution_y, sc.render.film_transparent,
            sc.render.filepath, sc.world, sc.view_settings.view_transform, sc.view_settings.look,
            sc.view_settings.exposure)
    srcs = srcs if isinstance(srcs, (list, tuple)) else [srcs]
    hidden = [o for o in sc.objects if o not in srcs and not o.hide_render]
    for o in hidden:
        o.hide_render = True
    bb = [s.matrix_world @ Vector(c) for s in srcs for c in s.bound_box]
    lo = Vector((min(v.x for v in bb), min(v.y for v in bb), min(v.z for v in bb)))
    hi = Vector((max(v.x for v in bb), max(v.y for v in bb), max(v.z for v in bb)))
    c = (lo + hi) / 2
    size = max(hi.z - lo.z, hi.x - lo.x, hi.y - lo.y) * 1.04
    sc.world = studio_world()
    sc.view_settings.view_transform = 'Standard'
    sc.view_settings.look = 'None'
    sc.view_settings.exposure = 0.0
    sc.render.resolution_x = sc.render.resolution_y = res
    sc.render.film_transparent = True
    cam = bpy.data.objects.new('cardcam', bpy.data.cameras.new('cardcam'))
    sc.collection.objects.link(cam)
    cam.data.type = 'ORTHO'
    cam.data.ortho_scale = size
    sc.camera = cam
    mats = []
    for view, pos, rot in (('front', (c.x, c.y - 80, c.z), (math.pi / 2, 0, 0)),
                           ('side', (c.x + 80, c.y, c.z), (math.pi / 2, 0, math.pi / 2))):
        cam.location = pos
        cam.rotation_euler = rot
        path = os.path.join(L.OUT, 'cards', f'{name}-{view}.png')
        sc.render.filepath = path
        bpy.ops.render.render(write_still=True)
        m = bpy.data.materials.new(f'{name}-{view}')
        m.use_nodes = True
        nt = m.node_tree
        bsdf = nt.nodes['Principled BSDF']
        t = nt.nodes.new('ShaderNodeTexImage')
        t.image = bpy.data.images.load(path)
        nt.links.new(t.outputs['Color'], bsdf.inputs['Base Color'])
        cut = nt.nodes.new('ShaderNodeMath')
        cut.operation = 'GREATER_THAN'
        cut.inputs[1].default_value = 0.5
        nt.links.new(t.outputs['Alpha'], cut.inputs[0])
        nt.links.new(cut.outputs[0], bsdf.inputs['Alpha'])
        bsdf.inputs['Roughness'].default_value = 0.9
        m.surface_render_method = 'DITHERED'
        m.use_backface_culling = False
        mats.append(m)
    for o in hidden:
        o.hide_render = False
    (sc.camera, sc.render.resolution_x, sc.render.resolution_y, sc.render.film_transparent,
     sc.render.filepath, sc.world, sc.view_settings.view_transform, sc.view_settings.look,
     sc.view_settings.exposure) = keep
    bpy.data.objects.remove(cam)
    # quads through the piece's middle, placed where the piece is
    o = srcs[0].location
    m = Mesh(name)
    h = size / 2
    cx, cy, cz = c.x - o.x, c.y - o.y, c.z - o.z
    m.face([(cx - h, cy, cz - h), (cx + h, cy, cz - h), (cx + h, cy, cz + h), (cx - h, cy, cz + h)], mats[0],
           uvs=[(0, 0), (1, 0), (1, 1), (0, 1)])
    m.face([(cx, cy - h, cz - h), (cx, cy + h, cz - h), (cx, cy + h, cz + h), (cx, cy - h, cz + h)], mats[1],
           uvs=[(0, 0), (1, 0), (1, 1), (0, 1)])
    card = m.finish()
    card.location = o.copy()
    return card


# ---------------------------------------------------------------- export and counts

def export(objs, name):
    for x in bpy.context.scene.objects:
        x.select_set(False)
    for o in objs:
        o.select_set(True)
    bpy.context.view_layer.objects.active = objs[0]
    bpy.ops.export_scene.gltf(filepath=os.path.join(L.OUT, 'glb', name + '.glb'), use_selection=True,
                              export_format='GLB', export_apply=True)


def tris(objs):
    return sum(L.triangles(o) for o in objs)


def save_counts(counts, name):
    with open(os.path.join(L.OUT, name + '.json'), 'w') as f:
        json.dump(counts, f, indent=1)
    print('COUNTS', name, json.dumps(counts))


def label(text, at, size=0.6, rot_z=0.0, colour=(1, 1, 1)):
    cu = bpy.data.curves.new('label', 'FONT')
    cu.body = text
    cu.size = size
    cu.align_x = 'CENTER'
    o = bpy.data.objects.new('label:' + text, cu)
    o.location = at
    o.rotation_euler = (math.pi / 2, 0, rot_z)
    o.data.materials.append(emissive('label', colour, 2.0))
    bpy.context.scene.collection.objects.link(o)
    return o


def hide(objs, flag=True):
    for o in objs:
        o.hide_render = flag
        o.hide_viewport = flag
