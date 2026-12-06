"""Draws the trailer's frames from the filmed shots, following the edit
(edit.py): the wide shots graded and set between bars, the words animated
in, the screens floating over the world, flashes on the hits; then puts
them together with the score. Needs numpy and Pillow.

    python3 compose.py <work dir> <out.mp4> <score.wav>
"""

import json
import math
import subprocess
import sys
from functools import lru_cache
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import edit as E  # noqa: E402
import shots as S  # noqa: E402

REPO = HERE.parents[1]
FONTS = REPO / "assets" / "fonts"
ICON = REPO / "packaging" / "icons" / "veloforge-256.png"
W, H = 1920, 1080
# The wide picture between the bars.
PIC_H = 804
TOP = (H - PIC_H) // 2
ACCENT = (240, 112, 40)


# --- easing ---------------------------------------------------------------

def clamp(x, a=0.0, b=1.0):
    return max(a, min(b, x))


def ease_out(x):
    x = clamp(x)
    return 1 - (1 - x) ** 3


def ease_in_out(x):
    x = clamp(x)
    return x * x * (3 - 2 * x)


def ramp(t, t0, t1):
    return clamp((t - t0) / (t1 - t0)) if t1 > t0 else float(t >= t0)


# --- reading the shots ------------------------------------------------------

