"""Make PedalMate's material textures with the local image model.

  python make_textures.py <out dir> [--comfy http://127.0.0.1:8188] [--only name,name...]
                           [--config kits.json] [--from-raw]

Needs ComfyUI running with FLUX.2 [klein] 4B (files in materials.json). For
each material and style it asks ComfyUI for a picture of the config's size
(materials.json 1024, kits.json 2048); a material marked "hero" is then
doubled by the config's upscale model (kits.json: Real-ESRGAN x2, 4096).
  tiling ones: made to tile, plus height, normal and roughness maps worked
    out from the picture;
  leaves (tile false): the white background turned into transparency, with
    normal and roughness maps from the picture too.
--from-raw works over the pictures already in <out dir> (<name>-<style>-raw.png)
again without the image model, after a change to the steps below. A
material with "turn": true is given a quarter turn first (grain the model
drew across that should run along). A leaf with "fill": true has the
patches its cut-out left inside it filled (a glossy leaf's shine).
Writes <name>-<style>-albedo|height|normal|rough|orm.png: albedo is sRGB
(with alpha for leaves); normal is tangent space, +Y up (OpenGL, as glTF
wants); orm packs occlusion (R), roughness (G) and metallic (B), as glTF's
occlusion and metallic-roughness textures read them. Per material a
manifest (<name>-<style>.json) holds the prompt, seed, model and licence.
"""

import json
import os
import sys
import time
import urllib.request

import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
argv = sys.argv[1:]
CONFIG = argv[argv.index('--config') + 1] if '--config' in argv else 'materials.json'
CFG = json.load(open(os.path.join(HERE, CONFIG), encoding='utf-8'))
OUT = argv[0]
COMFY = argv[argv.index('--comfy') + 1] if '--comfy' in argv else 'http://127.0.0.1:8188'
ONLY = set(argv[argv.index('--only') + 1].split(',')) if '--only' in argv else None
FROM_RAW = '--from-raw' in argv
os.makedirs(OUT, exist_ok=True)


def graph(prompt, seed, size, steps, upscale=None):
    """ComfyUI API graph: the 'FLUX.2 Klein 4B Distilled' text-to-image
    template, plus an upscale model after it when `upscale` names one."""
    g = {
        '1': {'class_type': 'UNETLoader', 'inputs': {'unet_name': 'flux-2-klein-4b-fp8.safetensors', 'weight_dtype': 'default'}},
        '2': {'class_type': 'CLIPLoader', 'inputs': {'clip_name': 'qwen_3_4b.safetensors', 'type': 'flux2', 'device': 'default'}},
        '3': {'class_type': 'VAELoader', 'inputs': {'vae_name': 'flux2-vae.safetensors'}},
        '4': {'class_type': 'CLIPTextEncode', 'inputs': {'clip': ['2', 0], 'text': prompt}},
        '5': {'class_type': 'ConditioningZeroOut', 'inputs': {'conditioning': ['4', 0]}},
        '6': {'class_type': 'CFGGuider', 'inputs': {'model': ['1', 0], 'positive': ['4', 0], 'negative': ['5', 0], 'cfg': 1.0}},
        '7': {'class_type': 'Flux2Scheduler', 'inputs': {'steps': steps, 'width': size, 'height': size}},
        '8': {'class_type': 'KSamplerSelect', 'inputs': {'sampler_name': 'euler'}},
        '9': {'class_type': 'RandomNoise', 'inputs': {'noise_seed': seed}},
        '10': {'class_type': 'EmptyFlux2LatentImage', 'inputs': {'width': size, 'height': size, 'batch_size': 1}},
        '11': {'class_type': 'SamplerCustomAdvanced', 'inputs': {'noise': ['9', 0], 'guider': ['6', 0], 'sampler': ['8', 0], 'sigmas': ['7', 0], 'latent_image': ['10', 0]}},
        '12': {'class_type': 'VAEDecode', 'inputs': {'samples': ['11', 0], 'vae': ['3', 0]}},
        '13': {'class_type': 'SaveImage', 'inputs': {'images': ['12', 0], 'filename_prefix': 'pedalmate'}},
    }
    if upscale:
        g['14'] = {'class_type': 'UpscaleModelLoader', 'inputs': {'model_name': upscale}}
        g['15'] = {'class_type': 'ImageUpscaleWithModel', 'inputs': {'upscale_model': ['14', 0], 'image': ['12', 0]}}
        g['13']['inputs']['images'] = ['15', 0]
    return g


def call(path, data=None):
    req = urllib.request.Request(COMFY + path, data=json.dumps(data).encode() if data else None,
                                 headers={'Content-Type': 'application/json'})
    with urllib.request.urlopen(req, timeout=600) as r:
        return r.read()


