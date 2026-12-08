"""Make PedalMate's material textures with the local image model.

  python make_textures.py <out dir> [--comfy http://127.0.0.1:8188] [--only name]
                           [--config kits.json]

Needs ComfyUI running with FLUX.2 [klein] 4B (files in materials.json). For
each material and style it asks ComfyUI for a 1024 x 1024 picture, then:
  tiling ones (ground, rock, asphalt, bark): made to tile, plus height,
    normal and roughness maps worked out from the picture;
  leaves: the white background turned into transparency.
Writes <name>-<style>-albedo|height|normal|rough.png and, per material, a
manifest (<name>-<style>.json) with the prompt, seed, model and licence.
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
ONLY = argv[argv.index('--only') + 1] if '--only' in argv else None
os.makedirs(OUT, exist_ok=True)


def graph(prompt, seed, size, steps):
    """ComfyUI API graph: the 'FLUX.2 Klein 4B Distilled' text-to-image template."""
    return {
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


def call(path, data=None):
    req = urllib.request.Request(COMFY + path, data=json.dumps(data).encode() if data else None,
                                 headers={'Content-Type': 'application/json'})
    with urllib.request.urlopen(req, timeout=600) as r:
        return r.read()


def generate(prompt, seed):
    m = CFG['model']
    pid = json.loads(call('/prompt', {'prompt': graph(prompt, seed, m['size'], m['steps'])}))['prompt_id']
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


def make_tile(img):
    """Offset-and-blend: the picture and a copy moved by half its size, mixed
    so each edge comes from the copy's middle. Then the large-scale light
    is evened out so the tile does not show as a repeating blotch."""
    t = np.asarray(img, dtype=np.float32) / 255
    h, w, _ = t.shape
    # one direction at a time: a tent and the tent moved by half never are
    # both zero, so every pixel gets a weight
    for axis, n in ((1, w), (0, h)):
        s = np.linspace(0, 1, n, endpoint=False) + 0.5 / n
        wa = np.minimum(s, 1 - s) ** 2
        wb = np.roll(wa, n // 2)
        k = wa / (wa + wb)
        k = k[None, :, None] if axis == 1 else k[:, None, None]
        t = t * k + np.roll(t, n // 2, axis) * (1 - k)
    for c in range(3):
        low = blur_wrap(t[..., c], 90)
        t[..., c] = t[..., c] - low + low.mean()
    return np.clip(t, 0, 1)


def maps(t, strength):
    lum = t @ np.array([0.299, 0.587, 0.114], dtype=np.float32)
    hp = lum - blur_wrap(lum, 40)
    height = blur_wrap(hp, 0.8)
    height = (height - height.min()) / max(1e-6, np.ptp(height))
    dx = (np.roll(height, -1, 1) - np.roll(height, 1, 1)) * strength
    dy = (np.roll(height, -1, 0) - np.roll(height, 1, 0)) * strength
    n = np.dstack([-dx, dy, np.ones_like(dx)])
    n /= np.linalg.norm(n, axis=2, keepdims=True)
    rough = np.clip(0.95 - 0.3 * (height - 0.5) - 0.15 * (lum - lum.mean()), 0.3, 1.0)
    return height, n * 0.5 + 0.5, rough


def save(arr, path, mode='RGB'):
    a = np.clip(arr * 255 + 0.5, 0, 255).astype(np.uint8)
    Image.fromarray(a, mode if a.ndim == 3 else 'L').save(path)


def leaves_alpha(img):
    a = np.asarray(img, dtype=np.float32) / 255
    white = a.min(axis=2)
    sat = a.max(axis=2) - white
    alpha = np.clip((0.9 - white) / 0.14 + sat * 2.5, 0, 1)
    alpha = np.where(white > 0.97, 0, alpha)
    rgba = np.dstack([a, alpha])
    # spread colour under the transparent parts so mipmaps don't fringe white
    keep = alpha > 0.5
    fill = a[keep].mean(axis=0) if keep.any() else np.array([0.2, 0.35, 0.1])
    rgba[..., :3] = np.where(keep[..., None], a, fill)
    return rgba


def main():
    m = CFG['model']
    for name, mat in CFG['materials'].items():
        if ONLY and name != ONLY:
            continue
        for style, lead in CFG['styles'].items():
            prompt = mat['prompt'][style] if 'prompt' in mat else lead + mat['what']
            img, secs = generate(prompt, mat['seed'])
            base = os.path.join(OUT, f'{name}-{style}')
            img.save(base + '-raw.png')
            files = {}
            if mat['tile']:
                t = make_tile(img)
                h, n, r = maps(t, mat.get('strength', 6.0 if name in ('rock', 'bark') else 3.0))
                save(t, base + '-albedo.png')
                save(h, base + '-height.png')
                save(n, base + '-normal.png')
                save(r, base + '-rough.png')
                files = {k: f'{name}-{style}-{k}.png' for k in ('albedo', 'height', 'normal', 'rough')}
            else:
                rgba = leaves_alpha(img)
                save(rgba, base + '-albedo.png', 'RGBA')
                files = {'albedo': f'{name}-{style}-albedo.png'}
            manifest = {
                'material': name, 'style': style, 'prompt': prompt, 'seed': mat['seed'],
                'model': m['name'], 'licence': m['licence'], 'model_files': m['files'],
                'steps': m['steps'], 'cfg': m['cfg'], 'size': m['size'], 'seconds': round(secs, 1),
                'made': time.strftime('%Y-%m-%d %H:%M'), 'files': files,
                'post': 'tiling: offset-and-blend, low-frequency light evened; maps worked out from the picture' if mat['tile'] else 'white background to alpha',
            }
            json.dump(manifest, open(base + '.json', 'w', encoding='utf-8'), indent=1)
            print(f'{name}-{style}: {secs:.1f} s', flush=True)
    print('TEXTURES DONE', flush=True)


main()
