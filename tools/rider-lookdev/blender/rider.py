# Rider look-dev scenes (Blender 5.2, headless): today's rider as the app
# builds it, and the same body with a new realistic head made from the
# MakeHuman / MPFB CC0 base mesh, fixed to the app's head bone.
#
#   blender -b --factory-startup --python-exit-code 1 -P rider.py -- --job job.json
#
# A job is one picture: a camera, one or more riders, each rider's head.
# Facial hair, the bun, the buzz cut and both pairs of glasses are made
# here (our own work); the base mesh, its targets, skins, eyes, eyebrows,
# eyelashes, hair and proxies come from the MakeHuman system assets (CC0).

import bpy, bmesh, sys, os, json, math, time, importlib, addon_utils
import numpy as np
from mathutils import Matrix, Vector

ARGV = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
JOB = json.load(open(ARGV[ARGV.index('--job') + 1]))
TODAY = JOB.get('today', r'C:\pedalmate-art\rider\today')
SK = json.load(open(os.path.join(TODAY, 'skeleton.json')))
STATS = {'riders': []}
T0 = time.time()
# Heights: per size, the 17 skinning matrices (app space, column-major)
# that take the rest body to that size on the same bike (rider-export).
SIZES = json.load(open(os.path.join(TODAY, 'sizes.json')))
# Build, slim to stocky: how far each bone's flesh moves out along the
# surface for "stocky" (metres; slim is -0.45 of it). Head, hands and feet
# (helmet, gloves, shoes) stay as they are. Bones: pelvis, spine, chest,
# neck, head, then thigh, shin, foot, upper arm, forearm, hand per side.
GIRTH = np.array([0.018, 0.022, 0.018, 0.005, 0.0,
                  0.012, 0.006, 0.0, 0.012, 0.006, 0.0,
                  0.008, 0.005, 0.0, 0.008, 0.005, 0.0], dtype=np.float32)
BELLY = 0.014       # more round the front of the belly (facing the road)
AO_NECK = [1.0]     # today's neck skin shading (mean), for the nape repaint


def srgb(h):
    h = h.lstrip('#')
    c = [int(h[i:i + 2], 16) / 255 for i in (0, 2, 4)]
    return tuple(x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in c)


# Skin tones (our own range, light to deep) and hair colours.
TONES = {f't{i + 1}': srgb(h) for i, h in enumerate(
    ['#f2d6c4', '#e6bd9f', '#d6a27f', '#c08763', '#a26c49', '#845135', '#653b25', '#46281a'])}
HAIR = {'black': srgb('#16120f'), 'dark': srgb('#3a2619'), 'brown': srgb('#6b4428'),
        'auburn': srgb('#8c3c1c'), 'blonde': srgb('#c9a56a'), 'grey': srgb('#a39d96')}
LENS = {'smoke': ('tint', srgb('#2a2b2e')), 'blue': ('mirror', srgb('#1f5fe0')),
        'amber': ('tint', srgb('#9a4a0c')), 'clear': ('tint', srgb('#e8ecef'))}


def app2bl(v):
    # The app's body space (x forward, y up, z right) to Blender's (z up).
    return Vector((v[0], -v[2], v[1]))


HEAD = app2bl(SK['head'])
HF, HU, HR = (app2bl(SK['head_axes'][i * 3:i * 3 + 3]).normalized() for i in range(3))
KIT = [tuple(SK['kit'][i * 3:i * 3 + 3]) for i in range(5)]


def on(f, u, r):
    return HEAD + HF * f + HU * u + HR * r


def to_head(p):
    q = Vector(p) - HEAD
    return q.dot(HF), q.dot(HU), q.dot(HR)


# ---------------------------------------------------------------------------
# Materials

def principled(name, colour=None, rough=0.6, **kw):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes['Principled BSDF']
    if colour is not None:
        b.inputs['Base Color'].default_value = (*colour, 1)
    b.inputs['Roughness'].default_value = rough
    for k, v in kw.items():
        b.inputs[k].default_value = v
    return m


def vcol_material(name, rough, kind, sss=0.12):
    m = principled(name, rough=rough)
    nt = m.node_tree
    b = nt.nodes['Principled BSDF']
    a = nt.nodes.new('ShaderNodeAttribute')
    a.attribute_name = 'rider_col'
    nt.links.new(a.outputs['Color'], b.inputs['Base Color'])
    if kind == 'skin':
        b.inputs['Subsurface Weight'].default_value = sss
        b.inputs['Subsurface Radius'].default_value = (1.0, 0.35, 0.2)
        b.inputs['Subsurface Scale'].default_value = 0.006
        if sss >= 0.2:
            nt.links.new(skin_detail(nt, b, a.outputs['Color']), b.inputs['Base Color'])
    if kind == 'fabric':
        b.inputs['Sheen Weight'].default_value = 0.3
    if kind == 'gloss':
        b.inputs['Coat Weight'].default_value = 0.6
    return m


def skin_detail(nt, b, col, mask=None):
    # The new head's skin picture has pores and a little uneven colour; the
    # body's skin is one plain colour a vertex. So the body gets the same of
    # its own: a faint blotchy warmth and fine pores in the bump, at the
    # head's roughness, so face, neck and arms read as one skin. Laid out in
    # world space, so it runs on unbroken from the body onto the new head's
    # plain neck (`mask`: where the head takes the blotches).
    geo = nt.nodes.new('ShaderNodeNewGeometry')
    blot = nt.nodes.new('ShaderNodeTexNoise')
    blot.inputs['Scale'].default_value = 35.0
    blot.inputs['Detail'].default_value = 3.0
    nt.links.new(geo.outputs['Position'], blot.inputs['Vector'])
    warm = nt.nodes.new('ShaderNodeMapRange')
    warm.inputs['From Min'].default_value = 0.4
    warm.inputs['From Max'].default_value = 0.7
    warm.inputs['To Max'].default_value = 0.12
    nt.links.new(blot.outputs['Fac'], warm.inputs['Value'])
    fac = warm.outputs['Result']
    if mask is not None:
        mm = nt.nodes.new('ShaderNodeMath')
        mm.operation = 'MULTIPLY'
        nt.links.new(fac, mm.inputs[0])
        nt.links.new(mask, mm.inputs[1])
        fac = mm.outputs['Value']
    red = nt.nodes.new('ShaderNodeMix')
    red.data_type = 'RGBA'
    red.blend_type = 'MULTIPLY'
    red.inputs['B'].default_value = (1.0, 0.82, 0.78, 1)
    nt.links.new(fac, red.inputs['Factor'])
    nt.links.new(col, red.inputs['A'])
    pore = nt.nodes.new('ShaderNodeTexNoise')
    pore.inputs['Scale'].default_value = 900.0
    pore.inputs['Detail'].default_value = 2.0
    nt.links.new(geo.outputs['Position'], pore.inputs['Vector'])
    bump = nt.nodes.new('ShaderNodeBump')
    bump.inputs['Strength'].default_value = 0.12
    bump.inputs['Distance'].default_value = 0.0004
    nt.links.new(pore.outputs['Fac'], bump.inputs['Height'])
    nt.links.new(bump.outputs['Normal'], b.inputs['Normal'])
    b.inputs['Roughness'].default_value = 0.48
    return red.outputs['Result']


def lens_material(tint):
    kind, c = LENS[tint]
    if kind == 'mirror':
        return principled('lens-' + tint, c, 0.12, Metallic=1.0, **{'Coat Weight': 1.0})
    # tinted glass: mostly dark, a little see-through, glossy
    m = principled('lens-' + tint, c, 0.04, **{'Transmission Weight': 0.35, 'IOR': 1.5, 'Coat Weight': 1.0})
    return m


def card_material(name, image, colour, rough=0.45, detail=0.6):
    # Hair, eyebrows and lashes: the asset's own picture for its strands and
    # transparency, coloured by the choice.
    m = principled(name, colour, rough)
    nt = m.node_tree
    b = nt.nodes['Principled BSDF']
    if image is not None:
        t = nt.nodes.new('ShaderNodeTexImage')
        t.image = image
        bw = nt.nodes.new('ShaderNodeRGBToBW')
        nt.links.new(t.outputs['Color'], bw.inputs['Color'])
        mix = nt.nodes.new('ShaderNodeMix')
        mix.data_type = 'RGBA'
        mix.blend_type = 'MULTIPLY'
        mix.inputs['Factor'].default_value = detail
        mix.inputs['A'].default_value = (*colour, 1)
        sc = nt.nodes.new('ShaderNodeMath')
        sc.operation = 'MULTIPLY'
        sc.inputs[1].default_value = 2.2
        nt.links.new(bw.outputs['Val'], sc.inputs[0])
        nt.links.new(sc.outputs['Value'], mix.inputs['B'])
        nt.links.new(mix.outputs['Result'], b.inputs['Base Color'])
        alpha = t.outputs['Alpha']
        if name == 'hair':
            # thinned out towards the nape's edge ('hair_fade', see fade_nape)
            hf = nt.nodes.new('ShaderNodeAttribute')
            hf.attribute_name = 'hair_fade'
            hf.attribute_type = 'GEOMETRY'
            am = nt.nodes.new('ShaderNodeMath')
            am.operation = 'MULTIPLY'
            nt.links.new(alpha, am.inputs[0])
            nt.links.new(hf.outputs['Fac'], am.inputs[1])
            alpha = am.outputs['Value']
        nt.links.new(alpha, b.inputs['Alpha'])
    b.inputs['Coat Weight'].default_value = 0.15
    return m


