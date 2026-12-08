# Builds the rider look-dev page from the renders and their stats.
#   python -I page.py <renders dir> <jobs dir> <licences.json> <out dir>
# Writes <out>/rider-lookdev.html, its JPEGs in <out>/img, and <out>/LICENSES.md. Row pictures are cut into
# one picture per tile, each with its caption.
import html, json, os, sys
from PIL import Image

renders, jobs, licfile, out = sys.argv[1:5]
IMG = os.path.join(out, 'img')
os.makedirs(IMG, exist_ok=True)
for f in os.listdir(IMG):
    if f.endswith('.jpg'):
        os.remove(os.path.join(IMG, f))
ROWS = json.load(open(os.path.join(jobs, 'rows.json')))
LIC = json.load(open(licfile))
E = html.escape


def stats(name):
    return json.load(open(os.path.join(renders, name + '.json')))


def jpg(name, im=None, width=None, q=86):
    im = im or Image.open(os.path.join(renders, name + '.png'))
    im = im.convert('RGB')
    if width and im.width > width:
        im = im.resize((width, round(im.height * width / im.width)), Image.LANCZOS)
    im.save(os.path.join(IMG, name + '.jpg'), quality=q)
    return f'img/{name}.jpg', im.size


def tiles(name, cls='tiles'):
    im = Image.open(os.path.join(renders, name + '.png'))
    caps = ROWS[name]
    n = len(caps)
    w = im.width // n
    st = stats(name)['riders']
    cells = []
    for i, c in enumerate(caps):
        f, (tw, th) = jpg(f'{name}-{i}', im.crop((i * w, 0, (i + 1) * w, im.height)))
        cells.append(f'<figure><img src="{f}" width="{tw}" height="{th}" loading="lazy" alt="{E(c)}">'
                     f'<figcaption>{E(c)}</figcaption></figure>')
    return f'<div class="{cls}" style="--n:{n}">' + ''.join(cells) + '</div>', st


def pair(view, label):
    a, (w, h) = jpg(f'cmp-{view}-today')
    b, _ = jpg(f'cmp-{view}-new')
    ta = stats(f'cmp-{view}-today')['riders'][0]['tris']
    tb = stats(f'cmp-{view}-new')['riders'][0]['tris']
    return (f'<div class="pair"><figure><img src="{a}" width="{w}" height="{h}" alt="Today\'s rider, {label}">'
            f'<figcaption><b>Today</b> · {label} · {ta:,} triangles</figcaption></figure>'
            f'<figure><img src="{b}" width="{w}" height="{h}" alt="New head, {label}">'
            f'<figcaption><b>New head</b> · {label} · {tb:,} triangles</figcaption></figure></div>')


def one(name, cap, width=None, cls=''):
    f, (w, h) = jpg(name, width=width)
    return f'<figure class="{cls}"><img src="{f}" width="{w}" height="{h}" loading="lazy" alt="{E(cap)}"><figcaption>{E(cap)}</figcaption></figure>'


def crop(name, box, before=False, scale=4):
    src = os.path.join(renders, 'before' if before else '', name + '.png')
    im = Image.open(src).crop(box)
    im = im.resize((im.width * scale, im.height * scale), Image.LANCZOS)
    return jpg(f'{name}-{"before" if before else "after"}-crop', im)


def before_after(name, box, label, scale=4):
    a, (w, h) = crop(name, box, True, scale)
    b, _ = crop(name, box, False, scale)
    return (f'<div class="pair"><figure><img src="{a}" width="{w}" height="{h}" loading="lazy" alt="Before: {E(label)}">'
            f'<figcaption><b>Before</b> (first round) · {E(label)}</figcaption></figure>'
            f'<figure><img src="{b}" width="{w}" height="{h}" loading="lazy" alt="After: {E(label)}">'
            f'<figcaption><b>After</b> · {E(label)}</figcaption></figure></div>')


