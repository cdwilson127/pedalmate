"""Shared pieces for the biome kits (town.py, jungle.py, run by kits.py).

Materials sit on each mesh's own UVs, so the exported .glb models carry
their textures (as shared files in <out>/textures, referenced by relative
URI). Mesh builders write UVs in metres; `Mesh.finish` divides
them by the material's tile size (metres per repeat). Leaf and card
materials use 0..1 UVs (tile 1).

Export (see export_piece): one .glb per piece in <out>/<kit>/glb with its
sidecar .json, nodes <name>-lod0, -lod1, -lod2 and -card; textures shared
in <out>/<kit>/textures; glTF metallic-roughness with albedo (sRGB), normal (+Y)
and one ORM image (occlusion, roughness, metallic); paint colours as
baseColorFactor; foliage carries wind data in COLOR_0 (see Mesh.finish) and
KHR_materials_diffuse_transmission.
"""

import json
import math
import os
import struct

import bpy
import bmesh
from mathutils import Vector, noise

import lookdev as L
import shared_textures as S

Z = Vector((0, 0, 1))


# ---------------------------------------------------------------- materials

def tex(name, kind='albedo'):
    p = os.path.join(L.TEX, f'{name}-real-{kind}.png')
    return p if L.TEX and os.path.exists(p) else None


MATS = {}


def gltf_output():
    """The node group the glTF exporter reads occlusion from."""
    g = bpy.data.node_groups.get('glTF Material Output')
    if g is None:
        g = bpy.data.node_groups.new('glTF Material Output', 'ShaderNodeTree')
        g.interface.new_socket('Occlusion', in_out='INPUT', socket_type='NodeSocketFloat')
    return g