def first_image(obj):
    for s in obj.material_slots:
        if s.material and s.material.node_tree:
            for n in s.material.node_tree.nodes:
                if n.bl_idname == 'ShaderNodeTexImage' and n.image and 'normal' not in n.image.name.lower():
                    return n.image
    return None


def image_mean(img):
    small = img.copy()
    small.scale(64, 64)
    px = np.array(small.pixels[:]).reshape(-1, 4)
    a = px[:, 3] > 0.5
    mean = px[a, :3].mean(axis=0) if a.any() else px[:, :3].mean(axis=0)
    bpy.data.images.remove(small)
    # A byte picture's pixels come back as stored (sRGB); the texture node
    # gives linear colour, so the mean must be linear too, or dividing it out
    # leaves the skin darker and redder than the tone.
    if not img.is_float and img.colorspace_settings.name == 'sRGB':
        mean = np.where(mean <= 0.04045, mean / 12.92, ((mean + 0.055) / 1.055) ** 2.4)
    return mean


def skin_material(name, image, tone, beard_col, stubble, buzz_col, tex_size):
    # The skin picture's detail (pores, lips, brows' shadow) kept, its own
    # colour taken out and the chosen tone put in.
    m = principled(name, tone, 0.48)
    nt = m.node_tree
    b = nt.nodes['Principled BSDF']
    b.inputs['Subsurface Weight'].default_value = 0.2
    b.inputs['Subsurface Radius'].default_value = (1.0, 0.35, 0.2)
    b.inputs['Subsurface Scale'].default_value = 0.006
    col = (*tone, 1)
    out = None
    if image is not None:
        if tex_size and max(image.size) > tex_size:
            image.scale(tex_size, tex_size)
        mean = image_mean(image)
        t = nt.nodes.new('ShaderNodeTexImage')
        t.image = image
        dv = nt.nodes.new('ShaderNodeMix')
        dv.data_type = 'RGBA'
        dv.blend_type = 'DIVIDE'
        dv.inputs['Factor'].default_value = 1.0
        dv.inputs['B'].default_value = (*mean, 1)
        nt.links.new(t.outputs['Color'], dv.inputs['A'])
        mu = nt.nodes.new('ShaderNodeMix')
        mu.data_type = 'RGBA'
        mu.blend_type = 'MULTIPLY'
        mu.inputs['Factor'].default_value = 1.0
        mu.inputs['A'].default_value = col
        nt.links.new(dv.outputs['Result'], mu.inputs['B'])
        out = mu.outputs['Result']
    else:
        rgb = nt.nodes.new('ShaderNodeRGB')
        rgb.outputs[0].default_value = col
        out = rgb.outputs[0]

    def shade_with(out, mask_attr, colour, strength, scale):
        # Dark short hairs over the skin where `mask_attr` says (stubble, buzz).
        at = nt.nodes.new('ShaderNodeAttribute')
        at.attribute_name = mask_attr
        at.attribute_type = 'GEOMETRY'
        nz = nt.nodes.new('ShaderNodeTexNoise')
        nz.inputs['Scale'].default_value = scale
        nz.inputs['Detail'].default_value = 2.0
        tco = nt.nodes.new('ShaderNodeTexCoord')
        nt.links.new(tco.outputs['Object'], nz.inputs['Vector'])
        cr = nt.nodes.new('ShaderNodeMapRange')
        cr.inputs['From Min'].default_value = 0.35
        cr.inputs['From Max'].default_value = 0.7
        nt.links.new(nz.outputs['Fac'], cr.inputs['Value'])
        f1 = nt.nodes.new('ShaderNodeMath')
        f1.operation = 'MULTIPLY'
        nt.links.new(at.outputs['Fac'], f1.inputs[0])
        nt.links.new(cr.outputs['Result'], f1.inputs[1])
        f2 = nt.nodes.new('ShaderNodeMath')
        f2.operation = 'MULTIPLY'
        f2.inputs[1].default_value = strength
        nt.links.new(f1.outputs['Value'], f2.inputs[0])
        mx = nt.nodes.new('ShaderNodeMix')
        mx.data_type = 'RGBA'
        mx.inputs['B'].default_value = (*colour, 1)
        nt.links.new(f2.outputs['Value'], mx.inputs['Factor'])
        nt.links.new(out, mx.inputs['A'])
        return mx.outputs['Result']

    # Down the neck the picture's detail fades to the colour today's skin
    # has nearest it ('body_col', see meet_body), so the two meet as one.
    fl = nt.nodes.new('ShaderNodeAttribute')
    fl.attribute_name = 'neckflat'
    fl.attribute_type = 'GEOMETRY'
    fm = nt.nodes.new('ShaderNodeMix')
    fm.data_type = 'RGBA'
    bc = nt.nodes.new('ShaderNodeAttribute')
    bc.attribute_name = 'body_col'
    bc.attribute_type = 'GEOMETRY'
    nt.links.new(bc.outputs['Color'], fm.inputs['B'])
    nt.links.new(fl.outputs['Fac'], fm.inputs['Factor'])
    nt.links.new(out, fm.inputs['A'])
    out = skin_detail(nt, b, fm.outputs['Result'], fl.outputs['Fac'])
    if stubble:
        out = shade_with(out, 'beard', beard_col, stubble, 600.0)
    if buzz_col is not None:
        out = shade_with(out, 'scalp_mask', buzz_col, 0.9, 600.0)
    nt.links.new(out, b.inputs['Base Color'])
    return m


# ---------------------------------------------------------------------------
# Today's rider

