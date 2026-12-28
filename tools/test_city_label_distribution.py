"""Offline witnesses for the Rock City names and clicks, not rendered UI measurements.

Run with python3 -B tools/test_city_label_distribution.py. Only the installed
suite needs the four private files of the release city.rs INSTALLED names
(folder_in_data under $XDG_DATA_HOME/aetherfall). Never substitute the 51e4bd78
control for them: the control suite reads that city, pinned by layout/city.rs
CONTROL_PINS, only for the witnesses measured on its floor.
Models settled yaw-zero views at UI scale one, names and districts enabled,
unlit Lamp, no dragged windows, frame readout, case, shelves, Tenders or modal cards.
HUD windows are planning envelopes, not ComputedNode sizes.

Each name points at one spot of its building (data/home/city_names.ron: a roof's
middle or a court's middle) and the label fan of crates/aetherfall/src/label_fan.rs
places its chip, with a line back to that spot. `fan` below mirrors that module, so
the installed city can be checked offline at every size, distance and mode, and it
prints the Rust tests' fixture: python3 -B tools/test_city_label_distribution.py --print-fixture
"""
from collections import Counter
from dataclasses import dataclass
from functools import cache
import hashlib
from itertools import product, combinations
import json
import math
import os
from pathlib import Path
import re
import struct
import sys
import unittest

from PIL import ImageFont

if __package__:
    from . import test_city_plot_rows as plots
else:
    import test_city_plot_rows as plots

ROOT = plots.ROOT
SRC = ROOT / 'crates/aetherfall/src'
DATA = ROOT / 'data/home'
SIZES = ((1280, 720), (1366, 768), (1600, 900), (1920, 1080), (2560, 1080))
ORDER = ('bench_hall_1', 'bench_hall_2', 'covenant_lamp', 'tally_wall', 'plot_2',
         'plot_1', 'weigh_house', 'vault', 'watch_stair', 'cradle', 'tree_wall')
DISTRICTS = {'masts', 'bower', 'ledges', 'skirts', 'stillworks', 'roots'}
WORDS = dict(re.findall(r'"([^"]+)": \(text: "([^"]*)"', (DATA / 'text.ron').read_text()))
GAP = plots.game_anchor_gap_px()


def check_pin(rust, field, data, path):
    release = re.search(r"\bconst INSTALLED: CityRelease<'static> = CityRelease \{(.*?)\};",
                        rust, re.DOTALL)
    if not release:
        raise AssertionError('missing INSTALLED city release')
    pins = re.findall(rf'^\s*{field}:\s*"([0-9a-f]{{64}})",', release[1], re.MULTILINE)
    if pins != [hashlib.sha256(data).hexdigest()]:
        raise AssertionError(f'unpinned city input: {path} (INSTALLED.{field})')


def player_data():
    return Path(os.environ.get('XDG_DATA_HOME', Path.home() / '.local/share')) / 'aetherfall'


def installed_path(rust, field):
    path = re.search(rf'^\s*{field}: "([^"]+)",', rust, re.MULTILINE)
    if not path:
        raise AssertionError(f'city.rs INSTALLED names no {field}')
    return path[1]


def installed():
    rust = source('home/art/city.rs')
    city = Path(os.environ.get('AETHERFALL_CITY_DIR', player_data() / installed_path(rust, 'folder_in_data')))
    layout = Path(os.environ.get('AETHERFALL_CITY_LAYOUT_DIR', city))

    def checked(path, field):
        if not path.is_file():
            raise unittest.SkipTest(f'private city missing: {path}')
        data = path.read_bytes()
        check_pin(rust, field, data, path)
        return data

    table = checked(layout / 'table_city.ron', 'table_pin').decode()
    heights = checked(layout / 'heights.bin', 'heights_pin')
    parts = json.loads(checked(city / 'threshold/placement.json', 'placement_pin'))
    checked(city / installed_path(rust, 'register'), 'register_pin')
    return table, heights, {p['id']: p['bounds'] for p in parts['parts']}


def control():
    """The 51e4bd78 table and heights, pinned by layout/city.rs CONTROL_PINS, never the live city."""
    pins = re.search(r"const CONTROL_PINS: ReleasePins<'static> = ReleasePins \{(.*?)\};",
                     source('home/layout/city.rs'), re.DOTALL)
    if not pins:
        raise AssertionError('layout/city.rs has no CONTROL_PINS')
    folder = Path(os.environ.get('AETHERFALL_CONTROL_CITY_DIR', player_data() / 'city'))

    def checked(name, field):
        path = folder / name
        if not path.is_file():
            raise unittest.SkipTest(f'control city missing: {path}')
        data = path.read_bytes()
        pin = re.search(rf'{field}: "([0-9a-f]{{64}})"', pins[1])
        if not pin or hashlib.sha256(data).hexdigest() != pin[1]:
            raise AssertionError(f'not the control city: {path} (CONTROL_PINS.{field})')
        return data

    return checked('table_city.ron', 'table_pin').decode(), checked('heights.bin', 'heights_pin')


def focus_at(grid, x, z):
    # ground.rs: nearest street, north then west on equal squared distance.
    best = None
    for radius in range(381):
        for dz in range(-radius, radius + 1):
            sides = range(-radius, radius + 1) if abs(dz) == radius else (-radius, radius)
            for dx in sides:
                col, row = x + dx + 492, z + dz + 380
                if 0 <= col < 985 and 0 <= row < 761:
                    cm, = struct.unpack_from('<h', grid, 2 * (row * 985 + col))
                    if cm != -32768:
                        candidate = (dx*dx + dz*dz, row, col, cm)
                        best = min(best, candidate) if best else candidate
        if best and best[0] < (radius + 1)**2:
            return x, plots.CITY_ROOT_M + best[3] / 100, z
    raise AssertionError('no nearby street')


def key(place):
    if place == 'None':
        return None
    name = re.sub(r'\((\d)\)', lambda m: '_' + str(int(m[1])+1), place)
    return re.sub(r'(?<!^)([A-Z])', r'_\1', name).lower()