def far(d):
    im = Image.open(os.path.join(renders, f'far-{d}.png'))
    big = im.resize((im.width * (4 if d == 50 else 2), im.height * (4 if d == 50 else 2)), Image.NEAREST)
    f, (w, h) = jpg(f'far-{d}', big)
    return (f'<figure class="far"><img src="{f}" width="{w}" height="{h}" alt="Both riders from behind at {d} m">'
            f'<figcaption>{d} m behind, the ride camera\'s 55° lens at 1280 × 720, pixels enlarged '
            f'{4 if d == 50 else 2}×. Left: today ({"coarse" if d == 50 else "full"}). '
            f'Right: new ({"far: today\'s coarse body" if d == 50 else "full"}).</figcaption></figure>')


# Numbers.
base = stats('cmp-front34-new')['riders'][0]
today_full = stats('cmp-front34-today')['riders'][0]['tris']
head_tris = base['head_tris']
new_head = sum(head_tris.values())
removed = today_full - base['body_tris']
lod = stats('row-lod')['riders']
mid_head = sum(lod[1]['head_tris'].values())
far_tris = lod[2]['tris']

sections = []
sections.append(('compare', 'Today and the new head, side by side',
    '<p>Same body, kit, bike and pose (seated, hands on the hoods). Only the head is new: '
    'today\'s head and the hair at its nape are taken off and a head made from the MakeHuman base model '
    'is fixed to the same head bone; under the jaw it meets today\'s neck (see "The join under the jaw"). The helmet is today\'s.</p>'
    + pair('front34', 'three-quarter front') + pair('side', 'side on') + pair('behind', 'the ride camera, 5 m behind')
    + pair('preview', 'Settings preview')))

skin, _ = tiles('row-skin')
hh, _ = tiles('row-hair-helmet')
hp, _ = tiles('row-hair-preview')
hc, _ = tiles('row-haircol')
faces, _ = tiles('row-faces')
sliders, _ = tiles('row-sliders')
facial, _ = tiles('row-facial')
eyew, _ = tiles('row-eyewear')
sections.append(('choices', 'The choices, each on the same rider',
    '<h3>Skin tone (8)</h3><p>One skin picture per head shape gives the detail (pores, lips, the shading round '
    'the eyes); its own colour is divided out and the chosen tone multiplied in, so any tone costs nothing extra. '
    'Arms and legs take the same tone.</p>' + skin +
    '<h3>Hair under the helmet</h3><p>Seen from behind, as other riders mostly see you. What the helmet covers is '
    'pressed inside its shell; what hangs below the rim follows on from it.</p>' + hh +
    '<h3>Hair in the preview, no helmet</h3><p>The hair assets hang straight down, as on someone standing; leaning over the bars that would go through the chest, so below the jaw the hair is swung back onto the shoulders and back.</p>' + hp +
    '<h3>Hair colour (6)</h3><p>Eyebrows follow the hair colour, a shade darker.</p>' + hc +
    '<h3>Faces (8 presets)</h3><p>Made from the base model\'s own face shapes (jaw, chin, nose, cheeks, brow), '
    'age and build. None is modelled on anyone.</p>' + faces +
    '<h3>Three sliders, at their ends</h3>' + sliders +
    '<h3>At riding distance</h3>' + one('ride-pass', 'Presets A to D passing, through the ride camera\'s 55° lens', 1280) +
    one('ride-behind', 'Ponytail, short, bun and long hair under helmets, 8 m behind', 1280) +
    '<h3>Facial hair</h3><p>Stubble is painted into the skin; the beards are shells over the beard area, '
    'deeper at the chin, broken into strands at their edges.</p>' + facial +
    '<p class="note"><b>Full beard: not ready.</b> Up close it still reads as a dark mask, not hair. It stays out of the '
    'choices until it has a proper strand texture (our own work); stubble, the short beard and the moustache are ready.</p>' +
    '<h3>Eyewear</h3><p>Our own wraparound and round frames; three lens tints.</p>' + eyew))

bride, _ = tiles('row-build-ride', 'tiles build')
bprev, _ = tiles('row-build-preview', 'tiles build')
contact = '<div class="tiles quad">' + ''.join(
    one(f'contact-{t}-{p}', f'{lab}: {what}', 640)
    for t, lab in (('small', '−6%, slim'), ('large', '+6%, stocky'))
    for p, what in (('hands', 'hands on the hoods'), ('feet', 'feet on the pedals'))) + '</div>'