def load_today(which, kit, tone=None, strip_head=False, hair_col=None, build=0.0):
    d = json.load(open(os.path.join(TODAY, f'today_{which}.json')))
    pos = np.array(d['pos'], dtype=np.float32).reshape(-1, 3)
    nrm0 = np.array(d['nrm'], dtype=np.float32).reshape(-1, 3)
    col = np.array(d['col'], dtype=np.float32).reshape(-1, 3)
    mat = np.array(d['mat'], dtype=np.float32)
    bones = np.rint(np.array(d['bones'], dtype=np.float32)).reshape(-1, 4).astype(int)
    wts = np.array(d['weights'], dtype=np.float32).reshape(-1, 4)
    idx = np.rint(np.array(d['idx'], dtype=np.float64)).astype(np.int64).reshape(-1, 3)
    # Kit colours are kept as (-share, slot, 0): fill them in.
    kitv = col[:, 0] < 0
    k = np.array(kit, dtype=np.float32)
    col[kitv] = k[(col[kitv, 1] + 0.5).astype(int) % 5] * (-col[kitv, 0])[:, None]
    base_skin = np.array([0.56, 0.34, 0.23], dtype=np.float32)
    skin = np.abs(mat - 6.0) < 0.01
    # Hair paint: fabric with the hair's brown proportions.
    fabric = np.abs(mat - 7.0) < 0.01
    hairv = fabric & (col[:, 0] < 0.06) & (col[:, 0] > col[:, 2] * 1.5) & ~kitv
    lens = (np.abs(mat - 3.0) < 0.01) & (col[:, 2] > col[:, 0] * 1.5) & (col[:, 0] < 0.02)
    dom = bones[np.arange(len(bones)), wts.argmax(axis=1)]
    head_rigid = (dom == 4) & (wts.max(axis=1) > 0.5)
    if build:
        # Slim to stocky: one offset per vertex along its normal (the app
        # would keep it as one more number per vertex, shared by every
        # rider, times each rider's build).
        g = (GIRTH[bones] * wts).sum(axis=1)
        trunk = (wts * np.isin(bones, [0, 1])).sum(axis=1)
        g += BELLY * trunk * np.clip(-nrm0[:, 1], 0, 1)
        g *= build if build > 0 else 0.45 * build
        pos = pos + nrm0 * g[:, None]
    if tone is not None:
        ao = (col[skin] / base_skin).mean(axis=1, keepdims=True)
        neck = skin & (dom == 3)
        if neck.any():
            AO_NECK[0] = float((col[neck] / base_skin).mean())
        col[skin] = np.array(tone, dtype=np.float32) * ao
    if hair_col is not None:
        col[hairv] = np.array(hair_col, dtype=np.float32) * 0.8
    if strip_head and tone is not None:
        # today's hair is painted on down the nape, below what is stripped:
        # under the new head and its own hair that paint is bare neck
        nape = hairv & ~head_rigid
        col[nape] = np.array(tone, dtype=np.float32) * AO_NECK[0]
        skin = skin | nape
        mat[nape] = 6.0
    kind = np.where(skin, 0, np.where(fabric, 1, np.where(np.abs(mat - 3.0) < 0.01, 2, 3)))
    drop = np.zeros(len(pos), bool)
    if strip_head:
        # anything of today's head: also the skin only partly on the head bone
        # (under the chin), which the new jaw and throat cover
        w_head = (wts * (bones == 4)).sum(axis=1)
        # but behind the neck, keep today's skin up to where it is mostly on
        # the head bone, so that its edge ends inside the new head rather than
        # standing out below it in steps
        pb = np.stack([pos[:, 0], -pos[:, 2], pos[:, 1]], axis=1) - np.array(HEAD)
        behind = pb @ np.array(HF) < -0.02
        partly = (w_head > 0.12) & ~(behind & (w_head <= 0.5))
        drop = (head_rigid | (partly & skin)) & (skin | hairv | lens)
        # and that skin kept behind sinks in a little, the more the more it
        # hangs on the head bone (8 mm at most), to pass under the new head's
        # skin instead of poking out through it
        sink = behind & skin & ~drop & (w_head > 0.12)
        k = np.clip((w_head - 0.12) / 0.38, 0, 1) * sink
        pos = pos - nrm0 * (0.008 * k * k * (3 - 2 * k))[:, None]
    keep_tri = ~drop[idx].any(axis=1)
    idx = idx[keep_tri]
    p = np.stack([pos[:, 0], -pos[:, 2], pos[:, 1]], axis=1)
    nrm = np.array(d['nrm'], dtype=np.float32).reshape(-1, 3)
    nrm = np.stack([nrm[:, 0], -nrm[:, 2], nrm[:, 1]], 1)
    # Wind each triangle so its face points the way its vertices' normals do.
    fn = np.cross(p[idx[:, 1]] - p[idx[:, 0]], p[idx[:, 2]] - p[idx[:, 0]])
    flip = (fn * nrm[idx].sum(axis=1)).sum(axis=1) < 0
    idx[flip] = idx[flip][:, ::-1]
    me = bpy.data.meshes.new('today-' + which)
    me.vertices.add(len(p))
    me.vertices.foreach_set('co', p.ravel())
    me.loops.add(idx.size)
    me.loops.foreach_set('vertex_index', idx.ravel().astype(np.int32))
    me.polygons.add(len(idx))
    me.polygons.foreach_set('loop_start', np.arange(0, idx.size, 3, dtype=np.int32))
    me.polygons.foreach_set('loop_total', np.full(len(idx), 3, np.int32))
    me.update(calc_edges=True)
    a = me.color_attributes.new('rider_col', 'FLOAT_COLOR', 'POINT')
    a.data.foreach_set('color', np.c_[col, np.ones(len(col))].astype(np.float32).ravel())
    # bones and weights kept with each vertex, for `apply_size`
    for k in range(4):
        me.attributes.new(f'b{k}', 'INT', 'POINT').data.foreach_set('value', bones[:, k].astype(np.int32))
        me.attributes.new(f'w{k}', 'FLOAT', 'POINT').data.foreach_set('value', wts[:, k])
    me.attributes.new('n_rest', 'FLOAT_VECTOR', 'POINT').data.foreach_set('vector', nrm.astype(np.float32).ravel())
    tri_kind = kind[idx[:, 0]]
    me.polygons.foreach_set('material_index', tri_kind.astype(np.int32))
    me.polygons.foreach_set('use_smooth', np.ones(len(idx), bool))
    me.normals_split_custom_set_from_vertices([tuple(n) for n in nrm])
    o = bpy.data.objects.new(me.name, me)
    for m in (vcol_material('skin', 0.5, 'skin', 0.2 if strip_head or hair_col is not None else 0.12), vcol_material('fabric', 0.75, 'fabric'),
              vcol_material('gloss', 0.25, 'gloss'), vcol_material('matte', 0.9, '')):
        o.data.materials.append(m)
    bpy.context.collection.objects.link(o)
    head_tris = int((head_rigid[idx].all(axis=1) & (skin | hairv)[idx].any(axis=1)).sum())
    return o, len(idx), int(drop.sum())


A3 = np.array([[1, 0, 0], [0, 0, -1], [0, 1, 0]], dtype=np.float64)   # app -> Blender


def size_matrices(size):
    """The 17 skinning matrices for `size`, in Blender space (4x4 each)."""
    m = np.array(SIZES[f'{size:g}'], dtype=np.float64).reshape(17, 4, 4).transpose(0, 2, 1)
    A = np.eye(4)
    A[:3, :3] = A3
    return np.einsum('ij,bjk,kl->bil', A, m, A.T)


def apply_size(body, head_parts, size):
    # Today's body to another height: linear blend skinning with the app's
    # own bones, weights and the size's 17 matrices; the new head and all
    # on it ride rigidly on the head bone.
    if abs(size - 1.0) < 1e-6:
        return
    Ms = size_matrices(size)
    me = body.data
    n = len(me.vertices)
    P = coords(body).astype(np.float64)
    N = np.zeros(n * 3, np.float32)
    me.attributes['n_rest'].data.foreach_get('vector', N)
    N = N.reshape(-1, 3).astype(np.float64)
    newP = np.zeros_like(P)
    newN = np.zeros_like(N)
    Ph = np.c_[P, np.ones(n)]
    for k in range(4):
        b = np.zeros(n, np.int32)
        w = np.zeros(n, np.float32)
        me.attributes[f'b{k}'].data.foreach_get('value', b)
        me.attributes[f'w{k}'].data.foreach_get('value', w)
        Mb = Ms[b]
        newP += w[:, None] * np.einsum('nij,nj->ni', Mb, Ph)[:, :3]
        newN += w[:, None] * np.einsum('nij,nj->ni', Mb[:, :3, :3], N)
    newN /= np.linalg.norm(newN, axis=1, keepdims=True) + 1e-12
    me.vertices.foreach_set('co', newP.astype(np.float32).ravel())
    me.update()
    me.normals_split_custom_set_from_vertices([tuple(x) for x in newN])
    H = Matrix([list(r) for r in Ms[4]])
    for o in head_parts:
        o.matrix_world = H @ o.matrix_world


def load_bike(size=1.0):
    name = 'bike.json' if abs(size - 1.0) < 1e-6 else f'bike_{size:g}.json'
    d = np.array(json.load(open(os.path.join(TODAY, name)))['v'], dtype=np.float32).reshape(-1, 10)
    p = np.stack([d[:, 0], -d[:, 2], d[:, 1]], 1)
    n = len(p) // 3
    me = bpy.data.meshes.new('bike')
    me.vertices.add(len(p))
    me.vertices.foreach_set('co', p.ravel())
    me.loops.add(len(p))
    me.loops.foreach_set('vertex_index', np.arange(len(p), dtype=np.int32))
    me.polygons.add(n)
    me.polygons.foreach_set('loop_start', np.arange(0, len(p), 3, dtype=np.int32))
    me.polygons.foreach_set('loop_total', np.full(n, 3, np.int32))
    me.update(calc_edges=True)
    a = me.color_attributes.new('rider_col', 'FLOAT_COLOR', 'POINT')
    a.data.foreach_set('color', np.c_[d[:, 6:9], np.ones(len(p))].astype(np.float32).ravel())
    glossy = np.abs(d[0::3, 9] - 3.0) < 0.01
    me.polygons.foreach_set('material_index', np.where(glossy, 1, 0).astype(np.int32))
    me.validate()
    o = bpy.data.objects.new('bike', me)
    o.data.materials.append(vcol_material('bike-matte', 0.6, ''))
    o.data.materials.append(vcol_material('bike-gloss', 0.2, 'gloss'))
    bpy.context.collection.objects.link(o)
    return o


# ---------------------------------------------------------------------------
# The new head

def mpfb(mod, key):
    for name in list(sys.modules):
        if name.endswith(mod):
            return getattr(importlib.import_module(name), key)
    raise ValueError(mod)


MPFB_ON = False


def mpfb_services():
    global MPFB_ON
    if not MPFB_ON:
        addon_utils.enable('bl_ext.user_default.mpfb', default_set=True)
        MPFB_ON = True
    return mpfb('mpfb.services.humanservice', 'HumanService')


def bake(obj, name):
    # The object as evaluated (targets, fitting, helpers hidden) as a plain mesh.
    dg = bpy.context.evaluated_depsgraph_get()
    e = obj.evaluated_get(dg)
    me = bpy.data.meshes.new_from_object(e, preserve_all_data_layers=True, depsgraph=dg)
    o = bpy.data.objects.new(name, me)
    for s in obj.material_slots:
        pass
    bpy.context.collection.objects.link(o)
    return o


def vg_weights(o, name):
    g = o.vertex_groups.get(name)
    w = np.zeros(len(o.data.vertices), np.float32)
    if g is None:
        return w
    gi = g.index
    for v in o.data.vertices:
        for ge in v.groups:
            if ge.group == gi:
                w[v.index] = ge.weight
    return w


