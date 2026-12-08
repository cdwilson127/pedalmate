"""Build the look-dev page: the biome kits, then both styles of each
first-round scene side by side.

  python page.py <renders dir> <textures dir> <out dir> [--kits <kits dir>]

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
KITS = sys.argv[sys.argv.index('--kits') + 1] if '--kits' in sys.argv else None
HERE = os.path.dirname(os.path.abspath(__file__))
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


def kit_img(name, alt, width=2048):
    p = os.path.join(KITS, name + '.png')
    if not os.path.exists(p):
        return ''
    jpg(p, f'kit-{name}.jpg', width)
    return f'<figure class="wide"><img src="kit-{name}.jpg" alt="{html.escape(alt)}" loading="lazy"><figcaption>{html.escape(alt)}</figcaption></figure>'


def kit_pair(names):
    cells = []
    for name, alt in names:
        p = os.path.join(KITS, name + '.png')
        if os.path.exists(p):
            jpg(p, f'kit-{name}.jpg', 1600)
            cells.append(f'<figure class="half"><img src="kit-{name}.jpg" alt="{html.escape(alt)}" loading="lazy">'
                         f'<figcaption>{html.escape(alt)}</figcaption></figure>')
    return '<div class="pair">' + ''.join(cells) + '</div>' if cells else ''


def kit_table(kit):
    p = os.path.join(KITS, f'{kit}.json' if kit.endswith('-parts') else f'{kit}-kit.json')
    if not os.path.exists(p):
        return ''
    c = json.load(open(p))
    rows = ''
    for piece, v in c.items():
        cells = ''.join(f'<td class="n">{v[k]:,}</td>' if k in v else '<td class="n">-</td>'
                        for k in ('lod0', 'lod1', 'lod2', 'card'))
        rows += f'<tr><td>{piece}</td>{cells}</tr>'
    return ('<table><tr><th>Triangles</th><th class="n">lod 0</th><th class="n">lod 1</th><th class="n">lod 2</th>'
            f'<th class="n">far card</th></tr>{rows}</table>')


def kit_textures():
    cfg = json.load(open(os.path.join(HERE, 'textures', 'kits.json'), encoding='utf-8'))
    cells = []
    for mat in cfg['materials']:
        man = os.path.join(textures, f'{mat}-real.json')
        if not os.path.exists(man):
            continue
        m = json.load(open(man, encoding='utf-8'))
        alb = Image.open(os.path.join(textures, m['files']['albedo']))
        size = alb.width
        s = 300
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
        # the normal and ORM maps beside it
        card = Image.new('RGB', (s + s // 2, s), (13, 17, 20))
        card.paste(tile, (0, 0))
        for k, y in (('normal', 0), ('orm', s // 2)):
            f = m['files'].get(k)
            if f and os.path.exists(os.path.join(textures, f)):
                card.paste(Image.open(os.path.join(textures, f)).convert('RGB').resize((s // 2, s // 2), Image.LANCZOS), (s, y))
        card.save(os.path.join(out, f'ktex-{mat}.jpg'), quality=84)
        cells.append(f'<figure class="tex"><img src="ktex-{mat}.jpg" alt="{mat}: albedo, normal and ORM" loading="lazy">'
                     f'<figcaption><b>{mat}</b> · {size} px · {m["seconds"]} s<br><span>{html.escape(m["prompt"])}</span></figcaption></figure>')
    return '<div class="texgrid">' + ''.join(cells) + '</div>'


def map_section():
    """Arrowtown from the corridor's map data, when it was rendered."""
    img = kit_img('town-map-arrowtown', 'Arrowtown, New Zealand, from its OpenStreetMap footprints: every house made by the generator from its outline, the way it faces its road and its map id; trees in the gaps')
    if not img:
        return ''
    return ('<div class="text"><h3>A real town, from map data</h3><p>The corridor reads OpenStreetMap for the '
            'route and hands over each building: its outline, height or levels where mapped, the way to its road, '
            'and its map id. Here every house within about 260 m of Arrowtown’s busiest streets is made from '
            'those alone, in the NZ style. Sheds and garages under 30 m² are left out, and with no property lines '
            'in the map data there are no gardens yet.</p></div>' + img)


kits = {}
if KITS:
    kits = {
        'TOWN_SCENE': kit_img('town-scene', 'A road through a small New Zealand town, golden hour', 2560),
        'JUNGLE_SCENE': kit_img('jungle-scene', 'A road through jungle, golden hour', 2560),
        'TOWN_SHEETS': kit_img('town-houses', 'Houses made from footprints: NZ weatherboard, brick and European stone, each with its garden fence or wall (a hedge or picket fence is left out of the house, as exported: the renderer lays its runs)')
        + kit_img('town-furniture', 'Road furniture: kerb and channel with berm and footpath, power poles (the lines drawn as the renderer strings them), the 50 sign, a street light, a letterbox, and the four kinds of garden run')
        + kit_img('town-lods', 'Levels of detail: a villa and a street light at lod 0, 1, 2 and the far card'),
        'TOWN_COUNTS': kit_table('town'),
        'TOWN_CLOSE': kit_pair([('town-close-nz-villa', 'NZ villa at full detail: sash windows with facings, hood and apron, turned veranda posts, corner boards, a downpipe and its swan neck'),
                                ('town-close-brick-t', 'Brick T-plan: aluminium joinery, hipped tile roof with ridge tiles'),
                                ('town-close-stone-house', 'European stone, two levels: casements with glazing bars, stone lintels and sills')]),
        'PARTS_COUNTS': kit_table('town-parts'),
        'TOWN_KERB': kit_img('town-close-kerb', 'The kerb at full detail: dished channel, rounded kerb nose, berm and footpath, a sump with its grate and kerb inlet, a letterbox and the base of a street light, the 50 sign and a power pole'),
        'TOWN_MAP': map_section(),
        'JUNGLE_SHEETS': kit_img('jungle-plants', 'The jungle kit: buttress-root canopy tree with its vines, coconut palm, nikau, tree fern, banana and three undergrowth clumps')
        + kit_img('jungle-lods', 'Levels of detail: coconut palm, tree fern and broadleaf clump at lod 0, 1, 2 and the far card'),
        'JUNGLE_COUNTS': kit_table('jungle'),
        'FARM_SHEETS': kit_img('farm-pieces', 'The farmland kit by a back road: post-and-wire fence runs with the gate in the middle, the letterbox at the gate, a water trough, flax, wrapped and straw bales, a cabbage tree, a macrocarpa and the hay barn')
        + kit_img('farm-lods', 'Levels of detail: macrocarpa, hay barn, cabbage tree and flax at lod 0, 1, 2 and the far card'),
        'FARM_COUNTS': kit_table('farm'),
        'KIT_TEXTURES': kit_textures(),
    }


tpl = open(os.path.join(HERE, 'page.html'), encoding='utf-8').read()
for k, v in kits.items():
    tpl = tpl.replace(f'<!--{k}-->', v)
page = (tpl.replace('<!--FIGURES-->', '\n'.join(figs))
           .replace('<!--ASSETS-->', '\n'.join(assets))
           .replace('<!--TEXTURES-->', '\n'.join(f'<div class="texrow">{r}</div>' for r in rows))
           .replace('<!--COUNTS-->', ctable()))
open(os.path.join(out, 'index.html'), 'w', encoding='utf-8').write(page)
print('page', len(figs), 'scenes', len(os.listdir(out)), 'files')