sections.append(('build', 'Height and build',
    '<p>Three heights by three builds, on the same rider in the same kit, on the same bike, mid pedal stroke. '
    'Today\'s rider is the middle one. The 17 bones and all the motion are today\'s: height scales the bones, '
    'build moves the flesh in or out along the surface.</p>'
    '<h3>Riding, from the side</h3>' + bride +
    '<h3>In the Settings preview</h3>' + bprev +
    '<p class="note">One studio light over the whole row, so the riders on the right are lit more brightly; the skin tone is the same.</p>' +
    '<h3>Hands and feet at the smallest and largest</h3>' + contact +
    '''<h3>What changes</h3>
<table><thead><tr><th>Part</th><th>Height</th><th>Build</th></tr></thead><tbody>
<tr><td>Bones</td><td>None added or removed. Each rider gets a size (shown: 0.94, 1, 1.06). Every length in the pose is
multiplied by it: thigh, shin, upper arm, forearm and hand reach, hips over the bottom bracket, shoulders over the hips,
the head, ankles and wrists. The knee and elbow solve is today\'s, so feet stay on the pedals and hands on the hoods.</td>
<td>None.</td></tr>
<tr><td>Skinning</td><td>Each of the 17 matrices the CPU already works out per rider gets one uniform scale:
frame now × scale × rest frame inverted. Weights unchanged.</td><td>Unchanged.</td></tr>
<tr><td>Body mesh</td><td>Unchanged.</td><td>One more number per vertex: how far that point moves out for "stocky"
(set per bone, a little more round the front of the belly; head, hands and feet stay as they are, so the helmet,
gloves and shoes fit). Each rider\'s build (−1 slim to +1 stocky; slim takes 0.45 of it) multiplies it, along the normal, before skinning.</td></tr>
<tr><td>Bike</td><td>Same frame and cranks (170 mm). The saddle and seat post move with the hips; a shorter rider sits
a little lower still. That is two positions in the classic bike\'s mesh; the aero bike needs the same.</td><td>None.</td></tr>
</tbody></table>
<h3>Checked</h3>
<p>Through a whole turn of the pedals (72 steps) at each size: every bone keeps its scaled length and each hand stays on
its hood, to 0.00 mm. The hips move (+1.0, −4.6) cm at 0.94 and (−1.0, +4.4) cm at 1.06, the saddle with them.
At size 1 the export matches today\'s rider to within 0.1 mm (rounding).</p>
<h3>Cost</h3>
<table><thead><tr><th></th><th>Height</th><th>Build</th></tr></thead><tbody>
<tr><td>Per rider, memory</td><td>none (the 17 matrices exist already)</td><td>one number (a shader uniform)</td></tr>
<tr><td>Per rider, CPU</td><td>one scale in each of the 17 matrices a frame</td><td>none</td></tr>
<tr><td>Shared, once</td><td>none</td><td>4 bytes a vertex: 52,278 × 4 = 209 KB for the full body, 9,443 × 4 = 38 KB for the coarse one</td></tr>
<tr><td>Graphics card</td><td>none</td><td>one multiply-add per vertex</td></tr>
<tr><td>Wire</td><td colspan=2>2 bytes: height and build, one byte each (see below)</td></tr>
</tbody></table>
<p class="note">Here the girth is set by hand per bone, and the in-between sizes and builds are not shown. The range of heights (±6% here) is a choice.</p>'''))