@dataclass(frozen=True)
class Box:
    owner: str | None
    low: tuple
    high: tuple
    module: str = ''

    def entry(self, eye, direction):
        near, far = 0, math.inf
        for p, d, lo, hi in zip(eye, direction, self.low, self.high):
            if d == 0:
                if not lo <= p <= hi:
                    return None
                continue
            a, b = (lo-p)/d, (hi-p)/d
            near, far = max(near, min(a, b)), min(far, max(a, b))
            if near > far:
                return None
        return near

    def bounds(self, project):
        points = [project(*p) for p in product(*zip(self.low, self.high))]
        xs, ys = zip(*points)
        return min(xs), min(ys), max(xs), max(ys)


def geometry(table):
    places, solids = {}, []
    for row in table.split('places: [')[1].split('],')[0].splitlines():
        if 'place:' not in row:
            continue
        name = key(re.search(r'place: ([^,]+)', row)[1])
        x, z, w, d, h, cm, *rise = map(int, re.findall(r'-?\d+', row.split('centre_m:')[1]))
        y = plots.CITY_ROOT_M + cm/100
        places[name] = (x, y+h+sum(rise)/100, z)
        if name.startswith('plot_'):
            solids.append(Box(name, (x-w/2, y, z-d/2), (x+w/2, y+h, z+d/2)))
    for row in table.split('roofs: [')[1].splitlines():
        if 'footprint:' not in row:
            continue
        owner = re.search(r'place: (?:Some\((.+)\)|None), footprint:', row)[1]
        a, b, c, d, foot, top = map(float, re.findall(r'-?[\d.]+', row.split('footprint:')[1].split('//')[0]))
        solids.append(Box(key(owner or 'None'), (a/2, foot, b/2), (c/2, top, d/2), row.split('//')[1].strip()))
    return places, solids


def first(ray, solids):
    hits = []
    for i, box in enumerate(solids):
        t = box.entry(*ray)
        if t is not None:
            rank = 3 if not box.owner else 1 if box.owner.startswith('bench_hall') else 2
            hits.append((t, rank, i, box))
    return min(hits)[3] if hits else None


def witnesses(project, solids, target):
    """Every integer cursor ray entering the target, including its side faces."""
    left, top, right, bottom = target.bounds(project)
    candidates = [b for b in solids if overlaps(b.bounds(project), (left, top, right, bottom))]
    hits = Counter()
    for x in range(math.ceil(left), math.floor(right)+1):
        for y in range(math.ceil(top), math.floor(bottom)+1):
            ray = project.ray(x, y)
            if target.entry(*ray) is not None:
                hit = first(ray, candidates)
                hits[hit.owner or hit.module] += 1
    return hits


def overlaps(a, b, gap=0):
    return all(a[i] < b[i+2]+gap and b[i] < a[i+2]+gap for i in (0, 1))


@cache
def source(file):
    return (SRC / file).read_text()


def number(file, name):
    return float(re.search(rf'const {name}: f32 = ([\d.]+);', source(file))[1])


@cache
def width(label, px=13, font='Inter-Medium'):
    return ImageFont.truetype(str(ROOT / f'assets/fonts/{font}.ttf'), int(px)).getlength(label)


def districts(table):
    rows = re.findall(r'district: "(\w+)".*?centre_m: \((-?\d+), (-?\d+)\).*?alt_m: \(\d+, (\d+)\)', table)
    return {k: (int(x), int(y), int(z)) for k, x, z, y in rows}


FAN = SRC / 'label_fan.rs'
# The names of label_fan.rs's own tests, in their fixture's order, with their rows' keys.
FIXTURE = (('Weigh House', 'places.weigh_house'), ('The Cradle', 'places.cradle'),
           ('Tally Wall', 'places.tally_wall'), ('Library', 'library.title'),
           ('Vault', 'places.vault'), ('Bench 1 hall', 'places.bench_hall_1'),
           ('Bench 2 hall', 'places.bench_hall_2'), ('Tree wall', 'places.tree_wall'),
           ('Covenant lamp', 'places.covenant_lamp'), ('Watch Stair', 'places.watch_stair'),
           ('Plot 1', 'places.plot_1'), ('Plot 2', 'places.plot_2'), ('Ember Shelf', 'nine_falls.8'))


def fan_constant(name):
    return float(re.search(rf'const {name}: f32 = ([\d.]+);', FAN.read_text())[1])


@dataclass(frozen=True)
class TallyWall:
    """The Tally Wall in table_city.ron: its slab roof, the plaque, the nine names and the marker."""
    slab: Box
    plaque: Box
    names: tuple
    marker: tuple

    @property
    def slab_top(self):
        (a, _, c), (b, top, d) = self.slab.low, self.slab.high
        return (a+b)/2, top, (c+d)/2


def tally_wall(table):
    _, solids = geometry(table)
    slab = next(box for box in solids if box.owner == 'tally_wall')
    x, z, w, d, h, cm = map(int, re.findall(r'-?\d+', re.search(
        r'plaque: \(place: TallyWall, centre_m: (.*?)\),\n', table)[1]))
    y = plots.CITY_ROOT_M + cm/100
    plaque = Box('tally_wall', (x-w/2, y, z-d/2), (x+w/2, y+h, z+d/2), 'plaque')
    block = table.split('tally_wall: (')[1].split('library_marker:')
    names = tuple((e, alt, s) for e, s, alt in
                  (map(int, n) for n in re.findall(r'\((-?\d+), (-?\d+), (\d+)\)', block[0])))
    e, s, alt = map(int, re.match(r' \((-?\d+), (-?\d+), (\d+)\)', block[1]).groups())
    return TallyWall(slab, plaque, names, (e, alt, s))


def roof_middle(table, place):
    """The middle of the top of the one roof the table gives this Place."""
    owner = key(place)
    _, solids = geometry(table)
    roofs = [box for box in solids if box.owner == owner]
    if len(roofs) != 1:
        raise ValueError(f'{place} has {len(roofs)} roofs in the table, not one')
    (a, _, c), (b, top, d) = roofs[0].low, roofs[0].high
    return (a+b)/2, top, (c+d)/2