def coords(o):
    a = np.zeros(len(o.data.vertices) * 3, np.float32)
    o.data.vertices.foreach_get('co', a)
    return a.reshape(-1, 3)


def delete_verts(o, mask):
    bm = bmesh.new()
    bm.from_mesh(o.data)
    bm.verts.ensure_lookup_table()
    bmesh.ops.delete(bm, geom=[bm.verts[i] for i in np.nonzero(mask)[0]], context='VERTS')
    bm.to_mesh(o.data)
    bm.free()


def tris(o):
    o.data.calc_loop_triangles()
    return len(o.data.loop_triangles)


def make_head(spec, helmet, lod='full', body=None):
    """Build the new head for `spec` in today's head frame. Returns the
    objects and their triangle counts."""
    HS = mpfb_services()
    info = HS._create_default_human_info_dict()
    ph = info['phenotype']
    ph['gender'] = spec.get('sex', 1.0)
    ph['age'] = spec.get('age', 0.5)
    ph['muscle'] = spec.get('muscle', 0.6)
    ph['weight'] = spec.get('weight', 0.45)
    ph['race'] = spec.get('race', {'asian': 0.33, 'caucasian': 0.34, 'african': 0.33})
    info['targets'] = [{'target': k, 'value': v} for k, v in spec.get('targets', {}).items()]
    hair = spec.get('hair', 'short02')
    hair_asset = {'bun': 'ponytail01', 'buzz': None, 'none': None}.get(hair, hair)
    info.update(rig='game_engine', eyes='high-poly.mhclo',
                eyebrows=spec.get('brows', 'eyebrow001') + '.mhclo',
                eyelashes='eyelashes01.mhclo',
                hair=(hair_asset + '.mhclo') if hair_asset else '',
                skin_mhmat=spec.get('skin_tex', 'young_caucasian_male' if spec.get('sex', 1.0) >= 0.5 else 'young_caucasian_female') + '.mhmat',
                skin_material_type='MAKESKIN')
    if lod == 'mid':
        info['proxy'] = 'male1591.proxy' if ph['gender'] > 0.5 else 'female1605.proxy'
        info['eyes'] = 'low-poly.mhclo'
    s = HS.get_default_deserialization_settings()
    s['subdiv_levels'] = 0
    base = HS.deserialize_from_dict(info, s)
    rig = base.parent
    kids = [o for o in bpy.data.objects if o.parent == rig and o != base]
    src = base
    if lod == 'mid':
        src = next(o for o in kids if 'male1591' in o.name or 'female1605' in o.name)

    # Head and neck of the base mesh (or proxy).
    head = bake(src, 'head')
    w = vg_weights(head, 'head') + 0.7 * vg_weights(head, 'neck_01')
    P = coords(head)
    hw = vg_weights(head, 'head') > 0.5
    z_crown = P[hw, 2].max()
    front = hw & (P[:, 1] < P[hw, 1].mean())
    z_chin = P[front, 2].min()
    eyes = [o for o in kids if o.name.lower().find('eye') >= 0 and 'brow' not in o.name.lower()
            and 'lash' not in o.name.lower()]
    upper = hw & (P[:, 2] > z_chin + 0.6 * (z_crown - z_chin))
    y_back = P[upper, 1].max()
    x_c = P[hw, 0].mean()
    sc = spec.get('scale', 0.232) / (z_crown - z_chin)
    # MPFB faces -Y with Z up: forward = -Y, up = Z, right = -X.
    R = Matrix(((HF.x, HU.x, HR.x), (HF.y, HU.y, HR.y), (HF.z, HU.z, HR.z)))
    L = Matrix(((0, -1, 0), (0, 0, 1), (-1, 0, 0)))
    anchor = Vector((x_c, y_back, z_crown))
    CROWN = spec.get('crown', 0.104)
    target = on(-0.108, CROWN, 0.0)
    NB = Vector(to_head(app2bl(SK['neck_base'])))
    M3 = R @ L * sc
    M = Matrix.Translation(target) @ M3.to_4x4() @ Matrix.Translation(-anchor)
    cut_z = z_crown + (NB.y - 0.03 - CROWN) / sc
    # the head, and the whole tube of the neck down to the cut (by distance
    # from the neck's axis, so the throat is kept whole, not torn where its
    # weights fade; the shoulders' tops are left out)
    wn = vg_weights(head, 'neck_01') > 0.5
    y_n = P[wn, 1].mean() if wn.any() else P[hw, 1].mean()
    tube = np.hypot(P[:, 0] - x_c, P[:, 1] - y_n) < 0.33 * (z_crown - z_chin)
    keep = ((w > 0.3) | tube) & (P[:, 2] > cut_z)
    delete_verts(head, ~keep)

    # Masks for stubble/beards and the buzz cut, in MPFB space.
    P = coords(head)
    lips = vg_weights(head, 'lips') > 0.3
    ears = vg_weights(head, 'ears') > 0.3
    scalp = vg_weights(head, 'scalp')
    m_lip = P[lips].mean(axis=0) if lips.any() else np.array([0, P[:, 1].min() + 0.02, z_chin + 0.05])
    y_ear = P[ears, 1].mean() if ears.any() else y_back - 0.09
    x, y, z = P[:, 0] - x_c, P[:, 1], P[:, 2]
    def ramp(v, a, b):
        t = np.clip((v - a) / (b - a), 0, 1)
        return t * t * (3 - 2 * t)
    # Beard: below a cheek line rising from the mouth corners to the
    # sideburns, in front of the ears, and down to just under the jaw (the
    # jaw line runs from the chin back up to the angle of the jaw).
    y_chin = P[np.argmin(np.where(np.abs(x) < 0.01, z, 9.0)), 1]
    cheek = m_lip[2] + 0.022 + 0.55 * np.abs(x)
    slope = ((m_lip[2] - 0.012) - z_chin) / max((y_ear - 0.025) - y_chin, 0.02)
    jaw = z_chin + (y - y_chin) * slope - 0.018
    beard = ramp(cheek - z, 0.0, 0.008) * ramp(z - jaw, 0.0, 0.012) * ramp(y_ear - 0.012 - y, 0.0, 0.012)
    lipd = np.sqrt(((x / 0.027) ** 2) + (((z - m_lip[2]) / 0.008) ** 2))
    beard = (beard * ramp(lipd, 1.0, 1.35)).astype(np.float32)
    tache = (ramp(0.032 - np.abs(x), 0, 0.006) * ramp(z - (m_lip[2] + 0.004), 0, 0.003) *
             ramp((m_lip[2] + 0.022) - z, 0, 0.004) * ramp((m_lip[1] + 0.012) - y, 0, 0.004)).astype(np.float32)
    head['__beard'] = 1
    for name, arr in (('beard', np.maximum(beard, tache)), ('chin_beard', beard), ('tache', tache),
                      ('scalp_mask', np.clip(scalp * 1.4, 0, 1))):
        at = head.data.attributes.new(name, 'FLOAT', 'POINT')
        at.data.foreach_set('value', arr)

    # Skin.
    tone = TONES.get(spec.get('tone', 't3'), (0.6, 0.4, 0.3))
    hc = HAIR.get(spec.get('hair_col', 'dark'))
    facial = spec.get('facial', 'none')
    stub = {'none': 0.0, 'stubble': 0.75, 'short': 0.9, 'full': 0.9, 'moustache': 0.0}[facial]
    img = first_image(base)
    skin_tex = {'full': 2048, 'mid': 512}[lod]
    skin_m = skin_material('head-skin', img, tone, tuple(c * 0.55 for c in hc), stub,
                           tuple(c * 0.6 for c in hc) if hair == 'buzz' else None, skin_tex)
    head.data.materials.clear()
    head.data.materials.append(skin_m)
    for p in head.data.polygons:
        p.use_smooth = True
    out = {'head': head}

    # Eyes, brows, lashes and hair: baked, recoloured.
    for o in kids:
        n = o.name.lower()
        if o == src or 'male1591' in n or 'female1605' in n:
            continue
        kind = ('brows' if 'brow' in n else 'lashes' if 'lash' in n else
                'hair' if hair_asset and hair_asset in n else 'eyes' if 'eye' in n or 'poly' in n else None)
        if kind is None:
            continue
        b = bake(o, kind)
        if kind == 'eyes':
            for s2 in o.material_slots:
                b.data.materials.append(s2.material)
        else:
            im = first_image(o)
            colour = {'brows': tuple(c * 0.7 for c in hc), 'lashes': (0.01, 0.009, 0.008),
                      'hair': hc}[kind]
            b.data.materials.clear()
            b.data.materials.append(card_material(kind, im, colour, detail=0.7 if kind == 'hair' else 0.3))
            if lod == 'mid' and kind == 'hair':
                d = b.modifiers.new('fewer', 'DECIMATE')
                d.ratio = 0.35
                bpy.context.view_layer.objects.active = b
                bb = bake(b, 'hair')
                bpy.data.objects.remove(b)
                b = bb
                b.data.materials.append(card_material('hair', im, colour, detail=0.7))
        for p in b.data.polygons:
            p.use_smooth = True
        out[kind] = b

    # Everything into today's head frame.
    for o in out.values():
        o.data.transform(M)
        o.matrix_world = Matrix()
    u_jaw = (z_chin - z_crown) * sc + CROWN - 0.004
    if body is not None:
        neck_skirt(out['head'], body, u_jaw)
    bpy.data.objects.remove(rig)
    for o in [base] + kids:
        if o.name in bpy.data.objects:
            bpy.data.objects.remove(o)

    eye_pts = [Vector(np.array([v.co for v in out['eyes'].data.vertices]).mean(axis=0))] if 'eyes' in out else []
    E = coords(out['eyes']) if 'eyes' in out else None
    if E is not None:
        side = np.array([to_head(p)[2] for p in E])
        eye_r = Vector(E[side > 0].mean(axis=0))
        eye_l = Vector(E[side < 0].mean(axis=0))
    else:
        eye_r, eye_l = on(0.075, 0.0, 0.032), on(0.075, 0.0, -0.032)

    if helmet and 'hair' in out:
        under_helmet(out['hair'])
    if 'hair' in out:
        drape_hair(out['hair'])
        if body is not None:
            fade_nape(out['hair'], body)
    if hair == 'bun' and 'hair' in out:
        # the ponytail's hair, pulled back, with its tail made into a bun
        P = coords(out['hair'])
        H = np.array([to_head(p) for p in P])
        delete_verts(out['hair'], (H[:, 1] < -0.03) & (H[:, 0] < -0.05))
        out['bun'] = make_bun(hc, helmet)
    if facial in ('short', 'full', 'moustache'):
        out['beard'] = make_beard(head, facial, hc)
    ew = spec.get('eyewear', 'none')
    if ew != 'none':
        out.update(make_glasses(ew, spec.get('tint', 'smoke'), eye_r, eye_l))
    counts = {k: tris(o) for k, o in out.items()}
    return out, counts, img.size[:] if img else None