def generate(prompt, seed, hero=False):
    m = CFG['model']
    up = CFG['upscale']['file'] if hero else None
    pid = json.loads(call('/prompt', {'prompt': graph(prompt, seed, m['size'], m['steps'], up)}))['prompt_id']
    t0 = time.time()
    while True:
        h = json.loads(call('/history/' + pid))
        if pid in h:
            st = h[pid].get('status', {})
            if st.get('status_str') == 'error':
                raise RuntimeError(json.dumps(st)[:2000])
            imgs = [i for o in h[pid]['outputs'].values() for i in o.get('images', [])]
            if imgs:
                i = imgs[0]
                q = f"/view?filename={urllib.request.quote(i['filename'])}&subfolder={urllib.request.quote(i['subfolder'])}&type={i['type']}"
                path = os.path.join(OUT, '_raw.png')
                open(path, 'wb').write(call(q))
                return Image.open(path).convert('RGB'), time.time() - t0
        time.sleep(0.5)


# ---------------------------------------------------------------- maps

def blur_wrap(a, sigma):
    """Gaussian blur that wraps round the edges (so tiles stay seamless)."""
    h, w = a.shape
    fy = np.fft.fftfreq(h)[:, None]
    fx = np.fft.fftfreq(w)[None, :]
    g = np.exp(-2 * (np.pi * sigma) ** 2 * (fx ** 2 + fy ** 2))
    return np.real(np.fft.ifft2(np.fft.fft2(a) * g))