def authored(parts, table, ron=None):
    """`text` -> (east, up, south) of every row of city_names.ron, as names.rs places it."""
    ron = plots.current_ron() if ron is None else ron
    points = dict(plots.plot_anchors_m(ron))
    for text, module in re.findall(r'\(text: "([^"]+)", anchor: Roof\("([^"]+)"\)\)', ron):
        lo, hi = parts[module]['min'], parts[module]['max']
        points[text] = ((lo[0]+hi[0])/2, plots.CITY_ROOT_M+hi[1], (lo[2]+hi[2])/2)
    wall = tally_wall(table)
    for text in re.findall(r'\(text: "([^"]+)", anchor: TallyWall\)', ron):
        points[text] = wall.slab_top
    for text in re.findall(r'\(text: "([^"]+)", anchor: LibraryMarker\)', ron):
        points[text] = wall.marker
    for text, index in re.findall(r'\(text: "([^"]+)", anchor: TallyName\((\d)\)\)', ron):
        points[text] = wall.names[int(index)]
    for text, place in re.findall(r'\(text: "([^"]+)", anchor: PlaceRoof\((\w+(?:\(\d\))?)\)\)', ron):
        points[text] = roof_middle(table, place)
    unknown = set(re.findall(r'^ *\(text: "([^"]+)"', ron, re.MULTILINE)) - points.keys()
    if unknown:
        raise ValueError(f'city_names.ron: no known anchor for {sorted(unknown)}')
    return points


def fanned_chips(table, parts, mode):
    """`key` -> (point, words) of every label marked Fanned in `mode`."""
    chips = {k: (p, WORDS['districts.'+k]) for k, p in districts(table).items()}
    rows = authored(parts, table)
    if mode in ('preview', 'F3'):
        return chips | {k.removeprefix('places.'): (p, WORDS[k]) for k, p in rows.items()}
    # Live Home: the place labels and the Library follow the rows (names.rs anchor_live_names);
    # the lamp's place label is Display::None under its plate; the nine names stand on the wall.
    for k, p in rows.items():
        if k.startswith('places.') and k != 'places.covenant_lamp' or k == 'library.title':
            chips[k.removeprefix('places.')] = p, WORDS[k]
    points = table.split('name_points: [')[1].split('],')[0]
    for i, point in enumerate(re.findall(r'\((-?\d+), (-?\d+), (\d+)\)', points)):
        x, z, y = map(int, point)
        chips[f'nine_falls.{i}'] = (x, y, z), WORDS[f'nine_falls.{i}']
    return chips


def plain_chips(table, places, mode):
    """`key` -> (point, words, hangs down) of the live labels that keep the older rule."""
    if mode in ('preview', 'F3'):
        return {}
    lamp = next(row for row in table.splitlines() if 'place: CovenantLamp,' in row)
    depth, height = map(int, re.search(r'size_m: \(\d+, (\d+), (\d+)\)', lamp).groups())
    x, y, z = places['covenant_lamp']
    chips = {'lamp_plate': ((x, y-height, z+depth/2), WORDS['places.covenant_lamp'], True)}
    ring = int(re.search(r'ring: \(segments:.*?height_m: (\d+)', table)[1])
    for n in (1, 2):
        x, y, z = places[f'bench_hall_{n}']
        template = WORDS['hall.' + (mode if n == 1 else 'idle')]
        line = template.format(bench=n, job='Long Count', done=4, needed=10)
        chips[f'status{n}'] = (x, y+ring, z), line, False
    return chips


def chip_size(words):
    return width(words) + plots.CHIP_SIDES_PX, plots.CHIP_HEIGHT_PX


def inflate(r, m):
    return (r[0]-m, r[1]-m, r[2]+m, r[3]+m)


def inside(r, outer):
    return r[0] >= outer[0] and r[1] >= outer[1] and r[2] <= outer[2] and r[3] <= outer[3]


def contains(r, p):
    return r[0] <= p[0] <= r[2] and r[1] <= p[1] <= r[3]


def centred(c, size):
    return (c[0]-size[0]/2, c[1]-size[1]/2, c[0]+size[0]/2, c[1]+size[1]/2)


def fan(labels, view, blocked, gap=GAP):
    """label_fan::fan. `labels` are (anchor, size, last) with `last` (min, offset) or None,
    `blocked` already grown by their gap. Returns (min, offset) or None for each label."""
    step, edge = fan_constant('STEP_PX'), fan_constant('EDGE_MARGIN_PX')
    cap, dot = fan_constant('TRAVEL_CAP_PX'), fan_constant('DOT_PX')
    free = inflate(view, -edge)
    shown = [a for a, _, _ in labels if contains(view, a)]
    middle = (tuple(sum(c)/len(shown) for c in zip(*shown)) if shown
              else ((view[0]+view[2])/2, (view[1]+view[3])/2))
    order = sorted(range(len(labels)), key=lambda i: (math.dist(labels[i][0], middle)**2, i))
    placed, taken = [None]*len(labels), []
    for i in order:
        anchor, size, last = labels[i]
        if not contains(view, anchor):
            continue
        hx, hy = size[0]/2, size[1]/2

        def fits(c):
            r = centred(c, size)
            return (inside(r, free) and not overlaps(inflate(r, gap), centred(anchor, (dot, dot)))
                    and not any(overlaps(r, b) for b in blocked + taken))

        def clamped(c):
            return (min(max(c[0], free[0]+hx), max(free[2]-hx, free[0]+hx)),
                    min(max(c[1], free[1]+hy), max(free[3]-hy, free[1]+hy)))

        above = (anchor[0], anchor[1] - (hy + gap + dot))
        spots = []
        if last is not None:
            (lmin, loff) = last
            followed = (anchor[0]+loff[0], anchor[1]+loff[1])
            kept = [followed, clamped(followed), (lmin[0]+hx, lmin[1]+hy)]
            spots += [c for c in kept if math.dist(c, anchor) <= cap]
        spots.append(above)
        out = (anchor[0]-middle[0], anchor[1]-middle[1])
        n = math.hypot(*out)
        out = (out[0]/n, out[1]/n) if n > 1e-6 else (0.0, -1.0)
        for k in range(1, int(cap/step)+1):
            c = clamped((above[0]+out[0]*k*step, above[1]+out[1]*k*step))
            if math.dist(c, anchor) <= cap:
                spots.append(c)
        spot = next((c for c in spots if fits(c)), None)
        lo, hi = (free[0]+hx, free[1]+hy), (free[2]-hx, free[3]-hy)
        if spot is None and lo[0] <= hi[0] and lo[1] <= hi[1]:
            # Match the game's row order and keep the first fit on a tie.
            best = math.inf
            for row in range(int((hi[1]-lo[1])/step)+1):
                y = lo[1] + row*step
                dy2 = (y-anchor[1])**2
                if dy2 >= best:
                    continue
                for column in range(int((hi[0]-lo[0])/step)+1):
                    x = lo[0] + column*step
                    distance = (x-anchor[0])**2 + dy2
                    if distance < best and fits((x, y)):
                        best, spot = distance, (x, y)
        if spot is None:
            continue
        r = centred(spot, size)
        taken.append(inflate(r, gap))
        placed[i] = ((r[0], r[1]), (spot[0]-anchor[0], spot[1]-anchor[1]))
    return placed