sections.append(('seam', 'The join under the jaw',
    '<p>The first round\'s join showed a ragged skin-coloured patch under the jaw. The cause: today\'s rider, bent over the '
    'bars with the head up, has a neck that runs back almost level from under the skull, and its throat starts about '
    '6 cm behind the new chin, while the base model\'s neck hangs straight down. So the new neck is now cut off at the jaw '
    'line, and a short skirt of our own carries that edge back under the jaw until it meets today\'s throat, its end '
    'hidden 6 mm inside it. The skirt and the last 1.2 cm above it fade to the plain tone today\'s neck has, and its shading turns '
    'to the throat\'s, so the light runs on through the join.</p>'
    '<h3>One skin</h3><p>The face now has the same colour as the neck and arms: the skin picture\'s own colour was '
    'being taken out in the wrong colour space, which left the face redder and darker than the body. Today\'s body skin '
    'also gets the face\'s fine pores and faint blotches (our own, worked out in the shader), and the short hair thins '
    'out at the nape instead of ending in a hard edge where it meets today\'s neck.</p>'
    '<p>Wherever the new head\'s skin comes within 1.5 cm of today\'s, it takes on today\'s colour and surface '
    'direction there, so where the two cross there is nothing to see. Behind the neck, a little more of today\'s '
    'skin is kept and sunk up to 8 mm under the new head, so its cut edge ends out of sight instead of in a '
    'stepped line.</p>'
    '<h3>At the Settings preview distance</h3>' + before_after('cmp-preview-new', (500, 120, 630, 210), 'Settings preview') +
    '<h3>Closer</h3>' + before_after('cmp-front34-new', (590, 210, 720, 300), 'three-quarter front') +
    before_after('cmp-side-new', (540, 160, 670, 250), 'side on') +
    '<h3>Close up, now</h3><div class="tiles quad">' +
    one('seam-base-front34', 'Three-quarter front', 720) + one('seam-D-front34', 'Preset D, three-quarter front', 720) +
    one('seam-base-side', 'From the side, below', 720) + one('seam-D-side', 'Preset D, from the side', 720) + '</div>'
    '<p class="note">Very close, the skirt meets today\'s throat in a soft fold, like that of a raised chin.</p>'))

lodrow, _ = tiles('row-lod', 'tiles lod')
extra = 6 * (base['tris'] - today_full)
sections.append(('detail', 'Detail levels and what they cost',
    lodrow +
    f'''<table><thead><tr><th>Level</th><th>Head</th><th class=n>Head triangles</th><th class=n>Whole rider</th><th>Skin texture</th><th>Used for</th></tr></thead><tbody>
<tr><td>Today, full</td><td>sculpted, flat colour</td><td class=n>{removed:,}</td><td class=n>{today_full:,}</td><td>none</td><td>nearest 6 riders within 150 m</td></tr>
<tr><td>Today, coarse</td><td>sculpted, flat colour</td><td class=n>{10008 - lod[1]['body_tris']:,}</td><td class=n>10,008</td><td>none</td><td>the rest, up to 20</td></tr>
<tr><td>New, full</td><td>base mesh head and neck, eyes, brows, lashes, hair</td><td class=n>{new_head:,}</td><td class=n>{base['tris']:,}</td><td>512² head atlas (look-dev: 2048² body atlas)</td><td>the nearest 6 riders, while nearer than about 30 m</td></tr>
<tr><td>New, middle</td><td>body proxy\'s head, low eyes, hair at 35%</td><td class=n>{mid_head:,}</td><td class=n>{lod[1]['body_tris'] + mid_head:,} on the coarse body (shown), {base['body_tris'] + mid_head:,} on the full one</td><td>256² (look-dev: 512²)</td><td>the nearest 6 past 30 m; the others nearer than 30 m</td></tr>
<tr><td>New, far</td><td>today\'s coarse head in the rider\'s tone and hair colour</td><td class=n>{10008 - lod[1]['body_tris']:,}</td><td class=n>{far_tris:,}</td><td>none</td><td>everyone else</td></tr>
</tbody></table>
<p>Head triangles: {", ".join(f"{k} {v:,}" for k, v in head_tris.items())} (short hair; the cards the helmet hides are still counted, so a helmet version of each style would be cheaper).</p>''' +
    far(15) + far(50) +
    f'''<h3>Rough MX250 cost, from counts (real timings come later, in the app)</h3>
<table><thead><tr><th>Scene</th><th class=n>Today</th><th class=n>New</th><th class=n>Change</th></tr></thead><tbody>
<tr><td>6 full riders, main pass</td><td class=n>{6 * today_full:,}</td><td class=n>{6 * base['tris']:,}</td><td class=n>+{6 * (base['tris'] - today_full):,}</td></tr>
<tr><td>6 full riders, 2 shadow maps (keep today\'s head there)</td><td class=n>{12 * today_full:,}</td><td class=n>{12 * today_full:,}</td><td class=n>0</td></tr>
<tr><td>14 coarse riders</td><td class=n>{14 * 10008:,}</td><td class=n>{14 * far_tris:,}</td><td class=n>0</td></tr>
<tr><td><b>All riders</b></td><td class=n><b>{18 * today_full + 14 * 10008:,}</b></td><td class=n><b>{6 * base['tris'] + 12 * today_full + 14 * far_tris:,}</b></td><td class=n><b>+{(6 * base['tris'] + 12 * today_full + 14 * far_tris) / (18 * today_full + 14 * 10008) * 100 - 100:.1f}%</b></td></tr>
</tbody></table>
<p>At the 300 to 500 million triangles a second an MX250 manages for skinned meshes, the extra {extra:,} triangles are
about {extra / 500e6 * 1000:.2f} to {extra / 300e6 * 1000:.2f} ms a frame, when all six full riders are within 30 m. Textures: two head atlases (the male and female bases; tone, age and stubble are worked out in the shader) at 512² with mipmaps are
2.8 MB, three hair atlases (short, long, ponytail; the bun and buzz cut need none) at 1024 × 512 are 8.4 MB, eyes, brows and lashes under 1 MB:
about 12 MB of the card\'s 2 GB, shared by every rider.
Pixel cost is small: a head is a few thousand pixels on screen. The hair cards\' transparency is the one part to watch.</p>
<h3>Hair: solid mesh or cards?</h3>
<p>The look-dev uses the MakeHuman hair, which is <b>cards with transparency</b> (alpha to coverage in the app, with
MSAA on at Medium). Under a helmet only the nape, a ponytail or a bun shows (short hair is {head_tris.get("hair", 0):,} triangles), and cards
there read as hair. In the preview (no helmet) cards are what make it look like hair rather than a helmet of plastic.
Recommendation: cards, with a <b>helmet version of each style</b> made once (what the shell covers pressed in, as here),
and a solid shaped mesh only for the bun and the buzz cut (painted on the scalp). Far riders: hair colour on today\'s head, no cards.</p>'''))