def mat(key, texname=None, colour=None, tile=1.0, rough=0.8, normal=0.6, alpha=False,
        two_sided=False, metal=0.0, leaf=False, fallback=None, flutter='mid'):
    """A near-real material. `colour` multiplies the texture (exported as
    baseColorFactor), or is the plain colour when there is no texture. With
    the texture's ORM map, roughness and occlusion come from it and `rough`
    is not used; its blue (the texture's metal) is multiplied by `metal`.
    Alpha is cut at 0.5, so the model exports as a cut-out (glTF MASK).
    `leaf` marks leaves: light comes through them from behind (glow_leaves
    in renders, KHR_materials_diffuse_transmission in the .glb), and they
    flutter in the wind from their stem ('mid', the picture's middle and
    bottom) or their top ('hang'); 'none' for far cards."""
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
    m['flutter'] = flutter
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
        orm = tex(texname, 'orm')
        if orm:
            to = n.new('ShaderNodeTexImage')
            to.image = L.image(orm, colour=False)
            sep = n.new('ShaderNodeSeparateColor')
            nt.links.new(to.outputs['Color'], sep.inputs[0])
            nt.links.new(sep.outputs['Green'], bsdf.inputs['Roughness'])
            mul = n.new('ShaderNodeMath')
            mul.operation = 'MULTIPLY'
            mul.inputs[1].default_value = metal
            nt.links.new(sep.outputs['Blue'], mul.inputs[0])
            nt.links.new(mul.outputs[0], bsdf.inputs['Metallic'])
            occ = n.new('ShaderNodeGroup')
            occ.node_tree = gltf_output()
            nt.links.new(sep.outputs['Red'], occ.inputs['Occlusion'])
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
        self.part = 0  # see new_part
        self._part_layer = self.bm.faces.layers.int.new('part')
        self._parted = 0

    def new_part(self):
        """The faces made since the last call are one part (a frond, a
        branch, a leaf clump): they share a wind phase."""
        self.bm.faces.ensure_lookup_table()
        for i in range(self._parted, len(self.bm.faces)):
            self.bm.faces[i][self._part_layer] = self.part
        self._parted = len(self.bm.faces)
        self.part += 1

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

    def finish(self, weld=False, wind=None):
        """The object. `wind` ('plant', standing on z = 0, or 'hang', hanging
        from its top) adds the wind data (see wind)."""
        if wind:
            self.new_part()
            self.wind(wind)
        for f in self.bm.faces:
            t = self.mats[f.material_index].get('tile', 1.0)
            if t != 1.0:
                for loop in f.loops:
                    loop[self.uv].uv = loop[self.uv].uv / t
        if weld:
            bmesh.ops.remove_doubles(self.bm, verts=self.bm.verts, dist=1e-4)
        o = L.obj_from_bm(self.name, self.bm, self.mats)
        ca = o.data.color_attributes.get('wind')
        if ca:
            o.data.color_attributes.active_color = ca
            o.data.color_attributes.render_color_index = o.data.color_attributes.active_color_index
        return o

    def wind(self, kind='plant'):
        """Wind data for the renderer, in a colour layer (glTF COLOR_0):
        R how far a point sways with the whole plant: 0 at the root, rising
        to 1 at the top, a little more toward the outer tips ('hang': 0 at
        the top it hangs from, 1 at the bottom); G its part's phase (0..1,
        one per part); B leaf flutter: 0 at a leaf's stem, 1 at its edge
        and tip (0 off the leaves)."""
        zs = [v.co.z for v in self.bm.verts] or [0.0, 1.0]
        lo, hi = min(zs), max(zs)
        span = max(1e-3, hi - (0.0 if kind == 'plant' else lo))
        reach = max([v.co.xy.length for v in self.bm.verts] + [1e-3])
        col = self.bm.loops.layers.float_color.new('wind')
        # leaves fill only part of their picture, so flutter is scaled to
        # reach 1 at this mesh's own leaf edges (the same at every LOD)
        bmax = 0.0
        for f in self.bm.faces:
            m = self.mats[f.material_index]
            if m.get('leaf'):
                for loop in f.loops:
                    u, v = loop[self.uv].uv
                    mode = m.get('flutter', 'mid')
                    bmax = max(bmax, min(1.0, 0.6 * abs(u - 0.5) * 2 + 0.4 * v) if mode == 'mid' else 1.0 - v)
        bscale = 1.0 / bmax if bmax > 1e-3 else 1.0
        for f in self.bm.faces:
            m = self.mats[f.material_index]
            mode = m.get('flutter', 'mid') if m.get('leaf') else 'none'
            phase = (math.sin(f[self._part_layer] * 12.9898 + 1.7) * 43758.5453) % 1.0
            for loop in f.loops:
                p = loop.vert.co
                h = (hi - p.z) / span if kind == 'hang' else max(0.0, p.z) / span
                r = min(1.0, 0.85 * h ** 1.5 + 0.15 * p.xy.length / reach)
                u, v = loop[self.uv].uv
                b = {'mid': min(1.0, 0.6 * abs(u - 0.5) * 2 + 0.4 * v), 'hang': 1.0 - v}.get(mode, 0.0)
                loop[col] = (r, phase, max(0.0, min(1.0, b * bscale)), 1.0)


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


def dilate(rgb, keep):
    """Fill the colour under clear texels from the nearest kept ones (push-pull),
    so cut-out edges and mipmaps don't fringe (as make_textures.py)."""
    import numpy as np
    c, w = rgb * keep[..., None], keep.astype(np.float32)
    levels = []
    while min(c.shape[:2]) > 1:
        levels.append((c, w))
        c = np.pad(c, ((0, c.shape[0] % 2), (0, c.shape[1] % 2), (0, 0)), mode='edge')
        w = np.pad(w, ((0, w.shape[0] % 2), (0, w.shape[1] % 2)), mode='edge')
        c = c[::2, ::2] + c[1::2, ::2] + c[::2, 1::2] + c[1::2, 1::2]
        w = w[::2, ::2] + w[1::2, ::2] + w[::2, 1::2] + w[1::2, 1::2]
    fill = c / np.maximum(w, 1e-6)[..., None]
    for c, w in reversed(levels):
        up = np.repeat(np.repeat(fill, 2, 0), 2, 1)[:c.shape[0], :c.shape[1]]
        fill = np.where(w[..., None] > 0, c / np.maximum(w, 1e-6)[..., None], up)
    return fill