def fan_layout(project, size, mode, digest, chips, plain):
    """The fanned chips' boxes (None when hidden), the in-picture keys, and what was blocked."""
    hint, overlays = hud(size, mode, digest)
    w, h = size
    blocked = [inflate(hint, GAP)] + [inflate(box, GAP) for box in overlays.values()]
    for point, words, down in plain.values():
        x, y = project(*point)
        if 0 <= x <= w and 0 <= y <= h:
            dx, dy = chip_size(words)
            top = y if down else y-dy
            blocked.append(inflate((x-dx/2, top, x+dx/2, top+dy), GAP))
    keys = list(chips)
    labels = [(project(*chips[k][0]), chip_size(chips[k][1]), None) for k in keys]
    placed = fan(labels, (0, 0, w, h), blocked)
    boxes = {k: p and (p[0][0], p[0][1], p[0][0]+s[0], p[0][1]+s[1])
             for k, p, (_, s, _) in zip(keys, placed, labels)}
    in_view = {k for k, (a, _, _) in zip(keys, labels) if contains((0, 0, w, h), a)}
    return boxes, in_view, blocked


def name_chip_line(words, box):
    """The line widgets.rs name_chip_lines logs for a chip at `box`, None when it has no spot."""
    if box is None:
        return f'Name chip: {words} hidden'
    left, top, right, bottom = box
    return (f'Name chip: {words} at {round((left+right)/2)}:{round((top+bottom)/2)}'
            f' size {round(right-left)}x{round(bottom-top)}')


def print_fixture():
    """The fixture rows of label_fan.rs's tests, from the installed city."""
    table, _, parts = installed()
    points = authored(parts, table)
    for name, text in FIXTURE:
        east, up, south = points[text]
        print(f'        ("{name}", {east:.1f}, {up:.1f}, {south:.1f}),')


@cache
def hud(size, mode, digest):
    """Fixed hint exclusion and overdraw models. Variable side windows use
    planning envelopes, not ComputedNode sizes. F3 hides live windows."""
    w, h = size
    margin = number('widgets.rs', 'PANEL_MARGIN_PX')
    border = number('ui_theme.rs', 'SURFACE_BORDER_PX')
    live = mode not in ('F3', 'preview')
    name = {'F3': 'PREVIEW_TO_HOME', 'preview': 'TO_BATTLE'}.get(mode, 'LIVE_TO_BATTLE')
    lines = re.search(rf'const {name}: &str =\s*"([^"]+)"', source('home/mod.rs'))[1].split(r'\n')
    dx = max(map(width, lines)) + plots.CHIP_SIDES_PX
    dy = plots.CHIP_HEIGHT_PX + (len(lines)-1)*plots.CHIP_TEXT_PX*1.2
    x, y = (w-margin-dx, h-margin-dy) if live else (margin, margin)
    hint = x, y, x+dx, y+dy
    overlays = {}
    if mode == 'F3':
        return hint, overlays

    def centred(name, top, length, height):
        overlays[name] = ((w-length)/2, top, (w+length)/2, top+height)

    padding = float(re.search(r'CONTROL_LABEL_PADDING: .*?Px\(([\d.]+)', source('ui_theme.rs'))[1])
    action = number('ui_theme.rs', 'ACTION_HEIGHT_PX')
    gap = number('home/news_panel.rs', 'SLOT_GAP_PX')
    keys = ['news.switch_on'] + (['news.button'] if digest else [])
    lengths = [width(WORDS[k], number('ui_theme.rs', 'ACTION_TEXT_PX')) + 2*(padding+border) for k in keys]
    top = number('home/mod.rs', 'BELOW_TOP_ROW_PX') if live else margin
    centred('news', top, sum(lengths)+gap*(len(keys)-1)+2*border, action+2*border)
    if live:
        clock = re.search(r'let initial_line = "([^"]+)"', source('home/hud.rs'))[1]
        font = number('ui_theme.rs', 'HUD_TEXT_PX')
        px, py = map(float, re.search(r'const CLOCK_PADDING: .*?Px\(([\d.]+)\).*?Px\(([\d.]+)', source('widgets.rs')).groups())
        centred('clock', margin, width(clock, font, 'IBMPlexMono-Medium')+2*(px+border), 1.2*font+2*(py+border))
        pad = number('widgets.rs', 'PANEL_PAD_PX') + border
        board = number('home/hud.rs', 'PROVED_LINE_WIDTH_PX') + 2*pad
        readout = sum(number('frame_rate.rs', k+'_PX') for k in ('MARGIN', 'LINE', 'GAP'))
        overlays['board'] = (w-margin-board, readout, w-margin, number('home/hud.rs', 'STACK_TOP_PX'))
        docket = number('widgets.rs', 'DOCKET_TOP_PX')
        days = int(re.search(r'month_days: (\d+)', (DATA / 'home.ron').read_text())[1])
        peg = width(WORDS['pegs.weighing'], number('home/hud.rs', 'DOCKET_TEXT_PX'))
        row = sum(number('home/hud.rs', f'DOCKET_{k}_PX') for k in ('NUMBER', 'PEG', 'GAP', 'GAP'))
        headroom = re.search(r'"(Headroom [0-9]+, holding [0-9]+ LP)"', source('home/hud.rs'))[1]
        purse = width(headroom) + 2*(margin+border)
        overlays['purse'] = (margin, margin, margin+purse, docket)
        overlays['docket'] = (margin, docket, margin+row+peg+2*pad,
                              docket+days*number('home/hud.rs', 'DOCKET_ROW_PX')+2*pad+1.2*font)
    return hint, overlays


