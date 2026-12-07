"""Build the look-dev page: both styles of each scene side by side.

  python page.py <renders dir> <textures dir> <out dir>

Writes <out>/index.html with JPEGs next to it, ready to publish as an
artifact. Each scene is one picture with a wipe between the two styles;
then the assets, the textures and their counts.
"""

import html
import json
import os
import sys

from PIL import Image

renders, textures, out = sys.argv[1:4]
os.makedirs(out, exist_ok=True)
for f in os.listdir(out):
    os.remove(os.path.join(out, f))

SCENES = [
    ('road', 'day', 'On the road, midday'),
    ('road', 'sunset', 'On the road, sunset'),
    ('wide', 'day', 'From above the verge, midday'),
    ('wide', 'sunset', 'From above the verge, sunset'),
]


def jpg(src, name, width=None):
    im = Image.open(src).convert('RGB')
    if width and im.width > width:
        im = im.resize((width, round(im.height * width / im.width)), Image.LANCZOS)
    im.save(os.path.join(out, name), quality=88)
    return im.size


figs = []
for view, time, label in SCENES:
    a = os.path.join(renders, f'scene-{view}-real-{time}.png')
    b = os.path.join(renders, f'scene-{view}-stylised-{time}.png')
    if not (os.path.exists(a) and os.path.exists(b)):
        continue
    w, h = jpg(a, f'{view}-{time}-real.jpg')
    jpg(b, f'{view}-{time}-stylised.jpg')
    figs.append(
        f'<figure class="cmp" style="aspect-ratio:{w}/{h}">'
        f'<img src="{view}-{time}-real.jpg" alt="{label}, near-real">'
        f'<div class="top"><img src="{view}-{time}-stylised.jpg" alt="{label}, stylised"></div>'
        f'<span class="tag l">Near-real</span><span class="tag r">Stylised</span><div class="bar"></div>'
        f'<input type="range" min="0" max="100" value="50" aria-label="{label}: drag to compare">'
        f'</figure><p class="cap">{label}</p>')

assets = []
for style, name in (('real', 'Near-real'), ('stylised', 'Stylised')):
    p = os.path.join(renders, f'assets-{style}.png')
    if os.path.exists(p):
        jpg(p, f'assets-{style}.jpg', 1600)
        assets.append(f'<figure class="half"><img src="assets-{style}.jpg" alt="Trees, walls at three levels of detail and a grass tuft, {name.lower()}"><figcaption>{name}</figcaption></figure>')

# texture sheet: picture made by the model, the tile 2 x 2, its height map
rows = []
for mat in ('ground', 'rock', 'asphalt', 'bark', 'leaves'):
    cells = []
    for style in ('real', 'stylised'):
        man = os.path.join(textures, f'{mat}-{style}.json')
        if not os.path.exists(man):
            continue
        m = json.load(open(man, encoding='utf-8'))
        alb = Image.open(os.path.join(textures, m['files']['albedo']))
        s = 360
        if alb.mode == 'RGBA':
            bg = Image.new('RGB', alb.size, (40, 46, 52))
            bg.paste(alb, mask=alb.split()[3])
            tile = bg.resize((s, s), Image.LANCZOS)
        else:
            small = alb.convert('RGB').resize((s // 2, s // 2), Image.LANCZOS)
            tile = Image.new('RGB', (s, s))
            for x in (0, s // 2):
                for y in (0, s // 2):
                    tile.paste(small, (x, y))
        tile.save(os.path.join(out, f'tex-{mat}-{style}.jpg'), quality=86)
        cells.append(f'<figure class="tex"><img src="tex-{mat}-{style}.jpg" alt="{mat}, {style}">'
                     f'<figcaption><b>{mat}, {style}</b> · {m["seconds"]} s<br><span>{html.escape(m["prompt"])}</span></figcaption></figure>')
    rows.append(''.join(cells))

counts = {}
for style in ('real', 'stylised'):
    p = os.path.join(renders, f'assets-{style}.json')
    if os.path.exists(p):
        counts[style] = json.load(open(p))


def ctable():
    if not counts:
        return ''
    keys = [('tree1', 'lod0', 'Tree, full'), ('tree1', 'lod1', 'Tree, lighter'), ('tree1', 'card', 'Tree, card'),
            ('wall-4m', 'lod0', 'Wall 4 m, full'), ('wall-4m', 'lod1', 'Wall 4 m, middle'), ('wall-4m', 'lod2', 'Wall 4 m, far'),
            ('grass-tuft', None, 'Grass tuft')]
    head = ''.join(f'<th class="n">{"Near-real" if s == "real" else "Stylised"}</th>' for s in counts)
    body = ''
    for k, lod, label in keys:
        cells = ''
        for s in counts:
            v = counts[s].get(k)
            v = v.get(lod) if isinstance(v, dict) else v
            cells += f'<td class="n">{v:,}</td>' if v is not None else '<td class="n">-</td>'
        body += f'<tr><td>{label}</td>{cells}</tr>'
    return f'<table><tr><th>Triangles</th>{head}</tr>{body}</table>'


tpl = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'page.html'), encoding='utf-8').read()
page = (tpl.replace('<!--FIGURES-->', '\n'.join(figs))
           .replace('<!--ASSETS-->', '\n'.join(assets))
           .replace('<!--TEXTURES-->', '\n'.join(f'<div class="texrow">{r}</div>' for r in rows))
           .replace('<!--COUNTS-->', ctable()))
open(os.path.join(out, 'index.html'), 'w', encoding='utf-8').write(page)
print('page', len(figs), 'scenes', len(os.listdir(out)), 'files')