def dilate_png(path):
    """Spread the solid colour of a rendered cut-out picture under its edge
    and clear texels (Blender writes them black or premultiplied)."""
    import numpy as np
    im = bpy.data.images.load(path)
    w, h = im.size
    a = np.array(im.pixels[:], dtype=np.float32).reshape(h, w, 4)
    solid = a[..., 3] > 0.97
    for ax in (0, 1):
        solid &= np.roll(solid, 1, ax) & np.roll(solid, -1, ax)
    if solid.any():
        a[..., :3] = dilate(a[..., :3], solid)
        im.pixels[:] = a.ravel()
        im.save()
    bpy.data.images.remove(im)


def normals_on(srcs):
    """Show every material on srcs as its surface's facing as colour, x
    right, y up, z toward the camera: the card's normal map (+Y). Cut-outs stay cut out. Returns what undoes it."""
    undo = []
    for m in {s for o in srcs for s in o.data.materials if s}:
        nt = m.node_tree
        n = nt.nodes
        out = next(x for x in n if x.type == 'OUTPUT_MATERIAL' and x.is_active_output)
        old = out.inputs['Surface'].links[0].from_socket if out.inputs['Surface'].links else None
        geo = n.new('ShaderNodeNewGeometry')
        vt = n.new('ShaderNodeVectorTransform')
        vt.vector_type, vt.convert_from, vt.convert_to = 'NORMAL', 'WORLD', 'CAMERA'
        mp = n.new('ShaderNodeVectorMath')
        mp.operation = 'MULTIPLY_ADD'
        mp.inputs[1].default_value = (0.5, 0.5, -0.5)  # Blender's camera space has z away from the camera
        mp.inputs[2].default_value = (0.5, 0.5, 0.5)
        em = n.new('ShaderNodeEmission')
        nt.links.new(geo.outputs['Normal'], vt.inputs[0])
        nt.links.new(vt.outputs[0], mp.inputs[0])
        nt.links.new(mp.outputs[0], em.inputs['Color'])
        made = [geo, vt, mp, em]
        shader = em.outputs[0]
        bsdf = n.get('Principled BSDF')
        if bsdf and bsdf.inputs['Alpha'].links:
            tr = n.new('ShaderNodeBsdfTransparent')
            mx = n.new('ShaderNodeMixShader')
            nt.links.new(bsdf.inputs['Alpha'].links[0].from_socket, mx.inputs['Fac'])
            nt.links.new(tr.outputs[0], mx.inputs[1])
            nt.links.new(shader, mx.inputs[2])
            shader = mx.outputs[0]
            made += [tr, mx]
        nt.links.new(shader, out.inputs['Surface'])
        undo.append((m, out, old, made))

    def back():
        for m, out, old, made in undo:
            nt = m.node_tree
            if old is not None:
                nt.links.new(old, out.inputs['Surface'])
            for x in made:
                nt.nodes.remove(x)
    return back


def far_card(srcs, name, res=512, leaf=False):
    """The far level of detail: two crossed quads, one with a picture of the
    piece from the front, one from the side. Pictures are taken under even
    white light with no tone curve, so they hold the colours (and the
    shading of the piece's own nooks), and the game lights them again.
    `leaf` (plants): the card lets light through and sways as one."""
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
        dilate_png(path)
        # and its normal map: the same view, facing as colour, no tone curve
        npath = os.path.join(L.OUT, 'cards', f'{name}-{view}-normal.png')
        back = normals_on(srcs)
        sc.view_settings.view_transform = 'Raw'
        sc.render.filepath = npath
        bpy.ops.render.render(write_still=True)
        sc.view_settings.view_transform = 'Standard'
        back()
        dilate_png(npath)
        m = bpy.data.materials.new(f'{name}-{view}')
        m['leaf'] = leaf
        m['flutter'] = 'none'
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
        tn = nt.nodes.new('ShaderNodeTexImage')
        tn.image = L.image(npath, colour=False)
        nm = nt.nodes.new('ShaderNodeNormalMap')
        nt.links.new(tn.outputs['Color'], nm.inputs['Color'])
        nt.links.new(nm.outputs['Normal'], bsdf.inputs['Normal'])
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
    card = m.finish(wind='plant' if leaf else None)
    card.location = o.copy()
    return card


# ---------------------------------------------------------------- export and counts