def walk_rows(script):
    body = script.split("<<'PLACES'\n")[1].split('\nPLACES')[0]
    return [(key, *map(int, fields)) for key, *fields in map(str.split, body.splitlines())]


def events(rows):
    for place, _, _, x, z in rows:
        yield f'Home picked {place}'
        yield f'Home fly to {place}'
        yield f'Home arrived {place} x={x} y={z} distance=300'


def check_walk(rows, observed):
    if tuple(row[0] for row in rows) != ORDER or list(events(rows)) != observed:
        raise AssertionError(f'wrong pick, flight or arrival sequence: {observed}')


class PortableTests(unittest.TestCase):
    def test_wrong_table_pin_rejected_even_when_digest_appears_elsewhere(self):
        digest = hashlib.sha256(b'table').hexdigest()
        rust = f"""const INSTALLED: CityRelease<'static> = CityRelease {{
            table_pin: "{'0' * 64}",
            heights_pin: "{digest}",
        }};
        const OTHER: CityRelease<'static> = CityRelease {{
            table_pin: "{digest}",
        }};"""
        with self.assertRaisesRegex(AssertionError, 'unpinned city input'):
            check_pin(rust, 'table_pin', b'table', 'table_city.ron')

    def test_source_dimensions_and_modes(self):
        self.assertEqual(number('ui_theme.rs', 'HUD_SMALL_PX'), plots.CHIP_TEXT_PX)
        self.assertEqual(number('ui_theme.rs', 'SURFACE_BORDER_PX'), plots.CHIP_BORDER_PX)
        self.assertIn('CHIP_PADDING: UiRect = UiRect::axes(Val::Px(10.0), Val::Px(4.0))',
                      source('widgets.rs'))
        self.assertIn('Val2::percent(-50.0, -100.0)', source('home/scene.rs'))
        self.assertIn('node.display = Display::None', source('home/scene.rs'))
        self.assertEqual(number('camera.rs', 'PITCH_DEG'), 60)
        self.assertEqual(number('home/hud.rs', 'FLY_DISTANCE_M'), 300)
        self.assertEqual(set(districts((DATA / 'table.ron').read_text())), DISTRICTS)
        for size in SIZES:
            self.assertFalse(hud(size, 'F3', True)[1])
            for mode in ('idle', 'working', 'paused', 'preview'):
                narrow = hud(size, mode, False)[1]['news']
                wide = hud(size, mode, True)[1]['news']
                self.assertLess(wide[0], narrow[0])
                self.assertEqual(wide[0]+wide[2], size[0])

    def test_the_python_fan_follows_label_fan_rs(self):
        self.assertEqual([fan_constant(k) for k in
                          ('STEP_PX', 'EDGE_MARGIN_PX', 'TRAVEL_CAP_PX', 'DOT_PX')], [8, 8, 160, 4])
        self.assertRegex(source('widgets.rs'), r'label_fan::fan\(&\w+, &area, ANCHOR_GAP_PX\)')
        for name, _ in FIXTURE:
            self.assertIn(f'("{name}", ', FAN.read_text())

    def test_all_nine_names_find_a_spot_even_without_private_art(self):
        size = SIZES[0]
        labels = [((400, 300+i), chip_size(WORDS[f'nine_falls.{i}']), None) for i in range(9)]
        placed = fan(labels, (0, 0, *size), [])
        boxes = [(m[0], m[1], m[0]+s[0], m[1]+s[1]) for (m, _), (_, s, _) in zip(placed, labels)]
        for a, b in combinations(boxes, 2):
            self.assertFalse(overlaps(a, b, GAP), (a, b))

    def test_a_name_off_the_picture_or_with_no_room_has_no_chip(self):
        size = SIZES[0]
        words = chip_size(WORDS['places.vault'])
        self.assertEqual(fan([((-1, 200), words, None)], (0, 0, *size), []), [None])
        self.assertEqual(fan([((640, 360), words, None)], (0, 0, *size), [(0, 0, *size)]), [None])

    def test_nearer_house_and_foreign_court_defeat_owner_only_picking(self):
        ray = (0, 0, 10), (0, 0, -1)
        court = Box('plot_2', (-1, -1, 0), (1, 1, 1))
        house = Box(None, (0, -1, 2), (1, 1, 3))
        other = Box('plot_1', (-1, -1, 4), (1, 1, 5))
        self.assertIs(first(ray, [court, house]), house)
        self.assertIs(first(ray, [court, house, other]), other)
        self.assertIs(first(ray, [Box(None, court.low, court.high), court]), court)
        self.assertIsNone(first(((2, 0, 10), ray[1]), [house]))

    def test_normal_walk_contract(self):
        script = (ROOT / 'tools/walk_home_new_city.sh').read_text()
        rows = walk_rows(script)
        expected = list(events(rows))
        check_walk(rows, expected)
        for faulty in (expected[1:], expected[1:3]+expected[:1]+expected[3:],
                       expected[:-1]+['Home arrived tree_wall x=0 y=0 distance=300']):
            with self.assertRaises(AssertionError):
                check_walk(rows, faulty)
        self.assertIn('shot:opening key:F1:0.2', script)
        loop = script.split('while read -r place px py x y; do')[1].split('done <<')[0]
        self.assertIn('scroll:-36 sleep:1 at:$px:$py sleep:0.3 drag:1:0:0:0.2', loop)
        self.assertEqual(re.findall(r'expect_event "([^"]+)"', loop),
                         list(events([('$place', 0, 0, '$x', '$y')])))
        self.assertIn('if events != sys.argv[5:]', script)
        self.assertIn('self.selection.place', source('home/input.rs'))
        self.assertIn('solids.place_under(ray)', source('home/pick.rs'))
        self.assertIn('self.city_roofs.is_empty() || matches!(box_.place, Place::Plot(_))',
                      source('home/layout.rs'))
        self.assertIn('layout.place_box(place).centre_m', source('home/hud.rs'))