class Clip:
    """A shot's frames, read in order through ffmpeg (reopened to jump)."""

    def __init__(self, path, size):
        self.path = path
        info = json.loads(subprocess.run(
            ["ffprobe", "-v", "error", "-select_streams", "v:0", "-count_packets", "-show_entries",
             "stream=width,height,nb_read_packets", "-of", "json", str(path)],
            capture_output=True, check=True).stdout)["streams"][0]
        self.w, self.h, self.n = info["width"], info["height"], int(info["nb_read_packets"])
        # A shot filmed at another size (a window manager resized the
        # window) is fitted to the size it should be.
        self.want = None if (self.w, self.h) == size else size
        if self.want:
            print(f"  {path.name}: {self.w}x{self.h}, fitted to {size[0]}x{size[1]}", flush=True)
        self.proc, self.next, self.last = None, None, None

    def frame(self, t):
        i = int(round(clamp(t, 0, 1e9) * E.FPS))
        i = min(i, self.n - 1)
        if self.last is not None and i == self.next - 1:
            return self.last
        if self.proc is None or i != self.next:
            self.close()
            self.proc = subprocess.Popen(
                ["ffmpeg", "-loglevel", "error", "-ss", f"{i / E.FPS:.4f}", "-i", str(self.path),
                 "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL)
            self.next = i
        size = self.w * self.h * 3
        buf = self.proc.stdout.read(size)
        if len(buf) < size:
            # Past the end: hold the last frame.
            return self.last if self.last is not None else np.zeros((self.h, self.w, 3), np.uint8)
        img = np.frombuffer(buf, np.uint8).reshape(self.h, self.w, 3)
        self.last = fit(img, self.want) if self.want else img
        self.next = i + 1
        return self.last

    def close(self):
        if self.proc:
            self.proc.stdout.close()
            self.proc.kill()
            self.proc.wait()
            self.proc = None


def fit(img, size):
    """`img` cut to the shape of `size` (from its middle) and scaled to it."""
    w, h = size
    ih, iw = img.shape[:2]
    if iw / ih > w / h:
        cw = round(ih * w / h)
        img = img[:, (iw - cw) // 2:(iw - cw) // 2 + cw]
    else:
        ch = round(iw * h / w)
        img = img[(ih - ch) // 2:(ih - ch) // 2 + ch]
    return np.asarray(Image.fromarray(img).resize((w, h), Image.LANCZOS))


# --- the look ---------------------------------------------------------------

def vignette(w, h, strength):
    y, x = np.mgrid[0:h, 0:w].astype(np.float32)
    d = np.sqrt(((x - w / 2) / (w / 2)) ** 2 + ((y - h / 2) / (h / 2) * 0.8) ** 2)
    return (1 - strength * np.clip(d - 0.35, 0, None) ** 1.6)[..., None].astype(np.float32)


VIGNETTE = None


def grade(img):
    """A filmic grade: a gentle S-curve, cool shadows and warm highlights,
    a touch more colour, darker corners."""
    global VIGNETTE
    if VIGNETTE is None or VIGNETTE.shape[:2] != img.shape[:2]:
        VIGNETTE = vignette(img.shape[1], img.shape[0], 0.55)
    f = img.astype(np.float32) / 255
    f = f + 0.09 * (f - 0.5) * (1 - np.abs(2 * f - 1))          # S-curve
    lum = f @ np.array([0.2126, 0.7152, 0.0722], np.float32)
    lum = lum[..., None]
    f = lum + (f - lum) * 1.12                                     # colour
    shadow = np.clip(1 - lum * 2.2, 0, 1)
    light = np.clip(lum * 1.6 - 0.6, 0, 1)
    f += shadow * np.array([-0.012, 0.006, 0.02], np.float32)       # cool shadows
    f += light * np.array([0.02, 0.006, -0.018], np.float32)       # warm lights
    f *= VIGNETTE
    return (np.clip(f, 0, 1) * 255).astype(np.uint8)


# --- type -----------------------------------------------------------------

@lru_cache(None)
def font(weight, size):
    return ImageFont.truetype(str(FONTS / f"Inter-{weight}.otf"), int(round(size)))


def text_image(text, weight, size, spacing=0.0, fill=(255, 255, 255)):
    """`text` set in Inter, `spacing` (em) between letters, on clear."""
    f = font(weight, size)
    track = spacing * size
    widths = [f.getlength(c) for c in text]
    width = int(sum(widths) + track * max(len(text) - 1, 0)) + 4
    ascent, descent = f.getmetrics()
    img = Image.new("RGBA", (max(width, 1), ascent + descent + 4), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    if spacing == 0:
        d.text((2, 2), text, font=f, fill=fill)
    else:
        x = 2.0
        for c, w in zip(text, widths):
            d.text((x, 2), c, font=f, fill=fill)
            x += w + track
    return img


def blurred(img, radius):
    if radius < 0.3:
        return img
    pad = int(radius * 3) + 2
    big = Image.new("RGBA", (img.width + 2 * pad, img.height + 2 * pad), (0, 0, 0, 0))
    big.paste(img, (pad, pad))
    return big.filter(ImageFilter.GaussianBlur(radius)), pad


def put(canvas, img, x, y, alpha=1.0, blur=0.0, add=False):
    """Lay an RGBA image on the canvas with its top left at (x, y)."""
    if alpha <= 0.003:
        return
    pad = 0
    if blur >= 0.3:
        img, pad = blurred(img, blur)
    x, y = int(round(x)) - pad, int(round(y)) - pad
    a = np.asarray(img, np.float32)
    x0, y0 = max(x, 0), max(y, 0)
    x1, y1 = min(x + img.width, W), min(y + img.height, H)
    if x1 <= x0 or y1 <= y0:
        return
    a = a[y0 - y:y1 - y, x0 - x:x1 - x]
    k = a[..., 3:4] / 255 * alpha
    region = canvas[y0:y1, x0:x1].astype(np.float32)
    if add:
        region = region + a[..., :3] * k
    else:
        region = region * (1 - k) + a[..., :3] * k
    canvas[y0:y1, x0:x1] = np.clip(region, 0, 255).astype(np.uint8)


def put_centred(canvas, img, cx, cy, **kw):
    put(canvas, img, cx - img.width / 2, cy - img.height / 2, **kw)


def put_text(canvas, img, x, y, alpha=1.0, blur=0.0, halo=0.5):
    """Words with a soft dark halo, to read over a bright sky as well."""
    if halo > 0:
        r = max(6, img.height * 0.18)
        put_glow(canvas, img, x, y, r, (0, 0, 0), alpha=alpha * halo)
    put(canvas, img, x, y, alpha=alpha, blur=blur)


def put_text_centred(canvas, img, cx, cy, **kw):
    put_text(canvas, img, cx - img.width / 2, cy - img.height / 2, **kw)


def glow(img, radius, colour=(255, 255, 255)):
    """A soft light around an image's shape, on a larger image with the
    shape in its middle (room for the light to fade out)."""
    pad = int(radius * 3) + 2
    a = Image.new("L", (img.width + 2 * pad, img.height + 2 * pad), 0)
    a.paste(img.getchannel("A"), (pad, pad))
    a = a.filter(ImageFilter.GaussianBlur(radius))
    out = Image.new("RGBA", a.size, colour + (0,))
    out.putalpha(a)
    return out


def put_glow(canvas, img, x, y, radius, colour=(255, 255, 255), **kw):
    """The glow of an image laid at (x, y)."""
    g = glow(img, radius, colour)
    put(canvas, g, x - (g.width - img.width) / 2, y - (g.height - img.height) / 2, **kw)


@lru_cache(None)
def icon(size):
    return Image.open(ICON).convert("RGBA").resize((size, size), Image.LANCZOS)


def title(canvas, t, start, end, style, text, sub):
    u, dur = t - start, end - start
    out_k = ramp(t, end - 0.35, end)
    if style == "quiet":
        k = ease_out(ramp(u, 0, 0.8)) * (1 - ease_in_out(ramp(t, end - 0.6, end)))
        img = text_image(text, "Medium", 66, 0.01)
        put_text_centred(canvas, img, W / 2, H / 2 - 4 * k, alpha=k, blur=8 * (1 - k))
    elif style == "statement":
        k = ease_out(ramp(u, 0, 0.4))
        spacing = 0.42 - 0.26 * ease_out(u / dur)
        img = text_image(text, "Bold", 92, spacing)
        a = k * (1 - out_k)
        put_text_centred(canvas, img, W / 2, H / 2 - 10, alpha=a, blur=10 * (1 - k) + 8 * out_k)
        if sub:
            s = text_image(sub, "Medium", 34, 0.02)
            k2 = ease_out(ramp(u, 0.35, 0.85))
            put_text_centred(canvas, s, W / 2, H / 2 + 72 + 10 * (1 - k2), alpha=k2 * (1 - out_k) * 0.92)
    elif style == "place":
        k = ease_out(ramp(u, 0, 0.5))
        a = k * (1 - out_k)
        y = H - TOP / 2
        name = text_image(text, "SemiBold", 34, 0.32)
        x = 110 - 30 * (1 - k)
        put(canvas, name, x, y - name.height / 2 - 2, alpha=a)
        line_x = x + name.width + 22
        bar = Image.new("RGBA", (max(1, int(50 * k)), 3), ACCENT + (255,))
        put(canvas, bar, line_x, y - 1, alpha=a)
        s = text_image(sub, "Regular", 29, 0.02, fill=(205, 210, 220))
        put(canvas, s, line_x + 74, y - s.height / 2 - 1, alpha=a * ease_out(ramp(u, 0.15, 0.6)))
    elif style == "logo":
        logo_title(canvas, u, dur, text, sub)
    elif style == "end":
        end_card(canvas, u)


def logo_title(canvas, u, dur, text, sub):
    """The name slams in on the hit, flares, catches a sweep of light, and
    the line under it follows."""
    out = ease_in_out(ramp(u, dur - 0.6, dur))
    slam = ease_out(ramp(u, 0, 0.45))
    scale = 1.32 - 0.32 * slam
    word = text_image(text, "Bold", 150 * scale, 0.16)
    ic = icon(int(176 * scale))
    gap = 44 * scale
    total = ic.width + gap + word.width
    # In the sky, above the rider.
    cx, cy = W / 2, TOP + 190
    x0 = cx - total / 2
    a = clamp(u / 0.12) * (1 - out)
    blur = 6 * (1 - slam) + 10 * out
    # The flare.
    flare = math.exp(-u / 0.35) * (1 - out)
    put_glow(canvas, word, x0 + ic.width + gap, cy - word.height / 2, 26 * scale, alpha=0.9 * flare, add=True)
    put_glow(canvas, ic, x0, cy - ic.height / 2, 26 * scale, alpha=0.7 * flare, add=True)
    put_glow(canvas, ic, x0, cy - ic.height / 2, 24, (0, 0, 0), alpha=0.4 * a)
    put(canvas, ic, x0, cy - ic.height / 2, alpha=a, blur=blur)
    put_text(canvas, word, x0 + ic.width + gap, cy - word.height / 2, alpha=a, blur=blur, halo=0.55)
    # A sweep of light across the letters.
    s = ramp(u, 1.3, 2.4)
    if 0 < s < 1:
        band = Image.new("L", word.size, 0)
        d = ImageDraw.Draw(band)
        bx = -200 + (word.width + 400) * ease_in_out(s)
        d.polygon([(bx, 0), (bx + 90, 0), (bx + 40, word.height), (bx - 50, word.height)], fill=255)
        band = band.filter(ImageFilter.GaussianBlur(18))
        shine = Image.new("RGBA", word.size, (255, 236, 210, 0))
        alpha = np.asarray(band, np.float32) * np.asarray(word.getchannel("A"), np.float32) / 255
        shine.putalpha(Image.fromarray(alpha.astype(np.uint8)))
        put(canvas, shine, x0 + ic.width + gap, cy - word.height / 2, alpha=0.85 * (1 - out), add=True)
    if sub:
        k = ease_out(ramp(u, 1.0, 1.7))
        line = text_image(sub, "Medium", 42, 0.04, fill=(255, 238, 222))
        put_text_centred(canvas, line, cx, cy + 128 + 12 * (1 - k), alpha=k * (1 - out), blur=6 * (1 - k))


def end_card(canvas, u):
    """The icon, the name, and where to get it."""
    items = [
        (0.0, lambda: icon(190), 300),
        (0.45, lambda: text_image("VeloForge", "Bold", 128, 0.01), 470),
        (1.1, lambda: text_image("Free and open source.", "Medium", 46, 0.01), 590),
        (1.7, lambda: text_image("github.com/hmaltawil/veloforge-1", "SemiBold", 40, 0.01, fill=ACCENT), 668),
        (2.3, lambda: text_image("Linux  ·  Windows  ·  macOS", "Medium", 30, 0.08, fill=(190, 196, 208)), 735),
    ]
    for t0, make, y in items:
        k = ease_out(ramp(u, t0, t0 + 0.8))
        if k <= 0:
            continue
        img = make()
        put_centred(canvas, img, W / 2, y + 18 * (1 - k), alpha=k, blur=7 * (1 - k))
    put_centred(canvas, glow(icon(190), 40, ACCENT), W / 2, 300, alpha=0.35 * ease_out(ramp(u, 0.2, 1.5)),
                add=True)


# --- the screens ------------------------------------------------------------

def solve_perspective(dst, src):
    """PIL's PERSPECTIVE coefficients mapping output points `dst` to input
    points `src` (four each)."""
    a, b = [], []
    for (x, y), (u, v) in zip(dst, src):
        a.append([x, y, 1, 0, 0, 0, -u * x, -u * y])
        a.append([0, 0, 0, x, y, 1, -v * x, -v * y])
        b += [u, v]
    return np.linalg.solve(np.array(a, float), np.array(b, float))


def card_quad(cx, cy, w, h, yaw, f=2000.0):
    """Corners of a w x h card centred at (cx, cy), turned `yaw` degrees
    about its upright axis (positive: its right edge further away)."""
    c, s = math.cos(math.radians(yaw)), math.sin(math.radians(yaw))
    out = []
    for x, y in ((-w / 2, -h / 2), (w / 2, -h / 2), (w / 2, h / 2), (-w / 2, h / 2)):
        z = x * s
        k = f / (f + z)
        out.append((cx + x * c * k, cy + y * k))
    return out


@lru_cache(None)
def rounded_mask(w, h, r):
    m = Image.new("L", (w * 2, h * 2), 0)
    ImageDraw.Draw(m).rounded_rectangle((0, 0, w * 2 - 1, h * 2 - 1), r * 2, fill=255)
    return m.resize((w, h), Image.LANCZOS)


def card_layer(src, quad, radius):
    """`src` (RGB, already near its size on screen) with round corners,
    drawn into the frame on `quad`; and its shadow."""
    img = src.convert("RGBA")
    img.putalpha(rounded_mask(img.width, img.height, radius))
    xs, ys = [p[0] for p in quad], [p[1] for p in quad]
    x0, y0 = int(min(xs)) - 2, int(min(ys)) - 2
    x1, y1 = int(max(xs)) + 3, int(max(ys)) + 3
    local = [(x - x0, y - y0) for x, y in quad]
    coeffs = solve_perspective(local, [(0, 0), (img.width, 0), (img.width, img.height), (0, img.height)])
    out = img.transform((x1 - x0, y1 - y0), Image.PERSPECTIVE, tuple(coeffs), Image.BICUBIC)
    return out, x0, y0


def shadow_of(layer, spread=26):
    small = layer.getchannel("A").resize((max(1, layer.width // 4), max(1, layer.height // 4)))
    small = small.filter(ImageFilter.GaussianBlur(spread / 4))
    a = small.resize(layer.size, Image.BILINEAR)
    out = Image.new("RGBA", layer.size, (0, 0, 0, 0))
    out.putalpha(a)
    return out


class Screens:
    """The screens section: each screen floats in turned towards the words
    beside it, drifts while it is shown, and slides away."""

    def __init__(self, work, clips):
        self.work, self.clips = work, clips
        self.stills = {}
        hero = clips["hero"].frame(2.0)
        bg = Image.fromarray(hero).resize((int(W * 1.12), int(W * 1.12 * PIC_H / W)), Image.LANCZOS)
        bg = bg.filter(ImageFilter.GaussianBlur(28))
        f = np.asarray(bg, np.float32) * 0.32
        self.bg = Image.fromarray(f.astype(np.uint8))
        clips["hero"].close()

    def still(self, name, width):
        key = (name, width)
        if key not in self.stills:
            img = Image.open(self.work / "stills" / f"{name}.png").convert("RGB")
            self.stills[key] = img.resize((width, round(width * img.height / img.width)), Image.LANCZOS)
        return self.stills[key]

    def live(self, name, t, width):
        img = Image.fromarray(self.clips[name].frame(t))
        return img.resize((width, round(width * img.height / img.width)), Image.LANCZOS)

    def frame(self, t):
        canvas = np.zeros((H, W, 3), np.uint8)
        # The world behind, blurred, drifting slowly.
        drift = (t - 42.0) / 20.0
        ox = int((self.bg.width - W) * (0.15 + 0.7 * drift))
        oy = int((self.bg.height - PIC_H) * 0.5)
        canvas[TOP:TOP + PIC_H] = np.asarray(self.bg)[oy:oy + PIC_H, ox:ox + W]
        put_centred(canvas, glow(icon(256), 1, ACCENT).resize((900, 900)), 1250, 540, alpha=0.05, add=True)
        for start, end, name, label, headline in E.SCREENS:
            if start - 0.01 <= t < end + 0.35:
                self.screen(canvas, t, start, end, name, label, headline)
        return canvas

    def screen(self, canvas, t, start, end, name, label, headline):
        u, dur = t - start, end - start
        first = start == E.SCREENS[0][0]
        k_in = ease_out(ramp(u, 0 if first else 0.12, 0.7))
        k_out = ease_in_out(ramp(t, end - 0.1, end + 0.3))
        a = k_in * (1 - k_out)
        if a <= 0.003:
            return
        hold = u / dur
        yaw = 24 * (1 - k_in) + 10 - 5 * hold - 8 * k_out
        slide = 520 * (1 - k_in) - 760 * k_out
        grow = 0.95 + 0.05 * k_in + 0.03 * hold
        if name == "phone":
            cw = int(860 * grow)
            ride = self.live("phone", u, 1200)
            quad = card_quad(1470 + slide, 540, cw, cw * 9 / 16, yaw)
            self.lay(canvas, ride, quad, a, 22)
            ph = Image.open(self.work / "phone" / f"{min(int(u * E.FPS), 131):05d}.png").convert("RGBA")
            phh = int(640 * grow)
            ph = ph.resize((round(phh * ph.width / ph.height), phh), Image.LANCZOS)
            lift = 140 * (1 - ease_out(ramp(u, 0.1, 0.8))) + 120 * k_out
            px = 880 - ph.width / 2 + slide * 0.6
            put(canvas, shadow_of(ph, 40), px, 540 - phh / 2 + lift + 30, alpha=0.75 * a)
            put(canvas, ph, px, 540 - phh / 2 + lift, alpha=a)
            self.words(canvas, t, start, end, label, headline, x=110, y=300, size=52)
            return
        cw = int(1060 * grow)
        if name in ("workout", "dashboard"):
            src = self.live(name, u, 1400)
        else:
            src = self.still(name, 1400)
        quad = card_quad(1290 + slide, 540, cw, cw * 9 / 16, yaw)
        self.lay(canvas, src, quad, a, 24)
        self.words(canvas, t, start, end, label, headline)

    def lay(self, canvas, src, quad, a, radius):
        layer, x0, y0 = card_layer(src, quad, radius * src.width / 1060)
        put(canvas, shadow_of(layer), x0, y0 + 34, alpha=0.8 * a)
        put(canvas, layer, x0, y0, alpha=a)

    def words(self, canvas, t, start, end, label, headline, x=110, y=410, size=60):
        """The label and headline beside a screen: in after it, out before."""
        u = t - start
        a = 1 - ease_in_out(ramp(t, end - 0.3, end - 0.05))
        u -= 0.15
        k1 = ease_out(ramp(u, 0.15, 0.7))
        put(canvas, text_image(label, "SemiBold", 24, 0.3, fill=ACCENT), x, y - 50 + 14 * (1 - k1),
            alpha=a * k1)
        for i, line in enumerate(headline.split("\n")):
            k = ease_out(ramp(u, 0.25 + 0.1 * i, 0.85 + 0.1 * i))
            put(canvas, text_image(line, "Bold", size, -0.005), x, y + i * size * 1.2 + 18 * (1 - k),
                alpha=a * k, blur=6 * (1 - k))


# --- the trailer -----------------------------------------------------------

def segment_at(t):
    segs = E.SEGMENTS
    for i, s in enumerate(segs):
        if s[0] <= t < s[1]:
            return i
    return len(segs) - 1


def picture(t, clips, screens):
    """The frame at `t` before titles: the shot (or two, dissolving)."""
    segs = E.SEGMENTS
    i = segment_at(t)
    start, end, name, src0, how = segs[i]

    def shot(j, at):
        s = segs[j]
        if s[2] == "black":
            return np.zeros((H, W, 3), np.uint8)
        if s[2] == "screens":
            return screens.frame(at)
        canvas = np.zeros((H, W, 3), np.uint8)
        img = clips[s[2]].frame(s[3] + at - s[0])
        canvas[TOP:TOP + PIC_H] = grade(img)
        return canvas

    img = shot(i, t)
    # Dissolving from the shot before.
    if isinstance(how, tuple) and how[0] == "fade" and t < start + how[1] / 2 and i > 0:
        w = ease_in_out((t - (start - how[1] / 2)) / how[1])
        img = (shot(i - 1, t) * (1 - w) + img * w).astype(np.uint8)
    # ...or into the next.
    if i + 1 < len(segs):
        nxt = segs[i + 1]
        if isinstance(nxt[4], tuple) and nxt[4][0] == "fade" and t >= nxt[0] - nxt[4][1] / 2:
            w = ease_in_out((t - (nxt[0] - nxt[4][1] / 2)) / nxt[4][1])
            img = (img * (1 - w) + shot(i + 1, t) * w).astype(np.uint8)
        if isinstance(nxt[4], tuple) and nxt[4][0] == "black":
            k = ramp(t, nxt[0] - nxt[4][1], nxt[0])
            img = (img * (1 - ease_in_out(k))).astype(np.uint8)
    if isinstance(how, tuple) and how[0] == "black":
        img = (img * ease_in_out(ramp(t, start, start + how[1]))).astype(np.uint8)
    return img


def frame(t, clips, screens):
    img = picture(t, clips, screens)
    img[:TOP] = 0
    img[TOP + PIC_H:] = 0
    # The end card sits over the last shot, darkened.
    end = next(x for x in E.TITLES if x[2] == "end")
    if t >= end[0] - 0.5:
        k = ease_in_out(ramp(t, end[0] - 0.5, end[0] + 1.2))
        img = (img * (1 - 0.62 * k)).astype(np.uint8)
    for start, stop, style, text, sub in E.TITLES:
        if start <= t < stop:
            title(img, t, start, stop, style, text, sub)
    for t0, d in E.FLASHES:
        if t0 <= t < t0 + d:
            k = (1 - (t - t0) / d) ** 2 * 0.9
            pic = img[TOP:TOP + PIC_H].astype(np.float32)
            img[TOP:TOP + PIC_H] = (pic + (255 - pic) * k).astype(np.uint8)
    a, b = E.FADE_OUT
    if t >= a:
        img = (img * (1 - ease_in_out(ramp(t, a, b)))).astype(np.uint8)
    return img


def master(score, out):
    """The score at -14 LUFS (two passes of ffmpeg's loudness filter, a
    straight change of level), peaks under -1 dB."""
    probe = subprocess.run(["ffmpeg", "-hide_banner", "-i", str(score), "-af",
                            "loudnorm=I=-14:TP=-1.0:LRA=20:print_format=json", "-f", "null", "-"],
                           capture_output=True, text=True).stderr
    m = json.loads(probe[probe.rindex("{"):probe.rindex("}") + 1])
    af = (f"loudnorm=I=-14:TP=-1.0:LRA=20:linear=true:measured_I={m['input_i']}:"
          f"measured_TP={m['input_tp']}:measured_LRA={m['input_lra']}:measured_thresh={m['input_thresh']}:"
          f"offset={m['target_offset']},aresample=48000")
    subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", str(score), "-af", af, str(out)], check=True)


def render(work, out, score, start=0.0, stop=None):
    work = Path(work)
    clips = {p.stem: Clip(p, S.WIDE if S.BY_NAME[p.stem].kind == "world" else S.FULL)
             for p in (work / "clips").glob("*.mp4") if p.stem in S.BY_NAME}
    screens = Screens(work, clips)
    stop = E.LENGTH if stop is None else stop
    mastered = work / "score-mastered.wav"
    master(score, mastered)
    enc = subprocess.Popen(
        ["ffmpeg", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{W}x{H}",
         "-r", str(E.FPS), "-i", "-", "-ss", f"{start:.3f}", "-i", str(mastered), "-shortest",
         "-c:v", "libx264", "-crf", "15", "-preset", "slow", "-profile:v", "high", "-pix_fmt", "yuv420p",
         "-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart", str(out)], stdin=subprocess.PIPE)
    n0, n1 = int(round(start * E.FPS)), int(round(stop * E.FPS))
    for k in range(n0, n1):
        t = k / E.FPS
        enc.stdin.write(frame(t, clips, screens).tobytes())
        if k % 150 == 0:
            print(f"  composing {t:5.1f} s", flush=True)
    enc.stdin.close()
    enc.wait()
    for c in clips.values():
        c.close()


if __name__ == "__main__":
    a = sys.argv[1:]
    render(Path(a[0]), Path(a[1]), Path(a[2]), *(float(x) for x in a[3:5]))