def wrap_cut(t, band):
    """Make the columns of `t` wrap round: its last `band` columns are laid
    over its first ones and joined along the path down the overlap where the
    two differ least (as in image quilting), with a few pixels of feather.
    The path starts and ends on the same column, so the rows wrap too. Every
    column of the picture is used once, so nothing repeats; the result is
    `band` columns narrower."""
    h, w, _ = t.shape
    m = w - band
    a, b = t[:, m:], t[:, :band]          # a sits left of the cut, b right
    err = ((a - b) ** 2).sum(2)
    start = int(np.argmin(err.sum(0)[band // 4: 3 * band // 4])) + band // 4
    cost = np.full(band, np.inf)
    cost[start] = err[0, start]
    back = np.zeros((h, band), dtype=np.int32)
    for y in range(1, h):
        left = np.concatenate([[np.inf], cost[:-1]])
        right = np.concatenate([cost[1:], [np.inf]])
        stack = np.stack([left, cost, right])
        k = np.argmin(stack, 0)
        back[y] = np.arange(band) + k - 1
        cost = stack[k, np.arange(band)] + err[y]
    path = np.empty(h, dtype=np.int32)
    path[-1] = start
    for y in range(h - 1, 0, -1):
        path[y - 1] = back[y, path[y]]
    x = np.arange(band)[None, :]
    feather = max(2.0, band / 64)
    k = np.clip((x - path[:, None]) / feather + 0.5, 0, 1)[..., None]
    out = t[:, :m].copy()
    out[:, :band] = a * (1 - k) + b * k
    return out


def make_tile(img):
    """Seamless tile: the picture's far edges are joined onto its near ones
    by a least-difference cut (columns, then rows), and the tile is sized
    back to the picture's size (an eighth is cut away, so it grows by 8/7).
    Then the large-scale light is evened out so the tile does not show as a
    repeating blotch."""
    t = np.asarray(img, dtype=np.float32) / 255
    h, w, _ = t.shape
    t = wrap_cut(t, w // 8)
    t = wrap_cut(t.transpose(1, 0, 2), h // 8).transpose(1, 0, 2)
    # sized with 7 wrapped pixels round it (8 once grown), so the edges
    # resample from their neighbours across the wrap
    p = np.pad(np.clip(t, 0, 1), ((7, 7), (7, 7), (0, 0)), mode='wrap')
    big = Image.fromarray((p * 255 + 0.5).astype(np.uint8)).resize((w + 16, h + 16), Image.LANCZOS)
    t = np.asarray(big, dtype=np.float32)[8:-8, 8:-8] / 255
    for c in range(3):
        low = blur_wrap(t[..., c], 90 * w / 1024)
        t[..., c] = t[..., c] - low + low.mean()
    return np.clip(t, 0, 1)


def maps(t, strength, rough_at=None, metal=0.0, ao=1.5):
    """Height, normal, roughness and ORM from a picture. Distances are set
    for 1024 pixels and scale with the picture, so a 4096 map has the same
    relief as a 1024 one. The normal is +Y up: rows run down the picture,
    so a rise toward the top of the picture tips the normal's green up."""
    s = t.shape[0] / 1024
    lum = t @ np.array([0.299, 0.587, 0.114], dtype=np.float32)
    hp = lum - blur_wrap(lum, 40 * s)
    height = blur_wrap(hp, 0.8 * s)
    height = (height - height.min()) / max(1e-6, np.ptp(height))
    dx = (np.roll(height, -1, 1) - np.roll(height, 1, 1)) * strength * s
    dy = (np.roll(height, -1, 0) - np.roll(height, 1, 0)) * strength * s
    n = np.dstack([-dx, dy, np.ones_like(dx)])
    n /= np.linalg.norm(n, axis=2, keepdims=True)
    rough = np.clip(0.95 - 0.3 * (height - 0.5) - 0.15 * (lum - lum.mean()), 0.3, 1.0)
    if rough_at is not None:  # the material's own roughness, varied a little by the picture
        rough = np.clip(rough_at + 0.5 * (rough - rough.mean()), 0.05, 1.0)
    # occlusion: how far each point sits below its surroundings, at three sizes
    cav = sum(w * np.maximum(0, blur_wrap(height, r * s) - height)
              for r, w in ((2, 1.0), (8, 0.7), (24, 0.45)))
    occ = np.clip(1 - ao * cav, 0.3, 1.0)
    orm = np.dstack([occ, rough, np.full_like(rough, metal)])
    return height, n * 0.5 + 0.5, rough, orm


def save(arr, path, mode='RGB'):
    a = np.clip(arr * 255 + 0.5, 0, 255).astype(np.uint8)
    Image.fromarray(a, mode if a.ndim == 3 else 'L').save(path)


def leaves_alpha(img, fill=False):
    a = np.asarray(img, dtype=np.float32) / 255
    white = a.min(axis=2)
    sat = a.max(axis=2) - white
    alpha = np.clip((0.9 - white) / 0.14 + sat * 2.5, 0, 1)
    alpha = np.where(white > 0.97, 0, alpha)
    holes = fill_holes(alpha) if fill else None  # a glossy leaf's shine, taken for background
    if holes is not None:
        alpha = np.where(holes, 1.0, alpha)
    # colour only from fully solid texels (edge ones are mixed with the white
    # backdrop), spread under the edges and the clear parts so neither the cut
    # edge nor the mipmaps fringe white
    solid = alpha > 0.97
    for ax in (0, 1):  # and a texel in from the edge
        solid &= np.roll(solid, 1, ax) & np.roll(solid, -1, ax)
    if holes is not None:
        solid &= ~holes
    return np.dstack([dilate(a, solid), alpha])


def fill_holes(alpha):
    """The clear patches the background does not reach (enclosed by the
    leaf), with the half-clear rim round them: on a glossy leaf they are its
    shine, near white, and the cut took them for background. The caller
    makes them solid and colours them from the leaf round them."""
    from scipy import ndimage
    lab, n = ndimage.label(alpha < 0.97)
    edge = np.unique(np.concatenate([lab[0], lab[-1], lab[:, 0], lab[:, -1]]))
    return (lab > 0) & ~np.isin(lab, edge)


def dilate(rgb, keep):
    """Fill the colour under clear texels from the nearest kept ones (push-pull:
    average down to one pixel, then fill each level's holes from the level
    below it)."""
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


def main():
    m = CFG['model']
    for name, mat in CFG['materials'].items():
        if ONLY and name not in ONLY:
            continue
        for style, lead in CFG['styles'].items():
            prompt = mat['prompt'][style] if 'prompt' in mat else lead + mat['what']
            hero = bool(mat.get('hero')) and 'upscale' in CFG
            base = os.path.join(OUT, f'{name}-{style}')
            if FROM_RAW:  # the picture made before, worked over again
                img = Image.open(base + '-raw.png').convert('RGB')
                old = base + '.json'
                secs = json.load(open(old, encoding='utf-8'))['seconds'] if os.path.exists(old) else 0.0
            else:
                img, secs = generate(prompt, mat['seed'], hero)
                img.save(base + '-raw.png')
            if mat.get('turn'):  # the model drew it lying the wrong way: a quarter turn
                img = img.transpose(Image.Transpose.ROTATE_90)
            strength = mat.get('strength', 6.0 if name in ('rock', 'bark') else 3.0)
            if mat['tile']:
                t = make_tile(img)
                save(t, base + '-albedo.png')
            else:
                rgba = leaves_alpha(img, mat.get('fill', False))
                save(rgba, base + '-albedo.png', 'RGBA')
                t = rgba[..., :3]
            h, n, r, orm = maps(t, strength if mat['tile'] else mat.get('strength', 4.0),
                                mat.get('rough'), mat.get('metal', 0.0), mat.get('ao', 1.5 if mat['tile'] else 0.8))
            save(h, base + '-height.png')
            save(n, base + '-normal.png')
            save(r, base + '-rough.png')
            save(orm, base + '-orm.png')
            files = {k: f'{name}-{style}-{k}.png' for k in ('albedo', 'height', 'normal', 'rough', 'orm')}
            manifest = {
                'material': name, 'style': style, 'prompt': prompt, 'seed': mat['seed'],
                'model': m['name'], 'licence': m['licence'], 'model_files': m['files'],
                'steps': m['steps'], 'cfg': m['cfg'], 'size': img.width, 'seconds': round(secs, 1),
                'upscale': CFG['upscale'] if hero else None,
                'made': time.strftime('%Y-%m-%d %H:%M'), 'files': files,
                'post': ('tiling: edges joined by a least-difference cut, low-frequency light evened; ' if mat['tile'] else 'white background to alpha; ')
                        + 'height, normal (+Y), roughness and ORM worked out from the picture',
            }
            json.dump(manifest, open(base + '.json', 'w', encoding='utf-8'), indent=1)
            print(f'{name}-{style}: {secs:.1f} s', flush=True)
    print('TEXTURES DONE', flush=True)


main()