def join(objs, name):
    """One object from several (a house and its garden), named `name`."""
    objs = list(objs)
    if len(objs) > 1:
        with bpy.context.temp_override(active_object=objs[0], object=objs[0], selected_objects=objs,
                                       selected_editable_objects=objs):
            bpy.ops.object.join()
    o = objs[0]
    o.name = name
    o.data.name = name
    return o


def export_piece(nodes, name, kit, side):
    """One piece for the GPU renderer (its asset spec, render-gpu/ASSETS.md):
    <out>/<kit>/glb/<name>.glb with nodes <name>-lod0 ... -card (`nodes` maps
    node names to objects), then fix_glb; its pictures move out to
    <out>/<kit>/textures, one file per picture that every piece using it
    points to (shared_textures); and the sidecar <name>.json beside it:
    `side` (kind, biomes, licence, source, credit, and length_m or
    wire_points where they apply) with height_m and radius_m measured from
    lod 0 the way the renderer's checker does."""
    for x in bpy.context.scene.objects:
        x.select_set(False)
    for o in nodes.values():
        o.hide_viewport = False
        o.select_set(True)
    bpy.context.view_layer.objects.active = next(iter(nodes.values()))
    folder = os.path.join(L.OUT, kit, 'glb')
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, name + '.glb')
    bpy.ops.export_scene.gltf(filepath=path, use_selection=True, export_format='GLB', export_apply=True,
                              export_extras=True, export_vertex_color='ACTIVE')
    fix_glb(path)
    shared = os.path.join(L.OUT, kit, 'textures')
    S.share_textures(path, shared)
    S.prune(folder, shared)
    S.tile_sets(shared)
    lod0 = nodes[f'{name}-lod0']
    pts = [lod0.matrix_world @ v.co for v in lod0.data.vertices]
    span = [max(p[i] for p in pts) - min(p[i] for p in pts) for i in range(3)]
    out = {'kind': side['kind'], 'biomes': side['biomes'], 'height_m': round(span[2], 2),
           'radius_m': round(max(span[0], span[1]) / 2, 2)}
    out.update({k: v for k, v in side.items() if k not in out})
    with open(os.path.join(folder, name + '.json'), 'w') as f:
        json.dump(out, f, indent=1)
    return path


def fix_glb(path, transmission=0.35):
    """What the exporter does not write, and checks a strict loader needs:
    leaf materials get KHR_materials_diffuse_transmission (light through the
    leaf, coloured by its own picture, warmed); material extras go; every
    texture reads a real UV set and none uses KHR_texture_transform (UV
    scale is baked into the UVs)."""
    raw = open(path, 'rb').read()
    jl = struct.unpack('<I', raw[12:16])[0]
    js = json.loads(raw[20:20 + jl])
    rest = raw[20 + jl:]
    used = set(js.get('extensionsUsed', []))
    for m in js.get('materials', []):
        ex = m.pop('extras', None) or {}
        if ex.get('leaf'):
            dt = {'diffuseTransmissionFactor': transmission, 'diffuseTransmissionColorFactor': [1.0, 1.0, 0.6]}
            base = m.get('pbrMetallicRoughness', {}).get('baseColorTexture')
            if base:
                dt['diffuseTransmissionColorTexture'] = dict(base)
            m.setdefault('extensions', {})['KHR_materials_diffuse_transmission'] = dt
            used.add('KHR_materials_diffuse_transmission')

    def check(o):
        if isinstance(o, dict):
            assert o.get('texCoord', 0) >= 0, f'{path}: texCoord {o.get("texCoord")}'
            assert 'KHR_texture_transform' not in (o.get('extensions') or {}), f'{path}: texture transform'
            for v in o.values():
                check(v)
        elif isinstance(o, list):
            for v in o:
                check(v)
    check(js)
    assert 'KHR_texture_transform' not in used and not js.get('extensionsRequired'), path
    if used:
        js['extensionsUsed'] = sorted(used)
    b = json.dumps(js, separators=(',', ':')).encode()
    b += b' ' * (-len(b) % 4)
    head = struct.pack('<4sII', b'glTF', 2, 20 + len(b) + len(rest)) + struct.pack('<I4s', len(b), b'JSON')
    open(path, 'wb').write(head + b + rest)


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