sections.append(('rig', 'Fitting the app\'s 17 bones',
    f'''<p><b>Nothing in the skeleton changes.</b> Today\'s head is already rigid to the head bone (bone 4); the new head is too:
every head, eye, brow, lash, hair, beard and glasses vertex is weighted 1.0 to bone 4. Only the short skirt under the jaw blends
from bone 4 at the jaw into the neck bone (3) where it meets today\'s throat, as today\'s neck does, so the pedalling, standing, tucking and breathing poses all stay exactly as they are.
Height and build (above) add no bones either.</p>
<p><b>Making a rider\'s head:</b> bake it on the CPU once, when the rider joins: start from the head shape (two bases,
male and female), add the preset\'s and the three sliders\' face shapes (MakeHuman targets, stored as sparse offsets),
fit the hair, brows and lashes to it, and upload one mesh. A full head is about 8,500 vertices; at the app\'s 18 floats plus 2 for the
texture position (80 bytes) that is <b>about 0.7 MB a rider</b>, and a middle head about 0.2 MB: about 7 MB for 6 full and 14 middle riders.
Riders who look the same share one. The shape data it is made from, loaded once: the face shapes used are about 0.1 MB;
MakeHuman\'s age, sex and origin shapes are 6 MB packed for the whole body, of which only the head\'s share is needed.</p>
<p>The other way, a fixed set of variants (say 16 heads), costs no CPU at join but gives few faces and still needs the
same textures. Baking on join is the recommendation: it is a few milliseconds a rider, off the frame.</p>'''))