class ControlCity(unittest.TestCase):
    """Witnesses measured on the 51e4bd78 floor, kept on that floor: why Plot 2 stays in the
    north-west court. The live city never reads these files."""

    @classmethod
    def setUpClass(cls):
        cls.table, cls.grid = control()
        cls.places, cls.solids = geometry(cls.table)
        cls.focus = focus_at(cls.grid, 0, 200)

    def test_the_control_is_the_51e4bd78_floor(self):
        self.assertEqual(self.focus, (0, 1607.58, 200))
        self.assertIn('library_marker: (-71, 172, 1690)', self.table)

    def test_no_opening_cursor_reaches_plot_two(self):
        # A nonempty denominator and positive control guard against an empty search.
        for size, total in zip(SIZES, (867, 1008, 1392, 1977, 1977)):
            with self.subTest(size=size):
                project = plots.opening_camera(size, 970, self.focus)
                one, two = self.solids[:2]
                self.assertGreater(witnesses(project, self.solids, one)['plot_1'], 0)
                hits = witnesses(project, self.solids, two)
                self.assertEqual(sum(hits.values()), total)
                self.assertEqual(hits['plot_2'], 0, hits)
                self.assertLessEqual(set(hits), {'rc-04-reservoir-towers', 'rc-16-northwest-courtyard'})
                self.assertEqual(witnesses(project, [two], two), {'plot_2': total})

    def hypothetical_plot_two(self, x, z, w, d, foot_cm):
        # Match RawStreets::validate before nearest-street filling can hide holes.
        def street_cm(east, south):
            offset = 2 * ((south + 380) * 985 + east + 492)
            return struct.unpack_from('<h', self.grid, offset)[0]

        self.assertEqual(street_cm(x, z), foot_cm)
        for east in range(x-w//2+1, x+w//2):
            for south in range(z-d//2+1, z+d//2):
                self.assertNotEqual(street_cm(east, south), -32768, (east, south))

        y = plots.CITY_ROOT_M + foot_cm/100
        court = Box('plot_2', (x-w/2, y, z-d/2), (x+w/2, y+1, z+d/2))
        # Preserve tie order and leave the installed walk and its arrivals intact.
        anchor = (x, y+1, z)
        solids = [court if b.owner == 'plot_2' else b for b in self.solids]
        for size, distance in product(SIZES, (970, 2400)):
            project = plots.opening_camera(size, distance, self.focus)
            centre = project(*anchor)
            self.assertIs(first(project.ray(*centre), solids), court, (size, distance))
        return anchor, court, solids

    def test_plot_two_inside_plaza(self):
        (x, _, z), _, _ = self.hypothetical_plot_two(-60, 110, 56, 40, 873)
        self.assertIn('plaza: (centre_m: (-62, 96), radius_m: 36)', self.table)
        self.assertLess(math.hypot(x+62, z-96), 36)

    def test_plot_two_contains_season_board(self):
        _, court, _ = self.hypothetical_plot_two(53, 65, 56, 40, 881)
        self.assertIn('SeasonBoard(at: (60, 62),', self.table)
        for axis, centre, radius in ((0, 60, 13), (2, 62, 2)):
            self.assertLessEqual(court.low[axis], centre-radius)
            self.assertGreaterEqual(court.high[axis], centre+radius)

    def test_plot_two_south_pixel_intercepted_by_rc39(self):
        anchor, court, solids = self.hypothetical_plot_two(-154, 243, 40, 20, 11)
        for size, distance in product(SIZES, (970, 2400)):
            with self.subTest(size=size, distance=distance):
                project = plots.opening_camera(size, distance, self.focus)
                x, y = project(*anchor)
                ray = project.ray(x, y+1)
                self.assertIsNotNone(court.entry(*ray))
                hit = first(ray, solids)
                if distance == 970:
                    self.assertIs(hit, court)
                else:
                    self.assertIsNotNone(hit)
                    self.assertEqual(hit.module, 'rc-39-southwest-house')
                    self.assertEqual(hit.owner, 'bench_hall_1')
                    self.assertLess(hit.entry(*ray), court.entry(*ray))

    def test_plot_two_centred_chip_overlaps_modeled_news(self):
        anchor, _, _ = self.hypothetical_plot_two(329, -281, 42, 22, 572)
        dx = plots.chip_width_px('places.plot_2') / 2
        dy = plots.CHIP_HEIGHT_PX / 2
        for size, distance in product(SIZES, (970, 2400)):
            with self.subTest(size=size, distance=distance):
                project = plots.opening_camera(size, distance, self.focus)
                x, y = project(*anchor)
                # Hypothetical centred chip and modeled news bounds, not rendered UI.
                chip = (x-dx, y-dy, x+dx, y+dy)
                cx = size[0]/2
                news = (cx-236, 52, cx+236, 98)
                self.assertEqual(overlaps(chip, news), distance == 970 and size[1] in (720, 768))


class InstalledCity(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.table, cls.grid, cls.parts = installed()
        cls.places, cls.solids = geometry(cls.table)
        cls.focus = focus_at(cls.grid, 0, 200)

    def test_all_owners_and_courts(self):
        self.assertEqual(set(self.places), set(ORDER))
        self.assertEqual(set(districts(self.table)), DISTRICTS)
        self.assertEqual(self.focus, (0, 1619.95, 200))
        self.assertIn('start_focus_m: (0, 200), start_distance_m: 970', self.table)
        self.assertIn('window_boxes: []', self.table)
        counts = Counter(box.owner for box in self.solids)
        self.assertEqual(counts, {**dict.fromkeys(ORDER, 1), None: 77, 'weigh_house': 379})
        for box in self.solids[:2]:
            x, _, z = box.low
            a, top, b = box.high
            self.assertEqual((x, a, z, b), plots.COURTS_M['places.'+box.owner])
            self.assertEqual(((x+a)/2, top, (z+b)/2), self.places[box.owner])
        owners = {
            'south-works': 'cradle', 'rc-10-compass-vault': 'vault',
            'west-arcade-slab': 'tally_wall', 'rc-33-west-long-hall': 'bench_hall_2',
            'rc-39-southwest-house': 'bench_hall_1', 'rc-50-west-stair-lantern': 'covenant_lamp',
            'rc-52-northeast-dome': 'watch_stair', 'garden-15-copper-conservatory': 'tree_wall',
            **dict.fromkeys(('weigh-house', 'great-stair-annex', 'meridian-great-doors',
                             'armillary'), 'weigh_house'),
        }
        # Roofs measured from the release's meshes, not placement rows: the west arcade's slab
        # carries the Tally Wall, the great stair's annex belongs to the Weigh House.
        measured = {'east-arcade-and-steps', 'west-arcade-slab', 'inner-edge',
                    'great-stair-annex', 'inner-fragment'}
        for box in self.solids[2:]:
            self.assertIn(box.module, self.parts.keys() | measured)
            self.assertEqual(box.owner, owners.get(box.module), box)
        self.assertNotIn('rc-11-west-plaza-wall', {box.module for box in self.solids})

    def test_the_tally_wall_stands_on_the_measured_west_arcade_slab(self):
        wall = tally_wall(self.table)
        self.assertEqual((wall.slab.module, wall.slab.low, wall.slab.high),
                         ('west-arcade-slab', (-77.0, 1607.0, 140.0), (-47.0, 1636.0, 142.0)))
        self.assertEqual(wall.slab_top, (-62.0, 1636.0, 141.0))
        self.assertEqual(self.places['tally_wall'], wall.slab_top)
        self.assertEqual(wall.marker, (-62, 1716, 141))
        self.assertEqual((wall.plaque.low, wall.plaque.high), ((-59.0, 1614.0, 142.0), (-53.0, 1636.0, 144.0)))
        self.assertEqual(wall.names, tuple((-56, 1633 - 2*i, 144) for i in range(9)))

    def test_the_opening_cursor_reaches_plot_two_past_the_inlet_lantern(self):
        # Since R13 Plot 2 stands east of Plot 1, clear of rc-04, which hid it on the control floor
        # (ControlCity below) and half of it until R12.
        for size, total, own in zip(SIZES, (852, 953, 1368, 1887, 1887), (814, 913, 1299, 1803, 1803)):
            with self.subTest(size=size):
                project = plots.opening_camera(size, 970, self.focus)
                one, two = self.solids[:2]
                self.assertGreater(witnesses(project, self.solids, one)['plot_1'], 0)
                hits = witnesses(project, self.solids, two)
                self.assertEqual(sum(hits.values()), total)
                self.assertEqual(hits['plot_2'], own, hits)
                self.assertLessEqual(set(hits), {'plot_2', 'works-01-inlet-lantern'})
                self.assertEqual(witnesses(project, [two], two), {'plot_2': total})

    def test_the_question_walk_picks_only_the_library_chip_from_the_logged_names(self):
        # walk_home_question.sh shows the names again (L twice) before the click, so the fan
        # starts over at the opening camera with the board, clock, purse and docket shown.
        script = (ROOT / 'tools/walk_home_question.sh').read_text()
        picked = re.compile(re.search(r'atlog:(\S+):\d+ drag:1:0:0:', script)[1])
        size = SIZES[0]
        project = plots.opening_camera(size, 970, self.focus)
        for mode, digest in product(('idle', 'working'), (False, True)):
            with self.subTest(mode=mode, digest=digest):
                chips = fanned_chips(self.table, self.parts, mode)
                plain = plain_chips(self.table, self.places, mode)
                boxes, _, blocked = fan_layout(project, size, mode, digest, chips, plain)
                lines = {key: name_chip_line(chips[key][1], box) for key, box in boxes.items()}
                self.assertEqual([key for key, line in lines.items() if picked.search(line)], ['library.title'])
                chip = boxes['library.title']
                self.assertIsNotNone(chip, 'the walk has no Library chip to click')
                self.assertTrue(inside(chip, (0, 0, *size)), chip)
                self.assertFalse([box for box in blocked if overlaps(chip, box)], chip)

    def test_normal_walk_from_each_previous_arrival(self):
        rows = walk_rows((ROOT / 'tools/walk_home_new_city.sh').read_text())
        focus = self.focus
        selected = []
        for expected, px, py, _, _ in rows:
            project = plots.opening_camera(SIZES[0], 2400, focus)
            for dx, dy in product((-2, 2, 0), repeat=2):
                hit = first(project.ray(px+dx, py+dy), self.solids)
                self.assertEqual(hit and hit.owner, expected, (dx, dy, hit))
            x, _, z = self.places[hit.owner]
            selected.append((hit.owner, px, py, x, z))
            focus = focus_at(self.grid, x, z)
        check_walk(rows, list(events(selected)))

    def test_the_label_walk_picks_the_tally_wall_from_the_compass_vault_stop(self):
        script = (ROOT / 'tools/walk_home_new_city.sh').read_text()
        stop = re.search(r"Home arrived compass_vault x=(-?\d+) y=(-?\d+) distance=40", script)
        pick = re.search(r"at:(\d+):(\d+) sleep:0\.3 drag:1:0:0:0\.2'\n"
                         r"expect_event 'Home picked tally_wall'", script)
        self.assertIsNotNone(stop)
        self.assertIsNotNone(pick)
        project = plots.opening_camera(SIZES[0], 2400, focus_at(self.grid, *map(int, stop.groups())))
        px, py = map(int, pick.groups())
        for dx, dy in product((-2, 0, 2), repeat=2):
            hit = first(project.ray(px+dx, py+dy), self.solids)
            self.assertEqual(hit and hit.owner, 'tally_wall', (dx, dy, hit))

    def test_the_label_walk_clears_the_selection_with_a_click_on_no_place(self):
        script = (ROOT / 'tools/walk_home_new_city.sh').read_text()
        stop = re.search(r"Home arrived tally_wall x=(-?\d+) y=(-?\d+) distance=300", script)
        miss = re.search(r"scroll:-(\d+) sleep:1 at:(\d+):(\d+) sleep:0\.3 drag:1:0:0:0\.2", script)
        self.assertIsNotNone(stop)
        self.assertIsNotNone(miss)
        notches, px, py = map(int, miss.groups())
        distance = 300 / 0.9 ** (2 * notches)
        project = plots.opening_camera(SIZES[0], distance, focus_at(self.grid, *map(int, stop.groups())))
        for dx, dy in product((-4, 0, 4), repeat=2):
            hit = first(project.ray(px+dx, py+dy), self.solids)
            self.assertIsNone(hit and hit.owner, (dx, dy, hit))

    def test_the_library_marker_stands_over_the_slab_and_the_ember_shelf_on_the_plaque(self):
        rows = authored(self.parts, self.table)
        wall = tally_wall(self.table)
        east, up, south = rows['library.title']
        (a, _, c), (b, top, d) = wall.slab.low, wall.slab.high
        self.assertTrue(a <= east <= b and c <= south <= d and up > top, rows['library.title'])
        east, up, south = rows['nine_falls.8']
        (a, low, c), (b, high, d) = wall.plaque.low, wall.plaque.high
        self.assertTrue(a <= east <= b and low <= up <= high and south == d, rows['nine_falls.8'])

    def test_every_anchor_lies_inside_its_own_roof_or_court(self):
        rows = authored(self.parts, self.table)
        self.assertEqual(len(rows), 13)
        for text, point in rows.items():
            if text in ('library.title', 'nine_falls.8'):
                continue  # Over the slab and on the plaque, the test above.
            owner = text.removeprefix('places.')
            if owner.startswith('plot_'):
                # A court's pick box stands 1 m over its floor; the name points at the floor.
                court = next(box for box in self.solids if box.owner == owner)
                self.assertEqual((point[0], point[2]),
                                 ((court.low[0]+court.high[0])/2, (court.low[2]+court.high[2])/2))
                self.assertAlmostEqual(point[1], court.low[1], delta=0.05, msg=text)
                continue
            hits = [box for box in self.solids
                    if all(lo <= p <= hi for p, lo, hi in zip(point, box.low, box.high))]
            self.assertIn(owner, {box.owner for box in hits}, (text, point, hits))

    def test_a_row_with_an_unknown_anchor_is_refused(self):
        ron = plots.current_ron().replace('PlaceRoof(CovenantLamp)', 'Elsewhere(CovenantLamp)')
        with self.assertRaisesRegex(ValueError, 'places.covenant_lamp'):
            authored(self.parts, self.table, ron)

    def test_a_place_without_exactly_one_roof_is_refused(self):
        row = next(line for line in self.table.splitlines() if 'place: Some(CovenantLamp)' in line)
        for roofs, count in (('', 0), (f'{row}\n{row}', 2)):
            with self.subTest(count=count), self.assertRaisesRegex(ValueError, f'has {count} roofs'):
                authored(self.parts, self.table.replace(row, roofs))

    def test_only_three_names_left_their_modules_middles(self):
        ron = plots.current_ron()
        by_module = ron.replace('PlaceRoof(CovenantLamp)', 'Roof("rc-50-west-stair-lantern")')
        by_module = by_module.replace('PlaceRoof(BenchHall(1))', 'Roof("rc-33-west-long-hall")')
        by_module = by_module.replace('PlaceRoof(WatchStair)', 'Roof("rc-52-northeast-dome")')
        now, before = authored(self.parts, self.table), authored(self.parts, self.table, by_module)
        self.assertEqual({text for text in now if now[text] != before[text]},
                         {'places.covenant_lamp', 'places.bench_hall_2', 'places.watch_stair'})

    def test_the_rust_fixture_is_the_installed_city(self):
        points = authored(self.parts, self.table)
        for name, text in FIXTURE:
            row = re.search(rf'\("{re.escape(name)}", (-?[\d.]+), (-?[\d.]+), (-?[\d.]+)\)',
                            FAN.read_text())
            self.assertIsNotNone(row, name)
            for fixture, real in zip(map(float, row.groups()), points[text]):
                self.assertAlmostEqual(fixture, real, delta=0.051, msg=name)

    def test_every_name_in_the_picture_is_shown_clear_of_the_hud(self):
        for size, distance, mode, digest in product(
                SIZES, (970, 2400), ('idle', 'working', 'F3', 'preview'), (False, True)):
            with self.subTest(size=size, distance=distance, mode=mode, digest=digest):
                project = plots.opening_camera(size, distance, self.focus)
                chips = fanned_chips(self.table, self.parts, mode)
                plain = plain_chips(self.table, self.places, mode)
                boxes, in_view, blocked = fan_layout(project, size, mode, digest, chips, plain)
                self.assertEqual({k for k, box in boxes.items() if box}, in_view)
                shown = [box for box in boxes.values() if box]
                self.assertFalse([b for b in shown if any(overlaps(b, x) for x in blocked)])
                for a, b in combinations(shown, 2):
                    self.assertFalse(overlaps(a, b, GAP), (a, b))
                if distance == 970:
                    self.assertGreaterEqual(len(in_view), 13 if mode in ('F3', 'preview') else 20)


def main():
    if '--print-fixture' in sys.argv:
        print_fixture()
    else:
        unittest.main()


if __name__ == '__main__':
    main()