def neck_skirt(o, body, u0):
    # The base mesh's neck runs straight down from the head; today's rider,
    # bent over the bars with the head up, has a neck that runs back from
    # under the skull almost level, its throat starting some 6 cm behind the
    # new chin. So the new neck is cut off at the jaw line, and a short skirt
    # of our own carries that edge on back under the jaw, as the floor under
    # a raised chin does, until it meets today's throat and neck (found by
    # casting back from the edge), ending 6 mm inside today's body. Its skin
    # is the plain tone today's neck has ('neckflat' 1), eased in from 1.2 cm
    # above the cut, and its shading turns to the throat's by the end.
    from mathutils.bvhtree import BVHTree
    hf, hu, hr = np.array(HF), np.array(HU), np.array(HR)
    Hm = np.c_[hf, hu, hr]
    P = coords(o)
    H = (P - np.array(HEAD)) @ Hm
    at = o.data.attributes.new('neckflat', 'FLOAT', 'POINT')
    at.data.foreach_set('value', (0.6 * np.clip((u0 + 0.012 - H[:, 1]) / 0.012, 0, 1)).astype(np.float32))
    delete_verts(o, H[:, 1] < u0 - 0.002)
    tree = BVHTree.FromObject(body, bpy.context.evaluated_depsgraph_get())

    bm = bmesh.new()
    bm.from_mesh(o.data)
    bm.verts.ensure_lookup_table()
    # boundary loops; the cut's is the lowest
    loops, seen = [], set()
    for e in bm.edges:
        if not e.is_boundary or e in seen:
            continue
        loop, stack = [], [e]
        while stack:
            x = stack.pop()
            if x in seen:
                continue
            seen.add(x)
            loop.append(x)
            for v in x.verts:
                stack += [y for y in v.link_edges if y.is_boundary and y not in seen]
        loops.append(loop)
    def mean_u(loop):
        return np.mean([(np.array(v.co) - np.array(HEAD)) @ hu for e in loop for v in e.verts])
    loop = min(loops, key=mean_u)
    in_loop = set(loop)
    verts = list({v for e in loop for v in e.verts})
    nxt = {v: [w for e in v.link_edges if e in in_loop for w in e.verts if w != v] for v in verts}
    order, prev = [verts[0]], None
    while True:
        cand = [w for w in nxt[order[-1]] if w != prev and w not in order[-2:]]
        if not cand or cand[0] == order[0]:
            break
        prev = order[-1]
        order.append(cand[0])
        if len(order) > len(verts):
            break
    n = len(order)
    B = np.array([np.array(v.co) for v in order])
    # take the saw teeth out of the cut edge
    for _ in range(8):
        B = 0.25 * np.roll(B, 1, 0) + 0.5 * B + 0.25 * np.roll(B, -1, 0)
    for v, p in zip(order, B):
        v.co = Vector(p)
    Bh = (B - np.array(HEAD)) @ Hm
    # each edge point goes back and a little down, and in towards the middle
    # at the sides, to where today's body is
    side = np.clip(Bh[:, 2] / 0.06, -1, 1)
    Dh = np.c_[-np.ones(n), -0.3 * np.ones(n), -0.45 * side]
    Dh /= np.linalg.norm(Dh, axis=1)[:, None]
    Dw = Dh @ Hm.T
    dist = np.zeros(n)
    for i in range(n):
        q, nn, _, _ = tree.find_nearest(Vector(B[i]), 0.3)
        if q is not None and np.dot(B[i] - np.array(q), np.array(nn)) < 0:
            dist[i] = 0.008          # already inside today's neck
            continue
        hit, _, _, d = tree.ray_cast(Vector(B[i]), Vector(Dw[i]), 0.15)
        dist[i] = (d + 0.006) if hit is not None else 0.06
    for _ in range(6):
        dist = 0.25 * np.roll(dist, 1) + 0.5 * dist + 0.25 * np.roll(dist, -1)
    fl = bm.verts.layers.float.get('neckflat')
    for v in order:
        v[fl] = 0.6
    # Shading: the skirt's normals turn from the head's at the cut to today's
    # body's where it ends, so the light runs on through the join instead of
    # breaking in a crease.
    bm.normal_update()
    n_head = np.array([np.array(v.normal) for v in order])
    n_body = np.zeros((n, 3))
    for i in range(n):
        q, nn, _, _ = tree.find_nearest(Vector(B[i] + Dw[i] * dist[i]), 0.3)
        n_body[i] = np.array(nn) if q is not None else n_head[i]
    first = len(bm.verts)
    blend = []
    prev_ring = order
    for frac in (0.3, 0.6, 1.0):
        ring = []
        for i in range(n):
            v = bm.verts.new(Vector(B[i] + Dw[i] * dist[i] * frac))
            v[fl] = 0.6 + 0.4 * min(frac / 0.6, 1.0)
            ring.append(v)
            t = min(frac / 0.6, 1.0)   # all body by where it starts to cross
            w = t * t * (3 - 2 * t)
            nv = (1 - w) * n_head[i] + w * n_body[i]
            blend.append(nv / (np.linalg.norm(nv) or 1.0))
        for i in range(n):
            j = (i + 1) % n
            try:
                bm.faces.new((prev_ring[i], prev_ring[j], ring[j], ring[i]))
            except ValueError:
                pass
        prev_ring = ring
    bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if len(f.verts) > 3])
    bm.normal_update()
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    bm.to_mesh(o.data)
    bm.free()
    for p in o.data.polygons:
        p.use_smooth = True
    o.data.update()
    vn = np.array([np.array(v.normal) for v in o.data.vertices])
    vn[first:first + len(blend)] = np.array(blend)
    meet_body(o, body, vn)
    print('SKIRT loop %d verts, length %.1f..%.1f cm (mean %.1f)' % (n, dist.min() * 100, dist.max() * 100, dist.mean() * 100))