sections.append(('wire', 'What travels to other riders',
    '''<p>Appended to the kit block (25 bytes today; older apps skip what they don\'t know): <b>12 bytes</b>.</p>
<table><thead><tr><th>Field</th><th>Type</th><th>What</th></tr></thead><tbody>
<tr><td>head base</td><td>u8</td><td>0 male, 255 female (in between blends)</td></tr>
<tr><td>face preset</td><td>u8</td><td>index of the preset (8 now, room for 256)</td></tr>
<tr><td>jaw, nose</td><td>2 × i8</td><td>sliders, −127 to 127</td></tr>
<tr><td>age</td><td>u8</td><td>18 to 70 years</td></tr>
<tr><td>skin tone</td><td>u8</td><td>along the tone range (the 8 shown are stops on it)</td></tr>
<tr><td>hair style, hair colour</td><td>2 × u8</td><td>index each</td></tr>
<tr><td>facial hair</td><td>u8</td><td>none, stubble, short, full, moustache</td></tr>
<tr><td>eyewear</td><td>u8</td><td>frame in the high 4 bits, lens tint in the low 4</td></tr>
<tr><td>height</td><td>u8</td><td>size, 0.90 to 1.10 (128 is today\'s)</td></tr>
<tr><td>build</td><td>u8</td><td>slim to stocky, −1 to +1 (128 is today\'s)</td></tr>
</tbody></table>
<p>A rider who sends none (an older app) gets a look made from their rider id, so they stay the same all ride.</p>'''))

QS = [
    ('The default look for a new rider?', 'A random preset, tone and hair from the install id, shown on first start with "Change" beside it, so nobody rides as the same default clone.'),
    ('Are skin and face random for virtual riders?', 'Yes: random from each bot\'s seed over the full range of tones, presets and hair, fixed per bot, so a bunch looks like a real mix.'),
    ('How wide a range of heights?', '0.90 to 1.10 in the byte, with the picker offering about ±6% as shown; past that the bike would want its own sizes.'),
    ('Ship the beards as they are?', 'Stubble, the short beard and the moustache yes. The full beard waits for a strand texture of our own (marked not ready above).'),
    ('Should the helmet stay today\'s?', 'Yes for now: it sits low on the brow, which hides the forehead seam; a new helmet is its own piece of work.'),
    ('Eye colour as a choice?', 'Not yet: it never shows behind glasses or at riding distance; brown eyes for all, added later at no cost.'),
]
sections.append(('questions', 'Open questions', '<ol class="qs">' + ''.join(
    f'<li><b>{E(q)}</b><br>Recommendation: {E(a)}</li>' for q, a in QS) + '</ol>'))

lic_rows = {}
for r in LIC['files']:
    k = r['asset']
    lic_rows.setdefault(k, []).append(r)
lt = ''.join(
    f'<tr><td>{E(k)}</td><td>{E(", ".join(os.path.basename(x["file"]) for x in v))}</td>'
    f'<td>{"CC0" if all(x["pack_license"] == "CC0" for x in v) else "CHECK"}'
    f'{" (file header)" if any(x["header_cc0"] for x in v) else ""}</td></tr>' for k, v in lic_rows.items())
sections.append(('licences', 'Assets and licences',
    f'''<p>Every file used is CC0 (MakeHuman system assets pack, and MPFB 2.0.18\'s data: base mesh, face targets, rig weights)
or our own work. {len(LIC["files"])} files checked one by one: the asset pack\'s licence field, the CC0 statement in the file\'s own
header where it has one, and MPFB\'s licence (its assets section is CC0). MPFB\'s code is GPL and is only the tool that
fits the assets in Blender; its makers state that what it outputs carries no licence of theirs. No community assets, no
real person\'s likeness, no image generators.</p>
<table class="lic"><thead><tr><th>Asset</th><th>Files</th><th>Licence</th></tr></thead><tbody>{lt}
<tr><td>Ours</td><td>beards, moustache, stubble, buzz cut, bun, both glasses, lens tints, skin tones, the body skin's pores and blotches, hair colours, the skirt under the jaw, height and build</td><td>our work (MIT with the app)</td></tr>
</tbody></table><p>Full list with SHA-256 for each file: <code>LICENSES.md</code> beside the assets.</p>'''))

