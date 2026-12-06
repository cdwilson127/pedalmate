"""The trailer's edit: what is on screen when, the words over it, and the
moments the score hits. compose.py draws it; music.py scores it.

Times are seconds. The score runs at 120 beats a minute, so a bar is two
seconds and the cuts fall on its beats.
"""

FPS = 30
LENGTH = 84.0
BAR = 2.0

# What is on screen: (start, end, shot, where in the shot it starts, how it
# comes in). "cut", ("fade", seconds) to dissolve from the shot before, or
# ("black", seconds) to come up from black. Between 42 and 62 the screens
# are shown (SCREENS), and "black" is black.
SEGMENTS = [
    (0.0, 4.0, "night", 0.1, ("black", 1.4)),
    (4.0, 7.0, "rain", 0.3, ("fade", 0.5)),
    (7.0, 9.4, "fog", 0.3, ("fade", 0.5)),
    (9.4, 11.0, "black", 0, ("black", 0.6)),
    (11.0, 16.0, "hero", 0.4, "cut"),
    (16.0, 18.0, "hairpins", 0.15, "cut"),
    (18.0, 20.0, "col", 0.15, "cut"),
    (20.0, 22.0, "coast", 0.15, "cut"),
    (22.0, 24.0, "sakura", 0.15, "cut"),
    (24.0, 26.0, "sprint", 0.15, "cut"),
    (26.0, 28.0, "bike", 0.15, "cut"),
    (28.0, 30.0, "lakeday", 0.15, "cut"),
    (30.0, 32.0, "overhead", 0.15, "cut"),
    (32.0, 34.7, "ghost", 0.0, "cut"),
    (34.7, 37.4, "pacer", 0.0, ("fade", 0.3)),
    (37.4, 40.0, "climb", 0.2, ("fade", 0.3)),
    (40.0, 42.0, "black", 0, "cut"),
    (42.0, 62.0, "screens", 0, "cut"),
    (62.0, 63.0, "f-coast", 0.15, "cut"),
    (63.0, 64.0, "f-night", 0.15, "cut"),
    (64.0, 65.0, "f-rain", 0.15, "cut"),
    (65.0, 66.0, "f-descent", 0.15, "cut"),
    (66.0, 67.0, "f-pagoda", 0.15, "cut"),
    (67.0, 68.0, "f-hairpin", 0.15, "cut"),
    (68.0, 69.0, "f-bike", 0.15, "cut"),
    (69.0, 70.0, "f-lake", 0.15, "cut"),
    (70.0, 84.0, "finale", 0.3, "cut"),
]

# White flashes on the big hits: (time, seconds).
FLASHES = [(11.0, 0.5), (42.0, 0.25), (62.0, 0.2), (70.0, 0.7)]
# Down to black at the end: (from, to).
FADE_OUT = (82.4, 84.0)

# Words: (start, end, style, text, line under it).
# quiet: the opening lines; statement: big, across the middle; place: a
# place's name in the bar under the picture; logo: the name; end: the card.
TITLES = [
    (0.8, 3.7, "quiet", "Dark evenings.", ""),
    (4.3, 6.8, "quiet", "Cold rain.", ""),
    (7.3, 9.2, "quiet", "Grey skies.", ""),
    (9.6, 10.9, "statement", "RIDE ANYWAY.", ""),
    (11.0, 15.7, "logo", "VELOFORGE", "The open road, indoors."),
    (16.2, 17.9, "statement", "SEVEN ROADS.", ""),
    (18.1, 19.9, "statement", "FIVE WORLDS.", ""),
    (20.1, 21.9, "place", "ISLAND COAST", "Sea air, rolling roads"),
    (22.1, 23.9, "place", "SAKURA LAKE", "Cherry blossom and a pagoda"),
    (24.1, 25.9, "place", "VALLEY LOOP", "Farmland and stone walls"),
    (26.1, 27.9, "statement", "YOUR BIKE. YOUR COLOURS.", ""),
    (28.1, 29.9, "statement", "OR IMPORT ANY GPX.", ""),
    (30.1, 31.9, "place", "HAIRPIN PASS", "Switchbacks to the sky"),
    (32.3, 34.5, "statement", "RACE YOUR GHOST.", ""),
    (35.0, 37.2, "statement", "DRAFT A PACER.", ""),
    (37.7, 39.85, "statement", "FEEL EVERY CLIMB.", "Your smart trainer follows the road"),
    (40.15, 41.85, "statement", "TRAIN WITH PURPOSE.", ""),
    (72.0, 84.0, "end", "VeloForge", ""),
]

# The screens between 42 and 62: (start, end, what, label, headline).
SCREENS = [
    (42.0, 46.0, "workout", "STRUCTURED WORKOUTS", "ERG holds every\ninterval for you."),
    (46.0, 49.0, "dashboard", "THE DASHBOARD", "Just the numbers.\nPress V."),
    (49.0, 53.2, "phone", "VIRTUAL SHIFTING", "Shift from your phone\nor a Zwift Click."),
    (53.2, 56.0, "builder", "WORKOUT BUILDER", "Draw it.\nRide it now."),
    (56.0, 59.0, "calendar", "TRAINING PLANS", "A plan that fits\nyour week."),
    (59.0, 62.0, "progress", "PROGRESS", "Power curve, FTP\nand form."),
]

# For the score: the big hits, the soft hits under the opening lines, the
# whooshes, and the risers (from, to) that lead into hits.
HITS = [11.0, 40.0, 42.0, 70.0, 72.0]
SOFT_HITS = [0.8, 4.3, 7.3]
WHOOSHES = [9.6, 16.0, 32.0, 34.7, 37.4, 46.0, 49.0, 53.2, 56.0, 59.0]
RISERS = [(8.0, 11.0), (38.0, 40.0), (40.6, 42.0), (66.0, 70.0)]