def meet_body(o, body, vn):
    # Wherever the new head's skin comes within 1.5 cm of today's skin (the
    # skirt's end, and the back of the neck, where today's nape rises into
    # the new head), it takes on today's skin there: its colour, read off the
    # nearest point of today's skin ('body_col', shown by 'neckflat'), and
    # its normal, eased in to all of it where they touch. The two surfaces
    # then cross with nothing to tell them apart, instead of in a line stepped
    # like today's triangles. The skirt, and the head's skin above the cut
    # ('neckflat' already), take today's nearest colour too.
    from mathutils.bvhtree import BVHTree
    from mathutils.interpolate import poly_3d_calc
    bm_ = body.data
    nv = len(bm_.vertices)
    BP = coords(body)
    tris = [tuple(p.vertices) for p in bm_.polygons if p.material_index == 0]
    on_skin = np.unique(np.array(tris).ravel())
    BC = np.zeros(nv * 4, np.float32)
    bm_.color_attributes['rider_col'].data.foreach_get('color', BC)
    BC = BC.reshape(-1, 4)[:, :3]
    BN = np.zeros(nv * 3, np.float32)
    bm_.attributes['n_rest'].data.foreach_get('vector', BN)
    BN = BN.reshape(-1, 3)
    mean_col = BC[on_skin].mean(axis=0)
    tree = BVHTree.FromPolygons([tuple(p) for p in BP], tris)

    def sample(p, reach):
        q, nn, fi, _ = tree.find_nearest(Vector(p), reach)
        if q is None:
            return None
        t = tris[fi]
        w = np.array(poly_3d_calc([Vector(BP[i]) for i in t], q))
        n = (w[:, None] * BN[list(t)]).sum(axis=0)
        return (float(np.dot(p - np.array(q), np.array(nn))),
                (w[:, None] * BC[list(t)]).sum(axis=0), n / (np.linalg.norm(n) or 1.0))

    me = o.data
    P = coords(o)
    flat = np.zeros(len(P), np.float32)
    me.attributes['neckflat'].data.foreach_get('value', flat)
    col = np.tile(mean_col, (len(P), 1)).astype(np.float32)
    touched = 0
    for i, p in enumerate(P):
        hit = sample(p, 0.015 if flat[i] <= 0 else 0.2)
        if hit is None:
            continue
        d, c, n = hit
        col[i] = c
        t = min(max(1.0 - d / 0.015, 0.0), 1.0)
        w = t * t * (3 - 2 * t)
        if w > 0:
            touched += 1
            flat[i] = max(flat[i], w)
            m = (1 - w) * vn[i] + w * n
            vn[i] = m / (np.linalg.norm(m) or 1.0)
    me.attributes['neckflat'].data.foreach_set('value', flat)
    me.color_attributes.new('body_col', 'FLOAT_COLOR', 'POINT').data.foreach_set(
        'color', np.c_[col, np.ones(len(col))].astype(np.float32).ravel())
    me.normals_split_custom_set_from_vertices([tuple(x) for x in vn])
    print('MEET %d head vertices within 1.5 cm of today skin' % touched)


def under_helmet(o):
    # Helmet hair: what the helmet covers is pressed flat inside its shell
    # (above the rim, nothing pokes through); what hangs below the rim
    # follows on from it, eased in over the first 2 cm below the rim.
    P = coords(o)
    c = on(-0.012, 0.036, 0.0)
    rad = np.array([0.143, 0.092, 0.104]) * 0.86
    for i, p in enumerate(P):
        f, u, r = to_head(p)
        below = (0.12 * f - 0.012) - (u + 0.006)
        k = 1.0 - min(max(below / 0.02, 0.0), 1.0)
        if k <= 0:
            continue
        q = np.array([f + 0.012, u - 0.036, r])
        e = math.sqrt(((q / rad) ** 2).sum())
        if e > 1.0:
            s = 1.0 + (1.0 / e - 1.0) * k
            q = q * s
            P[i] = np.array(c + HF * float(q[0]) + HU * float(q[1]) + HR * float(q[2]))
    o.data.vertices.foreach_set('co', P.ravel())
    o.data.update()


def drape_hair(o, u0=-0.07, angle=0.95):
    # The hair asset hangs straight down, as on someone standing; a rider
    # leans over the bars, so that would go through the chest. Below the
    # jaw, swing it back about the nape onto the back, eased in over 6 cm.
    P = coords(o)
    H = np.array([to_head(p) for p in P])
    d = np.clip((u0 - H[:, 1]) / 0.06, 0, 1)
    a = angle * d * d * (3 - 2 * d)
    pf, pu = -0.06, u0
    f, u = H[:, 0] - pf, H[:, 1] - pu
    fn = f * np.cos(a) + u * np.sin(a)
    un = -f * np.sin(a) + u * np.cos(a)
    df, du = fn - f, un - u
    P += np.outer(df, np.array(HF)) + np.outer(du, np.array(HU))
    o.data.vertices.foreach_set('co', P.ravel())
    o.data.update()


def fade_nape(o, body):
    # Draped back, the hair runs on down into today's neck, and ends where it
    # goes in, in a hard edge stepped like the neck's triangles. Real hair
    # thins out at the nape: so the hair fades out ('hair_fade' times the
    # picture's own transparency) over the last 1.5 cm before it reaches
    # today's neck, and is gone 2 mm off it.
    from mathutils.bvhtree import BVHTree
    tree = BVHTree.FromObject(body, bpy.context.evaluated_depsgraph_get())
    fade = np.ones(len(o.data.vertices), dtype=np.float32)
    for i, p in enumerate(coords(o)):
        q, nn, _, _ = tree.find_nearest(Vector(p), 0.03)
        if q is None:
            continue
        d = float(np.dot(p - np.array(q), np.array(nn)))
        fade[i] = min(max((d - 0.002) / 0.015, 0.0), 1.0)
    at = o.data.attributes.new('hair_fade', 'FLOAT', 'POINT')
    at.data.foreach_set('value', fade)


def make_bun(colour, helmet):
    # A bun low at the back of the head, under the helmet's rim: our own.
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=20, v_segments=12, radius=1.0)
    for v in bm.verts:
        v.co = Vector((v.co.x * 0.046, v.co.y * 0.042, v.co.z * 0.04))
    # a band of hair gathered into it from the back of the skull
    me = bpy.data.meshes.new('bun')
    bm.to_mesh(me)
    bm.free()
    o = bpy.data.objects.new('hair', me)
    bpy.context.collection.objects.link(o)
    c = on(-0.138, -0.058, 0.0) if helmet else on(-0.14, -0.025, 0.0)
    R = Matrix(((HF.x, HU.x, HR.x), (HF.y, HU.y, HR.y), (HF.z, HU.z, HR.z))).to_4x4()
    o.data.transform(Matrix.Translation(c) @ R)
    m = principled('bun', colour, 0.5, **{'Coat Weight': 0.2})
    nt = m.node_tree
    wv = nt.nodes.new('ShaderNodeTexWave')
    wv.wave_type = 'RINGS'
    wv.inputs['Scale'].default_value = 60.0
    wv.inputs['Distortion'].default_value = 6.0
    bump = nt.nodes.new('ShaderNodeBump')
    bump.inputs['Strength'].default_value = 0.5
    nt.links.new(wv.outputs['Fac'], bump.inputs['Height'])
    nt.links.new(bump.outputs['Normal'], nt.nodes['Principled BSDF'].inputs['Normal'])
    o.data.materials.append(m)
    for p in o.data.polygons:
        p.use_smooth = True
    return o


def make_beard(head, kind, colour):
    # Shells over the beard (or moustache) area, rising from the skin at the
    # edges to their full depth inside, broken into strands by a noise in
    # their transparency: our own. A full beard is two shells, deeper at
    # the chin.
    attr = {'short': 'beard', 'full': 'beard', 'moustache': 'tache'}[kind]
    a = head.data.attributes[attr].data
    w = np.zeros(len(a), np.float32)
    a.foreach_get('value', w)
    layers = {'short': [0.0035], 'full': [0.003, 0.006, 0.009, 0.012], 'moustache': [0.002, 0.004, 0.006]}[kind]
    m = beard_material(colour, {'short': (0.55, 0.85), 'full': (0.5, 0.85), 'moustache': (0.45, 0.8)}[kind])
    parts = []
    for li, th in enumerate(layers):
        bm = bmesh.new()
        bm.from_mesh(head.data)
        lay = bm.verts.layers.float.new('bw')
        for v in bm.verts:
            v[lay] = float(w[v.index])
        drop = [f for f in bm.faces if max(w[v.index] for v in f.verts) < 0.04]
        bmesh.ops.delete(bm, geom=drop, context='FACES_ONLY')
        bmesh.ops.delete(bm, geom=[v for v in bm.verts if not v.link_faces], context='VERTS')
        bm.normal_update()
        for v in bm.verts:
            f, u, r = to_head(v.co)
            extra = 1.0
            if kind == 'full':
                extra = 1.0 + 1.0 * max(0.0, min(1.0, (-u - 0.07) / 0.05))
            v.co = v.co + v.normal * (0.0006 + th * extra * v[lay])
        me = bpy.data.meshes.new('beard')
        bm.to_mesh(me)
        bm.free()
        o = bpy.data.objects.new('beard', me)
        bpy.context.collection.objects.link(o)
        o.data.materials.append(m)
        for p in o.data.polygons:
            p.use_smooth = True
        parts.append(o)
    if len(parts) > 1:
        bpy.ops.object.select_all(action='DESELECT')
        for o in parts:
            o.select_set(True)
        bpy.context.view_layer.objects.active = parts[0]
        bpy.ops.object.join()
    return parts[0]