nav = ''.join(f'<a href="#{i}">{E(t.split(",")[0])}</a>' for i, t, _ in sections)
body = ''.join(f'<section id="{i}" class="band"><h2>{E(t)}</h2>{c}</section>' for i, t, c in sections)


def close(name):
    # the head, from the three-quarter front picture, enlarged
    im = Image.open(os.path.join(renders, name + '.png')).crop((470, 120, 830, 370))
    return jpg(name + '-close', im.resize((720, 500), Image.LANCZOS))[0]


hero_a = close('cmp-front34-today')
hero_b = close('cmp-front34-new')
title = 'Rider look-dev: a new head'
page = f'''<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title}</title>
<link rel="preconnect" href="https://fonts.googleapis.com"><link href="https://fonts.googleapis.com/css2?family=Archivo:wdth,wght@62..125,400..800&display=swap" rel="stylesheet">
<style>
/* VOICE: a fitting session, calm and exact; the pictures do the talking
   IDEA: a photographer's contact sheet of one rider, frame after frame
   PICTURE: today's rider and the new head, the same frame, side by side
   COLOUR and TYPE: white ground, ink, the kit's blue as the one accent; Archivo
   LAYOUT: sections of numbered frames, captions under each, tables where numbers are */
:root{{color-scheme:light dark;--bg:light-dark(#fff,#101113);--ink:light-dark(#141518,#eceef1);--mute:light-dark(#5b6068,#a4a9b1);--line:light-dark(#e3e5e8,#2a2d33);--blue:light-dark(#1d4fd6,#7aa2ff);--card:light-dark(#f4f5f7,#181a1e)}}
:root[data-theme=light]{{color-scheme:light}}:root[data-theme=dark]{{color-scheme:dark}}
*{{box-sizing:border-box;min-width:0}}
body{{margin:0;background:var(--bg);color:var(--ink);font:16px/1.55 Archivo,system-ui,sans-serif;overflow-x:clip}}
.band{{padding:clamp(28px,4vw,56px) max(5vw,16px);max-width:1400px;margin:0 auto}}
header.band{{padding-bottom:12px}}
h1{{font-size:clamp(32px,4.4vw,50px);line-height:1.05;font-stretch:112%;font-weight:800;margin:0 0 14px;text-wrap:balance;max-width:22ch}}
h2{{font-size:28px;line-height:1.1;font-stretch:108%;margin:0 0 14px;border-top:4px solid var(--ink);padding-top:14px}}
h3{{font-size:19px;margin:34px 0 8px}}
p{{max-width:72ch}} .lede{{font-size:18px;color:var(--mute)}}
nav{{display:flex;gap:6px 18px;flex-wrap:wrap;padding:10px max(5vw,16px);border-block:1px solid var(--line);background:var(--bg)}}
@media(min-width:900px){{nav{{position:sticky;top:0;z-index:2}}}}
nav a{{color:var(--blue);text-decoration:none;font-weight:600;padding:6px 0}}
figure{{margin:0}} img{{display:block;width:100%;height:auto;border-radius:4px;background:var(--card)}}
figcaption{{font-size:14px;color:var(--mute);padding:6px 2px 0}} figcaption b{{color:var(--ink)}}
.pair{{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:12px;margin:14px 0 22px}}
.tiles{{display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:10px}}
.tiles.lod{{grid-template-columns:repeat(auto-fill,minmax(220px,1fr))}}
.tiles.build{{grid-template-columns:repeat(3,minmax(0,1fr));max-width:980px}}
.tiles.quad{{grid-template-columns:repeat(auto-fill,minmax(300px,1fr))}}
figure.far img{{image-rendering:pixelated;max-width:720px}} figure.far{{margin:18px 0}}
.hero{{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:12px}}
.fig1 figcaption{{font-size:15px}}
table{{border-collapse:collapse;width:100%;margin:12px 0;font-size:15px}} th,td{{text-align:left;padding:7px 10px;border-bottom:1px solid var(--line);vertical-align:top}}
th{{font-weight:700}} .n{{text-align:right;white-space:nowrap;font-variant-numeric:tabular-nums}}
.scroll{{overflow-x:auto}} .note{{color:var(--mute);font-style:italic}}
.qs li{{margin:0 0 14px;max-width:80ch}} code{{overflow-wrap:anywhere}}
.figs{{display:flex;gap:18px;flex-wrap:wrap}} .figs div{{flex:1 1 160px;border-left:3px solid var(--blue);padding-left:10px}}
.figs b{{display:block;font-size:30px;font-stretch:112%;line-height:1.1}}
@media(max-width:600px){{.pair,.hero{{grid-template-columns:1fr}}table{{font-size:13px}}}}
</style></head><body>
<header class="band"><h1>A realistic face on today's rider, for {new_head - removed:+,} triangles</h1>
<p class="lede">Look-dev for "choose your rider". The body, its 17 bones and every movement stay as they are; the head is new, made from the
MakeHuman base model (CC0) and fixed to the same head bone. Three heights and three builds on the same bones.
Rendered in Blender; nothing here is in the app yet.</p>
<div class="figs"><div><b>{today_full:,}</b>triangles in today's full rider</div><div><b>{base["tris"]:,}</b>with the new head</div><div><b>0</b>bones changed</div><div><b>12 bytes</b>more per rider on the wire</div></div>
</header>
<div class="band" style="padding-top:8px"><div class="hero fig1"><figure><img src="{hero_a}" alt="Today's rider, three-quarter front"><figcaption><b>Today</b></figcaption></figure><figure><img src="{hero_b}" alt="The same rider with the new head"><figcaption><b>New head</b>, same body, kit and pose</figcaption></figure></div></div>
<nav class="scroll">{nav}</nav>
{body}
<footer class="band note">Made 8 Dec 2026 with tools/rider-lookdev, on its own branch. Renders: Blender 5.2 Cycles.</footer>
</body></html>'''
open(os.path.join(out, 'rider-lookdev.html'), 'w', encoding='utf-8').write(page)
print('ok', len(os.listdir(IMG)), 'pictures')

