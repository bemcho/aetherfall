"""Offline regression witnesses for the pre-repair city, not rendered UI measurements.

Run with python3 -B tools/test_city_label_distribution.py. Only the installed
suite needs the three private files. Never substitute the legacy table for them.
Models settled yaw-zero views at UI scale one, names and districts enabled,
unlit Lamp, no dragged windows, frame readout, case, shelves, Tenders or modal cards.
Working and paused use a sample Long Count line at Bench 1. HUD intersections
are risks only. No Bevy layout, pointer dispatch or rendered frames are measured.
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


def installed():
    city = Path(os.environ.get('XDG_DATA_HOME', Path.home() / '.local/share')) / 'aetherfall/city'
    city = Path(os.environ.get('AETHERFALL_CITY_DIR', city))
    layout = Path(os.environ.get('AETHERFALL_CITY_LAYOUT_DIR', city))

    rust = source('home/art/city.rs')

    def checked(path, field):
        if not path.is_file():
            raise unittest.SkipTest(f'private city missing: {path}')
        data = path.read_bytes()
        check_pin(rust, field, data, path)
        return data

    table = checked(layout / 'table_city.ron', 'table_pin').decode()
    heights = checked(layout / 'heights.bin', 'heights_pin')
    parts = json.loads(checked(city / 'threshold/placement.json', 'placement_pin'))
    return table, heights, {p['id']: p['bounds'] for p in parts['parts']}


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


def labels(table, parts, places, mode):
    chips = {k: (p, WORDS['districts.'+k]) for k, p in districts(table).items()}
    if mode in ('preview', 'F3'):
        ron = plots.current_ron()
        default = float(re.search(r'default_clearance_m: ([\d.]+)', ron)[1])
        for k, p in plots.plot_anchors_m(ron).items():
            chips[k.removeprefix('places.')] = p, WORDS[k]
        for k, face, module, rise in re.findall(
                r'\(text: "([^"]+)", anchor: (Top|SouthFace)\("([^"]+)"\)(?:, clearance_m: Some\(([-.\d]+)\))?', ron):
            lo, hi = parts[module]['min'], parts[module]['max']
            z = hi[2] if face == 'SouthFace' else (lo[2]+hi[2])/2
            point = ((lo[0]+hi[0])/2, plots.CITY_ROOT_M+hi[1]+float(rise or default), z)
            chips[k.removeprefix('places.')] = point, WORDS[k]
        return chips

    for k, p in places.items():
        chips[k] = p, WORDS['places.'+k]
    # Display::None on the place label. LampPlate hangs DOWN from the south foot.
    lamp = next(row for row in table.splitlines() if 'place: CovenantLamp,' in row)
    depth, height = map(int, re.search(r'size_m: \(\d+, (\d+), (\d+)\)', lamp).groups())
    x, y, z = places['covenant_lamp']
    chips['covenant_lamp'] = (x, y-height, z+depth/2), WORDS['places.covenant_lamp']
    ring = int(re.search(r'ring: \(segments:.*?height_m: (\d+)', table)[1])
    for n in (1, 2):
        x, y, z = places[f'bench_hall_{n}']
        template = WORDS['hall.' + (mode if n == 1 else 'idle')]
        chips[f'status{n}'] = (x, y+ring, z), template.format(bench=n, job='Long Count', done=4, needed=10)
    points = table.split('name_points: [')[1].split('],')[0]
    for i, point in enumerate(re.findall(r'\((-?\d+), (-?\d+), (\d+)\)', points)):
        x, z, y = map(int, point)
        k = f'nine_falls.{i}'
        chips[k] = (x, y, z), WORDS[k]
    x, z, y = map(int, re.search(r'library_marker: \((.*?)\)', table)[1].split(','))
    chips['library.title'] = (x, y, z), WORDS['library.title']
    return chips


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


def layout(project, size, mode, chips, digest=True):
    hint, overlays = hud(size, mode, digest)
    boxes, rejected, conflicts = {}, {}, {}
    points = {k: project(*p) for k, (p, _) in chips.items()}
    for k in sorted(points, key=lambda k: -points[k][1]):
        x, y = points[k]
        w, h = size
        if not (0 <= x <= w and 0 <= y <= h):
            rejected[k] = 'offscreen'
            continue
        dx = width(chips[k][1]) + plots.CHIP_SIDES_PX
        dy = plots.CHIP_HEIGHT_PX
        down = k == 'covenant_lamp' and mode not in ('preview', 'F3')
        x = min(max(x-dx/2, 0), w-dx)
        y = min(max(y if down else y-dy, 0), h-dy)
        boxes[k] = (x, y, x+dx, y+dy)
    occupied = {'hint': hint}
    for k, rect in boxes.items():
        blocker = next((name for name, box in occupied.items() if overlaps(rect, box, GAP)), None)
        if blocker:
            rejected[k] = blocker
            continue
        occupied[k] = rect
        for name, box in overlays.items():
            if overlaps(rect, box):
                conflicts.setdefault(k, set()).add(name)
    return boxes, rejected, conflicts


def visible_names(boxes, rejected, conflicts):
    return boxes.keys() - rejected.keys() - conflicts.keys()


def probes(box):
    a, b, c, d = box
    x, y = (a+c)/2, (b+d)/2
    return [(x,y), (a+1,y), (c-1,y), (x,b+1), (x,d-1)]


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
        self.assertIn('b_pos.y.total_cmp(&a_pos.y)', source('widgets.rs'))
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

    def test_missing_is_not_visible_and_a_rejected_name_reserves_no_space(self):
        # Identity projection, deliberately in upper-first input order.
        chips = {k: (p, 'Plot 1') for k, p in [
            ('high', (500, 300)), ('middle', (500, 320)), ('low', (500, 340)),
            ('outside', (-1, 200)), ('under_hint', (40, 50)), ('under_news', (640, 50))]}
        boxes, rejected, conflicts = layout(lambda x, y: (x, y), SIZES[0], 'preview', chips)
        self.assertEqual(rejected, {'middle': 'low', 'outside': 'offscreen', 'under_hint': 'hint'})
        self.assertEqual(conflicts, {'under_news': {'news'}})
        self.assertEqual(visible_names(boxes, rejected, conflicts), {'high', 'low'})

    def test_absent_hidden_and_covered_places_fail_the_same_inventory(self):
        chips = {k: ((330 + 180*(i % 5), 300 + 80*(i // 5)), WORDS['places.'+k])
                 for i, k in enumerate(ORDER)}

        def missing():
            return set(ORDER) - visible_names(*layout(lambda x, y: (x, y), SIZES[0], 'idle', chips))

        self.assertEqual(missing(), set())
        del chips['watch_stair']
        chips['covenant_lamp'] = ((640, 60), WORDS['places.covenant_lamp'])
        chips['plot_1'] = ((1050, 299), WORDS['places.plot_1'])
        self.assertEqual(missing(), {'watch_stair', 'covenant_lamp', 'plot_1'})

    def test_all_nine_names_compete_even_without_private_art(self):
        chips = {f'nine_falls.{i}': ((400, 300+i), WORDS[f'nine_falls.{i}']) for i in range(9)}
        boxes, hidden, _ = layout(lambda x, y: (x, y), SIZES[0], 'idle', chips)
        self.assertEqual(boxes.keys()-hidden.keys(), {'nine_falls.8'})
        self.assertEqual(len(hidden), 8)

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


class InstalledCity(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.table, cls.grid, cls.parts = installed()
        cls.places, cls.solids = geometry(cls.table)
        cls.focus = focus_at(cls.grid, 0, 200)

    def test_all_owners_and_courts(self):
        self.assertEqual(set(self.places), set(ORDER))
        self.assertEqual(set(districts(self.table)), DISTRICTS)
        self.assertEqual(self.focus, (0, 1607.58, 200))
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
            'rc-11-west-plaza-wall': 'tally_wall', 'rc-33-west-long-hall': 'bench_hall_2',
            'rc-39-southwest-house': 'bench_hall_1', 'rc-50-west-stair-lantern': 'covenant_lamp',
            'rc-52-northeast-dome': 'watch_stair', 'garden-15-copper-conservatory': 'tree_wall',
            **dict.fromkeys(('weigh-house', 'rc-27-weigh-house-steps', 'meridian-great-doors',
                             'armillary'), 'weigh_house'),
        }
        for box in self.solids[2:]:
            self.assertIn(box.module, self.parts)
            self.assertEqual(box.owner, owners.get(box.module), box)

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

    def test_normal_walk_from_each_previous_arrival(self):
        rows = walk_rows((ROOT / 'tools/walk_home_new_city.sh').read_text())
        focus = self.focus
        selected = []
        for expected, px, py, _, _ in rows:
            project = plots.opening_camera(SIZES[0], 2400, focus)
            hit = first(project.ray(px, py), self.solids)
            self.assertIsNotNone(hit, expected)
            self.assertEqual(hit.owner, expected, hit)
            x, _, z = self.places[hit.owner]
            selected.append((hit.owner, px, py, x, z))
            focus = focus_at(self.grid, x, z)
        check_walk(rows, list(events(selected)))

    def test_nine_falls_and_lower_first_suppression(self):
        chips = labels(self.table, self.parts, self.places, 'idle')
        for size in SIZES:
            project = plots.opening_camera(size, 970, self.focus)
            boxes, hidden, _ = layout(project, size, 'idle', chips)
            falls = {f'nine_falls.{i}' for i in range(9)}
            for a, b in combinations(falls, 2):
                self.assertTrue(overlaps(boxes[a], boxes[b]), (size, a, b))
            self.assertEqual(falls-hidden.keys(), {'nine_falls.8'})
            self.assertEqual({hidden[k] for k in falls if k in hidden}, {'nine_falls.8'})
            self.assertEqual(hidden['library.title'], 'tally_wall')
            if size[1] == 720:
                self.assertEqual(hidden['bench_hall_1'], 'covenant_lamp')
                self.assertEqual(hidden['status2'], 'bench_hall_2')
            if size[1] < 1080:
                self.assertEqual(hidden['plot_1'], 'plot_2')

    def test_visible_names_after_culling(self):
        for size, distance, mode, digest in product(
                SIZES, (970, 2400), ('idle', 'working', 'paused', 'F3', 'preview'), (False, True)):
            with self.subTest(size=size, distance=distance, mode=mode, digest=digest):
                project = plots.opening_camera(size, distance, self.focus)
                chips = labels(self.table, self.parts, self.places, mode)
                boxes, rejected, conflicts = layout(project, size, mode, chips, digest)
                live = mode not in ('F3', 'preview')
                expected = set(ORDER) | DISTRICTS | {'library.title', 'nine_falls.8'}
                if live:
                    expected.update({'status1', 'status2'} | {f'nine_falls.{i}' for i in range(8)})
                self.assertEqual(set(chips), expected)
                outside = set()
                if distance == 970:
                    outside = {'bower', 'masts'}
                    if size[0] != 2560:
                        outside.update({'ledges', 'skirts'})
                self.assertEqual({k for k, v in rejected.items() if v == 'offscreen'}, outside)
                placed = boxes.keys()-rejected.keys()
                self.assertEqual(placed & DISTRICTS, DISTRICTS-outside)
                self.assertEqual(placed-DISTRICTS, expected_names(size[1], distance, mode))
                risks = expected_hud(size, distance, digest) if live else {}
                self.assertEqual(conflicts, risks)
                visible = visible_names(boxes, rejected, conflicts)
                self.assertEqual(visible, (expected_names(size[1], distance, mode) |
                                           (DISTRICTS-outside))-risks.keys())

    def test_chip_centre_and_four_edges(self):
        # Indices into probes: centre, left, right, top, bottom. A dash means
        # none select the owner. Hidden candidates are diagnostic rays only.
        masks = {
            970: {
                720:  '04 04 - 04 - 4 04 0124 4 0124 04',
                768:  '04 04 - 04 - 4 04 01234 4 0124 04',
                900:  '04 04 3 04 - 4 04 01234 4 01234 04',
                1080: '034 0234 3 01234 - 014 04 01234 4 01234 014',
            },
            2400: {
                720:  '4 4 - 4 - 4 4 4 4 4 4',
                768:  '4 4 - 4 - 4 4 4 4 4 4',
                900:  '4 4 - 4 - 4 4 04 4 4 4',
                1080: '4 4 - 4 - 4 4 04 4 04 4',
            },
        }
        # Both previews are read-only. Their rays describe alignment only.
        preview = {
            970: {
                720:  '4 04 04 4 - 2 01234 01234 4 0124 4',
                768:  '04 04 04 4 - 2 01234 01234 4 0124 4',
                900:  '04 04 04 04 - - 01234 01234 4 0124 04',
                1080: '04 024 04 0124 - - 01234 01234 4 01234 014',
            },
            2400: {
                720:  '4 4 4 4 - - 034 034 4 4 4',
                768:  '4 4 4 4 1 - 034 034 4 4 4',
                900:  '4 4 4 4 - - 034 034 4 4 4',
                1080: '4 4 4 4 - 2 034 034 4 4 4',
            },
        }
        for size, distance, mode in product(SIZES, masks, ('idle', 'working', 'paused', 'F3', 'preview')):
            project = plots.opening_camera(size, distance, self.focus)
            chips = labels(self.table, self.parts, self.places, mode)
            boxes, hidden, risks = layout(project, size, mode, chips)
            live = mode not in ('F3', 'preview')
            expected = (masks if live else preview)[distance][size[1]]
            for k, wanted in zip(ORDER, expected.split(), strict=True):
                hits = [first(project.ray(*pt), self.solids) for pt in probes(boxes[k])]
                owned = ''.join(str(i) for i, hit in enumerate(hits) if hit and hit.owner == k)
                self.assertEqual(owned or '-', wanted, (size, distance, k, hidden.get(k), risks.get(k), hits))
                if live and k == 'plot_2':
                    self.assertEqual(hits[0].owner, None if distance == 970 else 'plot_1')


def expected_names(h, distance, mode):
    """Pinned pre-repair survivors. Status lines never substitute for place names."""
    names = set(ORDER)
    if mode in ('F3', 'preview'):
        names.update(('library.title', 'nine_falls.8'))
        if distance == 2400:
            names -= {'bench_hall_2', 'covenant_lamp', 'plot_1'}
            names.remove('nine_falls.8' if h == 720 else 'tally_wall')
            if h <= 768:
                names.remove('library.title')
            if h < 1080:
                names.remove('vault')
    elif distance == 970:
        names.add('nine_falls.8')
        if h < 1080:
            names.remove('plot_1')
        if h == 720:
            names.remove('bench_hall_1')
            names.add('status1')
            if mode != 'idle':
                names.remove('bench_hall_2')
                names.add('status2')
    else:
        names -= {'bench_hall_1', 'bench_hall_2', 'plot_1'}
        names.add('status1')
        if h < 1080:
            names.remove('weigh_house')
        if h <= 768:
            names.remove('watch_stair')
        if h == 720 and mode == 'paused':
            names.remove('tree_wall')
        if h >= 900:
            names.remove('tally_wall')
            names.add('nine_falls.1' if h == 900 else 'nine_falls.8')
        if h == 1080:
            names.add('library.title')
    return names


def expected_hud(size, distance, digest):
    w, h = size
    if distance == 2400:
        return {'masts': {'news'}} if h <= 768 else {}
    risks = {'weigh_house': {'news'}}
    if h < 1080:
        risks['weigh_house'].add('clock')
    if h == 720 or (digest and h <= 900):
        risks['vault'] = {'news'}
    if h <= 768:
        risks['roots'] = {'docket'}
        risks['watch_stair'] = {'board'}
        if digest:
            risks['plot_2'] = {'news'}
    if w == 2560:
        risks['skirts'] = {'docket'}
    return risks


if __name__ == '__main__':
    unittest.main()