def beard_material(colour, levels):
    m = principled('beard', tuple(c * 0.8 for c in colour), 0.9, **{'Sheen Weight': 0.15})
    nt = m.node_tree
    b = nt.nodes['Principled BSDF']
    tc = nt.nodes.new('ShaderNodeTexCoord')
    nz = nt.nodes.new('ShaderNodeTexNoise')
    nz.inputs['Scale'].default_value = 700.0
    nz.inputs['Detail'].default_value = 4.0
    nt.links.new(tc.outputs['Object'], nz.inputs['Vector'])
    at = nt.nodes.new('ShaderNodeAttribute')
    at.attribute_name = 'bw'
    # Strands: opaque where the noise is above a level that rises towards
    # the edges, so the beard thins out onto the skin.
    lvl = nt.nodes.new('ShaderNodeMapRange')
    lvl.inputs['From Min'].default_value = 0.0
    lvl.inputs['From Max'].default_value = 1.0
    lvl.inputs['To Min'].default_value = levels[1]
    lvl.inputs['To Max'].default_value = levels[0]
    nt.links.new(at.outputs['Fac'], lvl.inputs['Value'])
    sub = nt.nodes.new('ShaderNodeMath')
    sub.operation = 'SUBTRACT'
    nt.links.new(nz.outputs['Fac'], sub.inputs[0])
    nt.links.new(lvl.outputs['Result'], sub.inputs[1])
    sh = nt.nodes.new('ShaderNodeMath')
    sh.operation = 'MULTIPLY'
    sh.use_clamp = True
    sh.inputs[1].default_value = 12.0
    nt.links.new(sub.outputs['Value'], sh.inputs[0])
    nt.links.new(sh.outputs['Value'], b.inputs['Alpha'])
    bump = nt.nodes.new('ShaderNodeBump')
    bump.inputs['Strength'].default_value = 1.0
    bump.inputs['Distance'].default_value = 0.004
    nz.inputs['Detail'].default_value = 8.0
    nt.links.new(nz.outputs['Fac'], bump.inputs['Height'])
    nt.links.new(bump.outputs['Normal'], b.inputs['Normal'])
    # lighter and darker hairs
    mix = nt.nodes.new('ShaderNodeMix')
    mix.data_type = 'RGBA'
    mix.inputs['A'].default_value = (*[c * 0.45 for c in colour], 1)
    mix.inputs['B'].default_value = (*[min(1.0, c * 1.5) for c in colour], 1)
    n2 = nt.nodes.new('ShaderNodeTexNoise')
    n2.inputs['Scale'].default_value = 1400.0
    nt.links.new(tc.outputs['Object'], n2.inputs['Vector'])
    nt.links.new(n2.outputs['Fac'], mix.inputs['Factor'])
    nt.links.new(mix.outputs['Result'], b.inputs['Base Color'])
    return m


def frame_matrix():
    return Matrix(((HF.x, HU.x, HR.x), (HF.y, HU.y, HR.y), (HF.z, HU.z, HR.z))).to_4x4()


def tube(bm, a, b, r, n=8):
    d = (b - a)
    m = bmesh.ops.create_cone(bm, cap_ends=True, segments=n, radius1=r, radius2=r, depth=d.length)
    rot = Vector((0, 0, 1)).rotation_difference(d.normalized()).to_matrix().to_4x4()
    bmesh.ops.transform(bm, matrix=Matrix.Translation((a + b) / 2) @ rot, verts=m['verts'])


def make_glasses(kind, tint, eye_r, eye_l):
    # Our own glasses: a wraparound sports lens, or round frames.
    fr = principled('frame', (0.02, 0.02, 0.022), 0.35, **{'Coat Weight': 0.4})
    lm = lens_material(tint)
    out = {}
    er, el = Vector(to_head(eye_r)), Vector(to_head(eye_l))
    em = (er + el) / 2
    F = frame_matrix()
    if kind == 'wrap':
        bm = bmesh.new()
        bmesh.ops.create_uvsphere(bm, u_segments=64, v_segments=32, radius=1.0)
        rf, ru, rr = 0.11, 0.07, 0.094
        cf = em.x + 0.022 - rf
        for v in bm.verts:
            v.co = Vector((cf + v.co.x * rf, em.y + 0.004 + v.co.y * ru, v.co.z * rr))
        bad = []
        for v in bm.verts:
            f, u, r = v.co
            du = u - (em.y + 0.004)
            top = 0.03 - 0.008 * (abs(r) / rr)
            low = -0.03 + 0.01 * (abs(r) / rr)
            nose = abs(r) < 0.014 and du < -0.006 + 0.6 * abs(r)
            if du > top or du < low or f < em.x - 0.065 or nose:
                bad.append(v)
        bmesh.ops.delete(bm, geom=bad, context='VERTS')
        me = bpy.data.meshes.new('lens')
        bm.to_mesh(me)
        bm.free()
        o = bpy.data.objects.new('lens', me)
        bpy.context.collection.objects.link(o)
        s = o.modifiers.new('t', 'SOLIDIFY')
        s.thickness = 0.0022
        o.data.materials.append(lm)
        lens = bake(o, 'lens')
        lens.data.materials.append(lm)
        bpy.data.objects.remove(o)
        # top bar and arms
        bm = bmesh.new()
        pts = []
        for i in range(25):
            t = -1 + 2 * i / 24
            ang = t * 1.05
            pts.append(Vector((cf + rf * math.cos(ang) * 1.01, em.y + 0.034 - 0.008 * abs(math.sin(ang)),
                               rr * math.sin(ang) * 1.01)))
        for a, b in zip(pts, pts[1:]):
            tube(bm, a, b, 0.0028, 6)
        for sgn in (1, -1):
            a = pts[0 if sgn < 0 else -1]
            tube(bm, a, Vector((em.x - 0.1, em.y + 0.012, sgn * 0.077)), 0.0025, 6)
        me = bpy.data.meshes.new('frame')
        bm.to_mesh(me)
        bm.free()
        fo = bpy.data.objects.new('frame', me)
        bpy.context.collection.objects.link(fo)
        fo.data.materials.append(fr)
        out = {'lens': lens, 'frame': fo}
    else:
        bm = bmesh.new()
        lb = bmesh.new()
        rad = 0.022
        cs = []
        for e in (er, el):
            c = Vector((e.x + 0.02, e.y, e.z * 1.05))
            cs.append(c)
            ring = []
            for i in range(33):
                a = 2 * math.pi * i / 32
                ring.append(c + Vector((0, math.sin(a) * rad, math.cos(a) * rad)))
            for a, b in zip(ring, ring[1:]):
                tube(bm, a, b, 0.0016, 6)
            m = bmesh.ops.create_circle(lb, cap_ends=True, segments=32, radius=rad)
            rot = Vector((0, 0, 1)).rotation_difference(Vector((1, 0, 0))).to_matrix().to_4x4()
            bmesh.ops.transform(lb, matrix=Matrix.Translation(c) @ rot, verts=m['verts'])
        a, b = cs[0] + Vector((0, 0.006, -rad)), cs[1] + Vector((0, 0.006, rad))
        mid = (a + b) / 2 + Vector((0.004, 0.004, 0))
        tube(bm, a, mid, 0.0015, 6)
        tube(bm, mid, b, 0.0015, 6)
        for c, sgn in ((cs[0], 1), (cs[1], -1)):
            p0 = c + Vector((0, 0.004, sgn * rad))
            tube(bm, p0, Vector((em.x - 0.1, em.y + 0.008, sgn * 0.077)), 0.0016, 6)
        me = bpy.data.meshes.new('frame')
        bm.to_mesh(me)
        bm.free()
        fo = bpy.data.objects.new('frame', me)
        bpy.context.collection.objects.link(fo)
        fo.data.materials.append(fr)
        me2 = bpy.data.meshes.new('lens')
        lb.to_mesh(me2)
        lb.free()
        lo = bpy.data.objects.new('lens', me2)
        bpy.context.collection.objects.link(lo)
        lo.data.materials.append(lm)
        out = {'lens': lo, 'frame': fo}
    # The parts were made in the head's own (f, u, r) terms: place them.
    for o in out.values():
        o.data.transform(Matrix.Translation(HEAD) @ F)
    return out


# ---------------------------------------------------------------------------
# A rider