# LICENSES.md beside the page: every file used, its licence and its SHA-256.
md = ['# Rider look-dev: assets and licences', '',
      'Every file the look-dev renders use, with the evidence of its licence. All are CC0 1.0 or our own work.', '',
      '- **MakeHuman system assets** (skins, eyes, eyebrows, eyelashes, hair, body proxies): the asset pack\'s',
      '  `makehuman_system_assets.json` gives each asset\'s licence as CC0; files that have a header also say',
      '  "released as CC0" in it.',
      '- **MPFB 2.0.18 data** (base mesh, face and body shapes, game-engine rig and weights): MPFB\'s `LICENSE.md`',
      '  puts its assets under CC0 1.0 Universal. MPFB\'s code is GPL; it is the Blender tool that fits the',
      '  assets, and is not part of anything shipped.',
      '- **Our own work** (MIT, with the app): beards, moustache, stubble and buzz-cut shading, the bun, both',
      '  glasses and the lens tints, the skin tones, the body skin\'s pores and blotches and the hair colours,',
      '  the skirt under the jaw that joins the new head to today\'s neck, height (scaled bones) and build (girth offsets), hair draping and helmet fitting,',
      '  the exporter and the scene scripts in `tools/rider-lookdev`.',
      '', 'No community or CC-BY assets, no real person\'s likeness, no generated images.', '',
      '| File | Asset | Licence | Header says CC0 | Bytes | SHA-256 |', '|---|---|---|---|---|---|']
for r in LIC['files']:
    hc = {True: 'yes', False: 'NO', None: '(no header)'}[r['header_cc0']]
    md.append(f"| `{r['file']}` | {r['asset']} | {r['pack_license']} | {hc} | {r['bytes'] or ''} | `{r['sha256']}` |")
md += ['', f"{len(LIC['files'])} entries; {len(LIC['not_cc0'])} without CC0 evidence.", '']
open(os.path.join(out, 'LICENSES.md'), 'w', encoding='utf-8').write('\n'.join(md))
print('LICENSES.md', len(LIC['files']), 'entries')