def rider(r):
    kind = r.get('kind', 'new')
    kit = [tuple(c) for c in r.get('kit', KIT)]
    head_spec = r.get('head', {})
    helmet = r.get('helmet', True)
    lod = r.get('lod', 'full')
    tone = TONES.get(head_spec.get('tone', 't3')) if kind == 'new' or 'tone' in head_spec else None
    which = 'full' if lod == 'full' else 'coarse'
    objs = []
    size = r.get('size', 1.0)
    build = r.get('build', 0.0)
    info = {'kind': kind, 'lod': lod, 'size': size, 'build': build}
    head_parts = []
    if kind == 'today':
        body, n, _ = load_today(which, kit, tone=tone, build=build)
        objs.append(body)
        info['tris'] = n
    else:
        body, n, dropped = load_today(which, kit, tone=tone, strip_head=(lod != 'far'),
                                      hair_col=HAIR.get(head_spec.get('hair_col', 'dark')), build=build)
        objs.append(body)
        info['body_tris'] = n
        if not helmet:
            strip_helmet(body)
            info['body_tris'] = tris(body)
        if lod != 'far':
            parts, counts, tex = make_head(head_spec, helmet, lod, body)
            head_parts = list(parts.values())
            objs += head_parts
            info['head_tris'] = counts
            info['skin_texture'] = tex
        info['tris'] = info['body_tris'] + sum(info.get('head_tris', {}).values())
    if JOB.get('dump'):
        # geometry near the neck, in the head frame, for checking the join
        def hf_coords(o):
            P = coords(o) - np.array(HEAD)
            return np.c_[P @ np.array(HF), P @ np.array(HU), P @ np.array(HR)]
        tri = lambda o: np.array([list(p.vertices) for p in o.data.polygons if len(p.vertices) == 3])
        np.savez(os.path.splitext(JOB['out'])[0] + '.npz', body=hf_coords(body), body_tri=tri(body),
                 head=hf_coords(parts['head']) if head_parts else np.zeros((0, 3)),
                 head_tri=tri(parts['head']) if head_parts else np.zeros((0, 3)))
    apply_size(body, head_parts, size)
    if r.get('bike', True):
        objs.append(load_bike(size))
    off = Vector(r.get('offset', (0, 0, 0)))
    yaw = r.get('yaw', 0.0)
    if r.get('pivot') == 'head':
        # `offset` is where the head goes; turn about the head.
        M = Matrix.Translation(off) @ Matrix.Rotation(yaw, 4, 'Z') @ Matrix.Translation(-HEAD)
    else:
        M = Matrix.Translation(off) @ Matrix.Rotation(yaw, 4, 'Z')
    for o in objs:
        o.matrix_world = M @ o.matrix_world
    STATS['riders'].append(info)
    return objs


def strip_helmet(body):
    # Without a helmet (the Settings preview): take the shell away. Helmet
    # vertices are the glossy and dark ones rigid to the head above the brow.
    me = body.data
    P = coords(body)
    cols = np.zeros(len(P) * 4, np.float32)
    me.attributes['rider_col'].data.foreach_get('color', cols)
    drop = np.zeros(len(P), bool)
    mats = np.zeros(len(me.polygons), np.int32)
    me.polygons.foreach_get('material_index', mats)
    vmat = np.full(len(P), 1, np.int32)
    for p, mi in zip(me.polygons, mats):
        for vi in p.vertices:
            vmat[vi] = mi
    for i, p in enumerate(P):
        f, u, r = to_head(p)
        e = ((f + 0.012) / 0.16) ** 2 + ((u - 0.036) / 0.11) ** 2 + (r / 0.12) ** 2
        if e < 1.3 and vmat[i] in (2, 3) and (u + 0.006) > 0.12 * f - 0.02:
            drop[i] = True
    delete_verts(body, drop)


# ---------------------------------------------------------------------------
# Scene, camera, render

def setup(job):
    sc = bpy.context.scene
    sc.render.engine = 'CYCLES'
    prefs = bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type = 'HIP'
    prefs.get_devices()
    for d in prefs.devices:
        d.use = d.type == 'HIP' and '(TM) Graphics' not in d.name
    sc.cycles.device = 'GPU'
    sc.cycles.samples = job.get('samples', 96)
    sc.cycles.use_denoising = True
    sc.cycles.denoising_use_gpu = True
    sc.render.resolution_x, sc.render.resolution_y = job.get('res', (1280, 720))
    sc.render.resolution_percentage = 100
    sc.render.film_transparent = False
    sc.view_settings.view_transform = 'AgX'
    try:
        sc.view_settings.look = 'AgX - Medium High Contrast'
    except TypeError:
        pass
    sc.view_settings.exposure = job.get('exposure', -0.4)
    sc.render.image_settings.file_format = 'PNG'
    w = bpy.data.worlds.new('w')
    sc.world = w
    w.use_nodes = True
    bg = w.node_tree.nodes['Background']
    studio = job.get('ground') == 'studio'
    bg.inputs['Color'].default_value = (0.42, 0.42, 0.44, 1) if studio else (0.55, 0.68, 0.9, 1)
    bg.inputs['Strength'].default_value = 0.55 if studio else 0.9
    sun = bpy.data.objects.new('sun', bpy.data.lights.new('sun', 'SUN'))
    sc.collection.objects.link(sun)
    sun.rotation_euler = (math.radians(50), 0, math.radians(job.get('sun_rot', 140)))
    sun.data.energy = 3.2 if studio else 4.0
    sun.data.angle = math.radians(3 if studio else 1)
    sun.data.color = (1.0, 0.97, 0.93)
    if studio:
        key = bpy.data.objects.new('fill', bpy.data.lights.new('fill', 'AREA'))
        key.data.energy = 300
        key.data.size = 3
        key.location = (3, 4, 2.5)
        key.rotation_euler = Vector((-3, -4, -1.5)).to_track_quat('-Z', 'Y').to_euler()
        sc.collection.objects.link(key)
    # ground
    bm = bmesh.new()
    bmesh.ops.create_grid(bm, x_segments=1, y_segments=1, size=400)
    me = bpy.data.meshes.new('ground')
    bm.to_mesh(me)
    bm.free()
    g = bpy.data.objects.new('ground', me)
    sc.collection.objects.link(g)
    if studio:
        g.data.materials.append(principled('floor', (0.3, 0.3, 0.31), 0.8))
    else:
        m = principled('road', (0.09, 0.09, 0.095), 0.85)
        nt = m.node_tree
        nz = nt.nodes.new('ShaderNodeTexNoise')
        nz.inputs['Scale'].default_value = 60
        bump = nt.nodes.new('ShaderNodeBump')
        bump.inputs['Strength'].default_value = 0.2
        nt.links.new(nz.outputs['Fac'], bump.inputs['Height'])
        nt.links.new(bump.outputs['Normal'], nt.nodes['Principled BSDF'].inputs['Normal'])
        g.data.materials.append(m)
        for sgn in (1, -1):
            bm = bmesh.new()
            bmesh.ops.create_grid(bm, x_segments=1, y_segments=1, size=200)
            me = bpy.data.meshes.new('grass')
            bm.to_mesh(me)
            bm.free()
            gr = bpy.data.objects.new('grass', me)
            gr.location = (0, sgn * 203.5, 0.01)
            gr.data.materials.append(principled('grass', (0.08, 0.16, 0.04), 0.9))
            sc.collection.objects.link(gr)
        # centre line
        bm = bmesh.new()
        for i in range(-20, 120):
            bmesh.ops.create_grid(bm, x_segments=1, y_segments=1, size=1)
        me = bpy.data.meshes.new('line')
        bm2 = bmesh.new()
        for i in range(-10, 60):
            v = [bm2.verts.new((i * 4.0 + dx, -1.6 + dy, 0.005)) for dx, dy in ((0, -0.05), (2, -0.05), (2, 0.05), (0, 0.05))]
            bm2.faces.new(v)
        bm2.to_mesh(me)
        bm2.free()
        bm.free()
        ln = bpy.data.objects.new('line', me)
        ln.data.materials.append(principled('paint', (0.8, 0.8, 0.78), 0.6))
        sc.collection.objects.link(ln)


def camera(c):
    cam = bpy.data.objects.new('cam', bpy.data.cameras.new('cam'))
    bpy.context.scene.collection.objects.link(cam)
    bpy.context.scene.camera = cam
    loc, look = Vector(c['loc']), Vector(c['look'])
    cam.location = loc
    cam.rotation_euler = (look - loc).to_track_quat('-Z', 'Y').to_euler()
    if c.get('ortho'):
        cam.data.type = 'ORTHO'
        cam.data.ortho_scale = c['ortho']
    else:
        cam.data.sensor_fit = 'VERTICAL'
        cam.data.angle = c.get('vfov', math.radians(30))
    cam.data.clip_start = 0.05
    cam.data.clip_end = 2000


def main():
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o)
    setup(JOB)
    for r in JOB['riders']:
        rider(r)
    camera(JOB['camera'])
    if JOB.get('border'):
        sc = bpy.context.scene
        sc.render.use_border = True
        sc.render.use_crop_to_border = True
        sc.render.border_min_x, sc.render.border_min_y, sc.render.border_max_x, sc.render.border_max_y = JOB['border']
    STATS['head'] = list(HEAD)
    STATS['build_s'] = round(time.time() - T0, 1)
    if JOB.get('blend'):
        bpy.ops.wm.save_as_mainfile(filepath=JOB['blend'])
    bpy.context.scene.render.filepath = JOB['out']
    t = time.time()
    if not JOB.get('no_render'):
        bpy.ops.render.render(write_still=True)
    STATS['render_s'] = round(time.time() - t, 1)
    json.dump(STATS, open(os.path.splitext(JOB['out'])[0] + '.json', 'w'), indent=1)
    print('RIDER stats', json.dumps(STATS))


main()
