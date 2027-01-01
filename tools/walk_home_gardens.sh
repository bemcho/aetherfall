#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -eu
export LC_ALL=C
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
# --auto-switch runs only the 4 GB Auto → Ultra → Auto visit at the East Exchange.
# Home gardens walk (veg-01). pwq verify supplies the playtest binary. It judges pictures,
# behaviour and faults only. tools/speed/gardens.sh, which is no part of the playtest, sources
# this file for its steps, its runs and the judging code that both need.
# It turns Gardens to Low and High through Settings, and looks from one set of cameras at the
# Table with Gardens Off, Low and High, with a gardens release whose plants are sunk to nothing
# ("bare": the old plants gone and no new one in sight) and with no gardens folder at all.
# Bare must differ from Off (the old plants are gone), Low and High from Off (the city was taken
# over) and from bare (the new plants show), and High from bare where the release's layout puts
# the plants. With High stored the gardens are in Home's first picture, at launch and on a return
# from battle: the log fits them before the loading cover lifts, and the first picture after the
# return is the one taken before leaving. A stored Off goes to battle and back as well: its
# gardens stay untouched, and it comes back to the same picture. Workshop steam is Off in every
# run, so no plume moves in a compared picture.
# Every run stores its Gardens value, Off too, except "new-player". That
# run's settings name no choice. Its log must match the startup profile and its pictures show the
# new plants where the layout puts them.
# Five runs have a 2560x1440 window and look at the opening view (970 m) and the view two wheel
# notches nearer (636 m), windows and names hidden: Off, Low and High in Home's plain light, then
# Off and High under the golden light with TAA.
# Every run but the two golden ones stores the golden light off (game.gfx_home_look) and SMAA
# (game.gfx_aa, stored by the walk itself, so the default does not matter: under TAA no two
# captures are alike), so a still is taken by the
# walker's settle step, once two captures are alike. Its captures are less than a second apart, and
# on a card shared with other games a camera move can take longer to show, so a wait goes first. The
# two golden runs store TAA and take their stills after fixed waits.
# Every large run proves its camera and its plants by its stills, which have the window's size, and
# fits what the 1280x720 run of its quality fitted. A quality's nearer still differs from Off's
# enough not to have Off's plants (which new ones it has is not looked at) and too little to be
# another camera, so a lost wheel notch fails. A plain run's opening, brought down to 1280x720, is
# nearer the opening of its quality there than the city without new plants. The golden Off run
# differs from the plain one, by its light. Golden High's opening differs from golden Off's where
# High has new plants on ground that Off shows bare.
# A release with close meshes has three runs of Ultra more. "ultra" turns it on through Settings,
# goes to battle and back and looks at the views of High. It, High and bare look at the East Exchange
# stop, where Ultra has to differ from High near the camera and from bare where its close meshes
# stand.
# "ultra-copies" is the same run on a release whose close files are copies of the detail files, so it
# has Ultra's light and ranges without its close meshes: Ultra has to differ from it in those places.
# "ultra-large" is a large run in plain light like High's. All three have to plant every close mesh,
# ranged for the lines of their window. A release without close meshes draws Ultra as High, so these
# runs are skipped, with a line that says so.
# The near stills of a view are compared only if they come from one camera: an eye that something
# lifts in one run only fails the walk with that reason.
# The placement check is coarse: a shift of the plants of up to about 5 m passes it and is
# judged by eye.

fail() {
    printf 'home-gardens: %s\n' "$*" >&2
    exit 1
}

# The walk's folders and inputs, in the tree that pwq runs it in.
enter_tree() {
    tools=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
    tree=$(cd "${PWQ_TREE:?run this through pwq}" && pwd -P)
    cd "$tree"
    walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
    base="$tree/target/playtest"
    releases="$base/walk-home-gardens-releases"
    fixture="$tree/data/home/saves/board_day8.ron"
    city=$AETHERFALL_CITY_DIR
    gardens="$(dirname -- "$city")/gardens"

    python3 -B "$tools/check_garden_layout.py" "$gardens" "$city" ||
        fail "the gardens release at $gardens does not fit the city at $city"
    printf 'home-gardens: release %s, SHA256SUMS %s\n' "$gardens" \
        "$(sha256sum "$gardens/SHA256SUMS" | cut -d' ' -f1)"
}

# The stand-in releases lie in the walk's own folder; the installed one is only read.
# "bare" is the installed release with every plant scaled to a tenth of a millimetre. "copies", made
# from a release with close meshes, has copies of its detail meshes and their maps for them.
# They link to the installed city, so they go when the walk ends: whoever keeps the walk's folder
# must not follow the links and copy the city.
stage_stand_ins() {
    remove_stand_ins
    trap remove_stand_ins EXIT
    mkdir -p -- "$releases/bare/gardens" "$releases/copies" "$releases/absent"
    ln -s -- "$city" "$releases/bare/city"
    ln -s -- "$city" "$releases/copies/city"
    ln -s -- "$city" "$releases/absent/city"
    python3 -B - "$gardens" "$releases/bare/gardens" "$releases/copies/gardens" <<'PY'
import hashlib
import json
import os
from pathlib import Path
import shutil
import sys

installed, bare, copies = (Path(name).resolve() for name in sys.argv[1:])
layout_name, sums_name = "garden-layout.json", "SHA256SUMS"
layout = json.loads((installed / layout_name).read_bytes())


def seal(folder, changed, own_files=()):
    """Writes the layout `changed` and the installed SHA256SUMS with the lines of the folder's own
    files."""
    (folder / layout_name).write_bytes(json.dumps(changed).encode())
    own = (layout_name, *own_files)
    sums = [line for line in (installed / sums_name).read_text().splitlines()
            if not line.rstrip().endswith(own)]
    sums += [f"{hashlib.sha256((folder / name).read_bytes()).hexdigest()}  {name}" for name in own]
    (folder / sums_name).write_text("\n".join(sums) + "\n")


for entry in installed.iterdir():
    if entry.name not in (layout_name, sums_name):
        (bare / entry.name).symlink_to(entry.resolve())
sunk = [plant | {"scale": {tier: [0.0001, 0.0001] for tier in plant["scale"]}}
        for plant in layout["plants"]]
seal(bare, layout | {"plants": sunk})

close = [name for name, meshes in layout["species"].items() if "close" in meshes]
if close:
    shutil.copytree(installed, copies, copy_function=os.symlink,
                    ignore=shutil.ignore_patterns(layout_name, sums_name))
    # A sealed release is write-protected, and copytree takes that over for the folders.
    for folder in (copies, *(path for path in copies.rglob("*") if path.is_dir())):
        folder.chmod(0o755)
    for name in close:
        (copies / f"species/close/{name}.glb").unlink()
        shutil.copyfile(installed / f"species/detail/{name}.glb",
                        copies / f"species/close/{name}.glb")
        layout["species"][name]["close"] = layout["species"][name]["detail"]
    # Each GLB looks up maps beside itself. Even equal filenames can hold different textures
    # in the two tiers. Replace only the scratch links, never their installed targets.
    changed = [f"species/close/{name}.glb" for name in close]
    for texture in (installed / "species/detail/maps").glob("*"):
        if not texture.is_file():
            continue
        name = f"species/close/maps/{texture.name}"
        link = copies / name
        link.parent.mkdir(exist_ok=True)
        link.unlink(missing_ok=True)
        link.symlink_to(texture)
        changed.append(name)
    for plant in layout["plants"]:
        if plant["species"] in close:
            plant["elevation"]["close"] = plant["elevation"]["detail"]
            plant["scale"]["close"] = plant["scale"]["detail"]
    seal(copies, layout, changed)
PY
}

# A run that broke off can leave write-protected folders. chmod -R changes no link's target.
remove_stand_ins() {
    if [ -d "$releases" ]; then
        chmod -R u+w -- "$releases"
    fi
    rm -rf -- "$releases"
}

# Steps. Every wheel notch is two winit lines of a factor 0.9: scroll:7 goes from the opening
# 970 m to 222 m and scroll:-7 comes back to it.
# The Home camera keeps over a height map of the city, read beside the loading. Its line may come
# before or after the city's, and the walker's log cursor only moves forward, so one wait for
# either stands twice. It also ends on the two warnings that there is no map; log_of fails on them.
map_line='Home\scamera\smap:\s(?:[0-9]+\striangles|not\smade|the\sroof\sboxes\sstay)'
city_or_map='waitlog:(?:Home:\snew\scity\sready|'"$map_line"'):180'
city_ready="$city_or_map $city_or_map"
fitted='waitlog:Home\sgardens:\sfitted\s:180'
# The windows and the name chips would cover the plants.
clear_table='key:F1:0.2 waitlog:Home\swindows:\sHidden:10 key:L:0.2 waitlog:City\snames:\sHidden:10'
overview='settle:opening scroll:7 sleep:1 settle:at222 scroll:-7 sleep:1'
# Ivory and Wisteria flower over the Tally Wall (a pick from 2,400 m, at the pixel that
# test_walk_home_gardens.py projects, then 41.1 m), Grove Wisteria at the North Row stop, a grove by the west edge lodge and an orchard from the north rotunda,
# six notches out (about 141 m).
ivory='at:640:360 sleep:0.3 scroll:-36 sleep:1 at:618:341 sleep:0.3 drag:1:0:0:0.2'
ivory+=' waitlog:Home\sarrived\stally_wall\s:30 at:640:360 scroll:20 sleep:0.5 scroll:-10 sleep:1 settle:ivory'
wisteria='key:KP_Add:0.2 waitlog:Home\sarrived\snorth_row\s:30 sleep:1 settle:wisteria'
grove='key:grave:0.2 waitlog:Home\sarrived\sbuilding\sid=rc-80-west-edge-lodge\s:30'
orchard='key:period:0.2 waitlog:Home\sarrived\sbuilding\sid=site-21-north-rotunda\s:30'
orchard+=' at:640:360 scroll:-6 sleep:1 settle:orchard'
tour="$overview $ivory $wisteria $grove sleep:1 settle:grove"
# Plants with close meshes stand in this stop's view near enough for those meshes to show.
exchange='key:semicolon:0.2 waitlog:Home\sarrived\sbuilding\sid=site-18-east-exchange\s:30'
exchange+=' sleep:1 settle:exchange'
# F9 to battle and back. The Home camera opens at the same view again; the picture is taken as
# soon as the loading cover is gone, without waiting for it to settle.
round_trip='settle:before key:F9:0.2 waitlog:Battle\s(?:shown\safter|loading\scover\sexpired):30 sleep:1'
round_trip+=' key:F9:0.2 waitlog:Home\sshown\safter:60 shot:return'

# $2 presses of the key $1.
press() {
    local count
    for ((count = 0; count < $2; count++)); do
        printf ' key:%s:0.1 sleep:0.2' "$1"
    done
}

# Pause, the Settings row and the Game tab, at the places walk_home_news_europe.sh measured. The
# tab opens on its first row and Gardens is the fourth; Workshop steam stands under it. Three
# presses of Up lead back to the first row, a fourth wraps to Back and a fifth reaches Apply, so
# rows added after Gardens change nothing. $1 presses of Right move Off to Low or High.
choose_gardens() {
    printf '%s' 'key:Escape:0.1 sleep:0.5 at:640:467 drag:1:0:0:0.1 sleep:0.5'
    printf '%s' ' at:790:48 drag:1:0:0:0.1 sleep:0.5'
    press Down 3
    press "${2:-Right}" "$1"
    printf ' shot:%s' "${3:-settings}"
    press Up 5
    printf ' key:Return:0.1 %s' "$fitted"
    printf '%s' ' sleep:0.5 key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5'
}

# What to say of a walker that failed: the run's name, its folder, its tag and its steps. The
# walker keeps a still only once it has it, so the first one missing is where the run stopped.
walker_failure() {
    local name=$1 out=$2 tag=$3 steps step still
    read -r -a steps <<< "$4"
    for step in "${steps[@]}"; do
        case $step in
            shot:* | settle:*)
                still=${step#*:}
                still=${still%%:*}
                if [ ! -f "$out/$tag-$still.png" ]; then
                    printf 'Dark Factory walk %s failed before it had its still %s\n' "$name" "$still"
                    return
                fi ;;
        esac
    done
    printf 'Dark Factory walk %s failed after its last still\n' "$name"
}

# What a run asks of the walker beside its steps.
walker_options=()

# One run of the game: its name, the city folder, the stored Gardens value (empty: no line at
# all, a new player's, which is the default), the stored Home light (on or off), the steps after
# the city is ready and the window's size.
# A walker that fails leaves the file walker-failed in the run's folder, saying where it stopped, for
# whoever judges the run.
play() {
    local name=$1 city_dir=$2 stored=$3 light=$4 steps="$city_ready $5" size=$6
    local tag="home-gardens-$name"
    local out="$base/walk-$tag"
    local settings="$out/data/aetherfall/settings.txt" save="$out/save.ron"

    rm -rf -- "$out/data"
    rm -f -- "$out/game.log" "$out/walker-failed" "$out/$tag"-*.png
    mkdir -p -- "$(dirname -- "$settings")"
    cp -- "$fixture" "$save"
    walk_settings 'display.mode = windowed' "display.size = $size" 'display.vsync = off' \
        'game.steam = off' "game.gfx_home_look = $light" > "$settings"
    if [ "$light" = off ]; then echo 'game.gfx_aa = smaa'; else echo 'game.gfx_aa = taa'; fi >> "$settings"
    [ -z "$stored" ] || printf 'game.gardens = %s\n' "$stored" >> "$settings"

    if [[ -n ${7:-} ]]; then printf 'game.gfx_memory = %s\n' "$7" >> "$settings"; fi

    AETHERFALL_CITY_DIR="$city_dir" ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 \
        RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S "$size" -T 600 \
        -r 'Home shown after' "${walker_options[@]}" -i "$steps" -- "${walk_still_flags[@]}" \
        "${walk_live_home_flags[@]}" --home --continue --home-save "$save" --agent-playtest ||
        walker_failure "$name" "$out" "$tag" "$steps" > "$out/walker-failed"
    # Expiry also ends the wait, but only a drawn Battle counts as a successful visit.
    local expired
    if [[ -f $out/game.log ]] && expired=$(grep -m1 'Battle loading cover expired' "$out/game.log"); then
        printf 'Dark Factory walk %s failed: %s\n' "$name" "$expired" > "$out/walker-failed"
    fi
}

# A run whose failure ends the walk at once. It takes what play takes.
play_or_fail() {
    play "$@"
    local failed="$base/walk-home-gardens-$1/walker-failed"
    [ ! -e "$failed" ] || fail "$(cat -- "$failed")"
}

# A run in plain light at the default size: its name, the city folder, the stored Gardens value and
# the steps.
visit() {
    play_or_fail "$1" "$2" "$3" off "$4" 1280x720
}

large_size=2560x1440
large_centre="$((${large_size%x*} / 2)):$((${large_size#*x} / 2))"

# The steps of a large run: $1 and $2 bring the opening and the nearer view to a stand and
# photograph it.
large_steps() {
    printf '%s' "$clear_table at:$large_centre $1 scroll:2 $2"
}

# A large run in plain light: its name and the stored Gardens value.
visit_large() {
    play_or_fail "$1" "$city" "$2" off \
        "$(large_steps 'sleep:2 settle:opening' 'sleep:2 settle:nearer')" "$large_size"
}

# The same under the golden light, where nothing settles: the waits let the camera arrive and TAA's
# history fill.
visit_large_golden() {
    play_or_fail "$1" "$city" "$2" on \
        "$(large_steps 'sleep:4 shot:opening' 'sleep:4 shot:nearer')" "$large_size"
}

# Whether the release has close meshes: Ultra draws as High from one without.
has_close_meshes() {
    python3 -B -c 'import json, sys
sys.exit("close" not in json.load(open(sys.argv[1]))["tiers"])' "$gardens/garden-layout.json"
}

run_ultra_pictures() {
    local steps
    steps="$(choose_gardens 3) $clear_table $round_trip $tour $orchard $exchange"
    visit ultra "$city" off "$steps"
    visit ultra-copies "$releases/copies/city" off "$steps"
    visit_large ultra-large ultra
}

# The row wraps in both directions. Use just one visit, without a change of camera.
run_auto_switch() {
    local steps="$clear_table ${exchange/settle:exchange/settle:automatic}"
    steps+=" $(choose_gardens 1 Left choose-ultra) sleep:1 settle:full"
    steps+=" $(choose_gardens 1 Right choose-auto) sleep:1 settle:restored"
    play_or_fail auto-switch "$city" auto off "$steps" 1280x720 4
}

run_pictures() {
    local near_view=''
    ! has_close_meshes || near_view=" $exchange"
    visit off "$city" off "$clear_table $tour $orchard"
    visit off-line "$city" off "$clear_table $overview $round_trip"
    visit low "$city" off "$(choose_gardens 1) $clear_table $tour $orchard"
    visit high "$city" off "$(choose_gardens 2) $clear_table $tour sleep:2 shot:grove-still $orchard$near_view"
    visit new-player "$city" '' "$clear_table $tour $orchard"
    visit high-return "$city" high "$clear_table $round_trip"
    # A stored quality is fitted before the city is ready, so these runs have no fit to wait for.
    visit bare "$releases/bare/city" high "$clear_table $tour $orchard$near_view"
    # The message the player gets, then the city without the windows that carry it.
    visit absent "$releases/absent/city" high "shot:message $clear_table settle:opening"

    # Motion, with Clouds Off, as walk_settings stores them. Only these two runs let things move.
    local moving="$clear_table $grove sleep:2 shot:move-a sleep:1 shot:move-b"
    (
        walk_omit_flag --reduce-motion
        visit off-motion "$city" off "$moving"
        visit high-motion "$city" high "$moving"
    )

    visit_large off-large off
    visit_large low-large low
    visit_large high-large high
    visit_large_golden off-golden off
    visit_large_golden high-golden high

    if [ -n "$near_view" ]; then
        run_ultra_pictures
    else
        printf 'home-gardens: the release has no close meshes: %s\n' \
            'the runs ultra, ultra-copies and ultra-large are skipped'
    fi
}

# The judging code that the walk and the speed measurement share. It only defines.
gardens_judge_source() {
    cat <<'PY'
import json
from pathlib import Path
import re
import sys

from PIL import Image, ImageChops

# A pixel has changed when one of its channels moved by more than this.
CHANNEL = 24
# The share of changed pixels that two pictures of one scene stay under, and that a scene with
# other plants passes.
SAME = 0.001
OTHER = 0.005
# The stills of a large run.
LARGE_VIEWS = ("opening", "nearer")
# Two nearer stills of one camera, one with a quality's plants and one with Off's, differ in less
# than this. Calculated, and unproven until a first real run: the 1280x720 openings of job 96bdcc0a
# zoomed to 636 m differ in 7 %, and in 65 % with one notch lost. A large run's opening that far
# from its 1280x720 run's is another camera too.
OTHER_CAMERA_SHARE = 0.3
# The share of pixels by which the golden light has to show, and a quality's plants under it: more
# than TAA's crawl (below), which OTHER is not. Unproven until a first real run.
GOLDEN_OTHER = 0.02
# Where the 1280x720 High opening has new plants on ground that Off shows bare, the share of pixels
# by which golden High's opening differs from golden Off's. Unproven until a first real run: of the
# half-size pictures of four kept jobs at 100, 70 and 50 % contrast, 28 to 63 % of these pixels
# changed with the plants and 4 to 22 % without them.
GOLDEN_PLANTS_SHARE_MIN = 0.25
# Fewer such pixels, as a share of the picture, are too few to judge. The four jobs' openings have
# 0.37 to 0.92 %.
NEW_PLANT_GROUND_MIN = 0.001
# The share of a golden run's pixels that the wheel has to change. TAA makes its held picture
# crawl, so OTHER is too little there. Measured with CHANNEL on kept pictures of walk_taa
# (22/12/2026, 2560x1440, the same TAA, SSAO and bloom): a held view changes 0.4 %, a moving subject
# up to 1.8 %, one wheel notch 54 to 59 %. The walk's own opening still of 1280x720, zoomed by one
# notch, changes 67 %.
GOLDEN_WHEEL_SHARE_MIN = 0.1


class WalkFailure(Exception):
    """Why the walk fails."""


def fail(message):
    raise WalkFailure(message)


def run_folder(run):
    return base / f"walk-home-gardens-{run}"


def picture(run, shot):
    path = run_folder(run) / f"home-gardens-{run}-{shot}.png"
    if not path.is_file():
        fail(f"missing {path}")
    with Image.open(path) as image:
        return image.convert("RGB")


def differing(first, second):
    """A black picture with the pixels that differ between two images in white."""
    red, green, blue = ImageChops.difference(first, second).split()
    largest = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    return largest.point(lambda value: 255 if value > CHANNEL else 0)


def changed_pixels(first, second):
    return differing(picture(*first), picture(*second))


def share_of(moved):
    return moved.histogram()[255] / (moved.width * moved.height)


def changed(first, second):
    """The share of pixels that differ between two pictures."""
    return share_of(changed_pixels(first, second))


def require_same(first, second, meaning):
    share = changed(first, second)
    if share > SAME:
        fail(f"{meaning}: {'-'.join(first)} and {'-'.join(second)} differ in {share:.2%}")


def require_other(first, second, meaning, share_min=OTHER):
    share = changed(first, second)
    if share < share_min:
        fail(f"{meaning}: {'-'.join(first)} and {'-'.join(second)} differ in only {share:.2%}")


def log_of(run):
    path = run_folder(run) / "game.log"
    text = path.read_text(errors="replace")
    bad = re.search(r"(?m)(?:^|\s)ERROR\s|panicked at", text)
    if bad:
        fail(f"an error or a panic in {path}")
    no_map = re.search(r"Home camera map: (?:not made|the roof boxes stay).*", text)
    if no_map:
        fail(f"the Home camera has no height map in {path}: {no_map[0]}")
    return text


def replacement_counts():
    detail = json.loads((gardens / "subtractions.json").read_bytes())["detail"]
    omitted = sum(entry["action"] == "omit" for entry in detail)
    return len(detail) - omitted, omitted


def fit_line(plant_count=None):
    """What the game logs once the whole release is in."""
    if plant_count is None:
        plant_count = len(json.loads((gardens / "garden-layout.json").read_bytes())["plants"])
    replaced, omitted = replacement_counts()
    return (f"Home gardens: fitted plants={plant_count} "
            f"replaced={replaced} omitted={omitted} mesh_bytes=")


def require_the_fit_of(small, run):
    """The large run fitted what the 1280x720 run of its quality fitted, at each of its visits: the
    whole lines are equal."""
    fits = [re.findall(re.escape(fit_line()) + r".*", log_of(name)) for name in (small, run)]
    if set(fits[0]) != set(fits[1]):
        fail(f"run {run} did not fit what run {small} fitted: {fits[1][0]} instead of {fits[0][0]}")


def require_no_gardens(run):
    text = log_of(run)
    if "Home gardens: fitted" in text or "gardens unavailable" in text:
        fail(f"the gardens were touched with Gardens Off in run {run}")


def require_fitted_gardens(run, visits, plant_count=None):
    text = log_of(run)
    if "gardens unavailable" in text:
        fail(f"the gardens were refused in run {run}")
    expected = fit_line(plant_count)
    if text.count(expected) != visits or text.count("Home gardens: fitted plants=") != visits:
        fail(f"run {run} did not log exactly once a visit to Home: {expected}")


def golden_light_logged(run):
    """The golden light choice the game logged last ("On" or "Off", None without one), and whether
    TAA's first pass was drawn: only the golden runs store TAA."""
    text = log_of(run)
    chosen = re.findall(r"(?m)Home golden light: (On|Off)$", text)
    return (chosen[-1] if chosen else None), "City look TAA pass drawn" in text


def require_smoothing(run, row):
    if set(re.findall(r"(?m)City look antialiasing: (\w+)$", log_of(run))) != {row}:
        fail(f"run {run} was not smoothed by {row.upper()} alone")


def require_plain_light(run):
    if golden_light_logged(run) != ("Off", False):
        fail(f"run {run} was not drawn in plain light")
    require_smoothing(run, "Smaa")


def require_golden_light(run):
    if golden_light_logged(run) != ("On", True):
        fail(f"run {run} did not draw the golden light")
    require_smoothing(run, "Taa")


def check_window(run):
    """The game's own last word on its window."""
    windows = re.findall(r"(?m)Display settings: .* window=(\d+x\d+)$", log_of(run))
    if windows[-1:] != [large_size]:
        fail(f"run {run} did not run in a {large_size} window: the game logged "
             f"{', '.join(windows) or 'none'}")


def check_stills(run):
    for view in LARGE_VIEWS:
        width, height = picture(run, view).size
        if f"{width}x{height}" != large_size:
            fail(f"the {view} still of run {run} is {width}x{height}, not {large_size}")


def require_wheel(run, share_min):
    require_other((run, "nearer"), (run, "opening"), "the wheel did not reach the Table", share_min)


def shrunk_opening(run, size):
    return picture(run, "opening").resize(size, Image.BOX)


def require_the_view_of(small, run):
    """The large run opened where the 1280x720 run did, and with its plants. The two differ in size
    and antialiasing, so the question is which the large picture is nearer: that run's opening, or
    the one with no new plant in sight."""
    twin = picture(small, "opening")
    shown = shrunk_opening(run, twin.size)
    apart = share_of(differing(shown, twin))
    if apart >= OTHER_CAMERA_SHARE:
        fail(f"run {run} did not open on the view of run {small}: they differ in {apart:.2%}")
    bare = share_of(differing(shown, picture("bare", "opening")))
    if apart >= bare:
        fail(f"the opening of run {run} is nearer the city without new plants ({bare:.2%} apart) "
             f"than run {small}'s ({apart:.2%})")


def require_other_plants_nearer(off, run, share_min):
    """The quality's nearer still shows the camera of Off's, and not Off's plants."""
    share = changed((run, "nearer"), (off, "nearer"))
    stills = f"{run}-nearer and {off}-nearer differ in {share:.2%}"
    if share < share_min:
        fail(f"{stills}, too little for new plants")
    if share >= OTHER_CAMERA_SHARE:
        fail(f"{stills}, too much for one camera: a lost wheel notch or another view")


def new_plant_ground():
    """In white, where the 1280x720 High opening differs from the city without new plants and Off's
    does not: new plants on ground that Off shows bare."""
    bare = ("bare", "opening")
    planted = changed_pixels(("high", "opening"), bare)
    return ImageChops.subtract(planted, changed_pixels(("off", "opening"), bare))


def require_golden_plants(off, run):
    ground = new_plant_ground()
    pixels = ground.histogram()[255]
    if pixels < NEW_PLANT_GROUND_MIN * ground.width * ground.height:
        fail(f"too few pixels to judge the plants of run {run}: in {pixels} of them the 1280x720 High "
             "opening has new plants on ground that Off shows bare")
    moved = differing(shrunk_opening(run, ground.size), shrunk_opening(off, ground.size))
    share = ImageChops.darker(moved, ground).histogram()[255] / pixels
    if share < GOLDEN_PLANTS_SHARE_MIN:
        fail(f"the plants of run {run} are missing: where High's new plants stand, its opening "
             f"differs from {off}'s in only {share:.2%} of the pixels, less than "
             f"{GOLDEN_PLANTS_SHARE_MIN:.0%}")


def check_large_run(run, quality, require_light):
    """A large run has the gardens, the light and the window that it is meant to have."""
    if quality == "off":
        require_no_gardens(run)
    else:
        require_fitted_gardens(run, 1)
        require_the_fit_of(quality, run)
    require_light(run)
    check_window(run)
    check_stills(run)


def check_plain_runs(runs):
    """Large runs in plain light, each with the Gardens value it stored, which also names the
    1280x720 run of that quality."""
    for run, quality in runs.items():
        check_large_run(run, quality, require_plain_light)
        require_wheel(run, OTHER)
        require_the_view_of(quality, run)


def require_new_plants_nearer(off_run, runs):
    for run, quality in runs.items():
        if quality != "off":
            require_other_plants_nearer(off_run, run, OTHER)


def check_golden_runs(off_run, high_run, plain_off_run):
    """The two large runs under the golden light."""
    for run, quality in ((off_run, "off"), (high_run, "high")):
        check_large_run(run, quality, require_golden_light)
        require_wheel(run, GOLDEN_WHEEL_SHARE_MIN)
    for view in LARGE_VIEWS:
        require_other((off_run, view), (plain_off_run, view),
                      "the golden light is not in the picture", GOLDEN_OTHER)
    require_other_plants_nearer(off_run, high_run, GOLDEN_OTHER)
    require_golden_plants(off_run, high_run)


def judge(judgement):
    """Runs a judgement of the runs named by the arguments; its WalkFailure fails the script."""
    global base, gardens, city_layout, large_size
    base, gardens, city_layout = map(Path, sys.argv[1:4])
    large_size = sys.argv[4]
    try:
        judgement()
    except WalkFailure as failure:
        # The lines already printed come before the reason in a shared log.
        sys.stdout.flush()
        sys.exit(f"home-gardens: {failure}")
PY
}

# Runs the shared judging code with the Python on stdin after it.
judge_gardens() {
    { gardens_judge_source; cat; } | PYTHONPATH="$tools" python3 -B - \
        "$base" "$gardens" "$AETHERFALL_CITY_LAYOUT_DIR" "$large_size" "$@"
}

main() {
    [[ $# == 0 || ( $# == 1 && $1 == --auto-switch ) ]] || fail 'expected no arguments or --auto-switch'
    enter_tree
    if [[ $# == 1 ]]; then
        has_close_meshes || { echo 'home-gardens: no close tier, Auto switch skipped'; return; }
        run_auto_switch
    else
        stage_stand_ins
        run_pictures
    fi
    judge_gardens "$@" <<'PY'
import hashlib
import math

import home_city_projection as projection

# The share by which High must move more than Off between two pictures of the same camera.
SWAY = 0.002
CLOSE = ("ivory", "wisteria", "grove", "orchard")
# Two pictures of a view from one camera keep at least this share of their pixels, to within STILL a
# channel, whatever grows in them: half the least that a run kept of bare's picture in job 2ef2207d
# (release r8b). An eye 11.5 m higher in one run only left 2 % of the grove, and would leave about
# 26 % of the orchard, where a lift of 3 m or less can pass; at the East Exchange one of 2 m, which
# would keep about 13 %, fails.
ONE_CAMERA_SHARE_MIN = {"ivory": 0.43, "wisteria": 0.4, "grove": 0.14, "orchard": 0.44,
                        "exchange": 0.4}
STILL = 2
# The run whose settings name no Gardens choice.
NEW_PLAYER = "new-player"

# The views whose plants are looked for where the layout puts them: the focus (east, south), the
# yaw and pitch in degrees and the metres from the focus, as home/input.rs flies there.
VIEWS = {
    "grove": ((-431, -172), -90, 30, 40.0),
    "orchard": ((80, -306), -20, 32, 40.0 / 0.9 ** 12),
    "exchange": ((368, 31), 0, 50, 40.0),
}
# The views in which High's plants are looked for.
PLACEMENT_VIEWS = ("grove", "orchard")
# tiers.rs: Ultra draws the close mesh of a plant at least as far as its size, rounded up to a step
# of the square root of two, projects CLOSE_PX; the switch there fades from SWITCH_MARGIN nearer. The
# species that planting.rs lists as CLOSE_MESH_FOR_NEAR_VIEWS change where they project
# CLOSE_ONLY_NEAR_PX, or at CLOSE_ONLY_NEAR_AT_LEAST_M if that is farther, over SLOW_CHANGE_M.
CLOSE_PX = 175.0
CLOSE_ONLY_NEAR_PX = 1200.0
CLOSE_ONLY_NEAR_AT_LEAST_M = 34.8
SLOW_CHANGE_M = 10.0
CLOSE_MESH_FOR_NEAR_VIEWS = ("cypress",)
SWITCH_MARGIN = 0.03
# The share of the square around a close plant that its close mesh and its detail mesh differ in.
# Two pictures of one scene differ in less than SAME, the two meshes in 32 to 59 % (job 2ef2207d).
CLOSE_MESH_SHARE_MIN = 0.05
# camera.rs: the eye stands over the height map of the city (home/cover_map.rs). Where that lifts
# the eye of a view off its orbit: the height, in metres over the city root, on release 2c4e6706-r8,
# the same with its gardens shown, sunk ("bare") or off.
MAP_UNDER_EYE_M = {"orchard": 97.1}
# The plants looked at in a view, the half side in pixels of the square around each (half the
# plant's radius on screen, within these), and how far the square stays off the frame's edge.
PLACED_PLANTS = 12
WINDOW_HALF_PX = (6, 40)
FRAME_EDGE_PX = 40
# The share of a square's pixels that a plant changes, and the share of squares that must have one.
PLANT_SHARE = 0.25
SHOWING_SHARE = 0.5

# The large runs in plain light and the Gardens value of each.
LARGE_PLAIN_RUNS = {"off-large": "off", "low-large": "low", "high-large": "high"}
ULTRA_LARGE_RUNS = {"ultra-large": "ultra"}


def close_species():
    """The species whose plants Ultra draws from a close mesh; none in a release without them."""
    layout = json.loads((gardens / "garden-layout.json").read_bytes())
    return [name for name, meshes in layout["species"].items() if "close" in meshes]


def check_logs():
    for run in ("off", "off-line", "off-motion"):
        require_no_gardens(run)
    for run, visits in (("low", 1), ("high", 1), ("high-return", 2), ("bare", 1), ("high-motion", 1)):
        require_fitted_gardens(run, visits)
    text = log_of("absent")
    if "Home: gardens unavailable reason=missing" not in text or "gardens: fitted" in text:
        fail("the absent folder was not reported as missing")
    if "Home alert prompt: Garden files are missing" not in text:
        fail("the player was not told that the garden files are missing")
    for run in ("low", "high"):
        settings = (run_folder(run) / "data/aetherfall/settings.txt").read_text()
        if f"game.gardens = {run}" not in settings.splitlines():
            fail(f"Settings did not store Gardens {run}")
    print(re.search(re.escape(fit_line()) + r".*", log_of("high"))[0])


def first_picture_marks(run):
    """The fits and lifted loading covers of a run, in the order the game logged them."""
    return re.findall(r"Home (gardens: fitted|shown after)", log_of(run))


def require_fits_under_the_covers(run, marks, covers):
    """Each of so many loading covers lifted over fitted gardens."""
    if marks != ["gardens: fitted", "shown after"] * covers:
        fail(f"the gardens were not in the first picture of run {run}: {', '.join(marks)}")


def check_first_pictures():
    """With a quality stored, each of Home's loading covers lifts over fitted gardens."""
    for run, visits in (("high-return", 2), ("bare", 1), ("high-motion", 1)):
        require_fits_under_the_covers(run, first_picture_marks(run), visits)


def check_return():
    returned = ("high-return", "return")
    require_other(returned, ("off", "opening"), "the return shows the old plants")
    require_same(returned, ("high-return", "before"),
                 "the first picture after the return is not the one from before it")
    require_same(("off-line", "return"), ("off-line", "before"),
                 "a stored Off does not come back from battle as it was")


def require_one_camera(shot, *runs):
    """The runs photographed `shot` from one place. An eye that is lifted over something in one run
    only makes every other comparison of the pictures meaningless."""
    first = picture(runs[0], shot)
    for run in runs[1:]:
        moved = ImageChops.difference(first, picture(run, shot)).split()
        largest = ImageChops.lighter(ImageChops.lighter(moved[0], moved[1]), moved[2])
        kept = sum(largest.histogram()[:STILL + 1]) / (first.width * first.height)
        if kept < ONE_CAMERA_SHARE_MIN[shot]:
            fail(f"the cameras differ in {shot}: {runs[0]}-{shot} and {run}-{shot} have only "
                 f"{kept:.1%} of their pixels in common, so the eye stood elsewhere in one of them "
                 "(see home/cover_map.rs) and nothing is said about the plants")


def check_pictures():
    for shot in ("opening", "at222"):
        require_same(("off-line", shot), ("off", shot), "a stored Off is not today's picture")
    require_same(("absent", "opening"), ("off", "opening"),
                 "with no gardens folder the picture is not today's")
    for run in ("low", "high"):
        require_other((run, "opening"), ("off", "opening"), "the opening did not change")
    for shot in CLOSE:
        require_one_camera(shot, "bare", "off", "low", "high")
        require_other(("bare", shot), ("off", shot), "the old plants still show")
        for run in ("low", "high"):
            require_other((run, shot), ("off", shot), "the city was not taken over")
            require_other((run, shot), ("bare", shot), "no plant shows where the old ones stood")
    require_same(("high", "grove-still"), ("high", "grove"), "something moves under Reduce Motion")
    still = changed(("off-motion", "move-a"), ("off-motion", "move-b"))
    moving = changed(("high-motion", "move-a"), ("high-motion", "move-b"))
    if moving < still + SWAY:
        fail(f"the plants do not sway with Clouds Off: {moving:.2%} of the picture moves, "
             f"{still:.2%} without them")


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def view_camera(layout, view):
    """The camera of a view, its eye lifted over the city as camera.rs place_home_eye does."""
    (east, south), yaw, pitch, distance = VIEWS[view]
    focus = (east, projection.street_height_m(layout, east, south), south)
    yaw, pitch = math.radians(yaw), math.radians(pitch)
    back = (math.cos(pitch) * math.sin(yaw), math.sin(pitch), math.cos(pitch) * math.cos(yaw))
    x, y, z = (f + distance * b for f, b in zip(focus, back))
    eye = (x, max(y, projection.CITY_ROOT_M + MAP_UNDER_EYE_M.get(view, 0.0)), z)
    forward = projection.unit(projection.sub(focus, eye))
    right = projection.unit(cross(forward, (0, 1, 0)))
    focal = 1 / math.tan(math.radians(projection.FOV_DEGREES) / 2)
    return projection.Camera(eye, forward, right, cross(right, forward), focal)


def middle_of(plant):
    """Where the middle of a plant stands in the world."""
    height = projection.CITY_ROOT_M + plant["elevation"]["detail"] + plant["height"] / 2
    return plant["east"], height, plant["south"]


def window_of(camera, plant):
    """The square around the middle of a plant on screen; None when it does not fit the frame."""
    middle = middle_of(plant)
    depth = projection.dot(projection.sub(middle, camera.eye), camera.forward)
    if depth <= 0:
        return None
    width, height = projection.SIZE
    x, y = projection.project(camera, *middle)
    radius_px = plant["radius"] * camera.focal * height / 2 / depth
    half = round(min(max(radius_px / 2, WINDOW_HALF_PX[0]), WINDOW_HALF_PX[1]))
    left, top, right, bottom = box = (round(x) - half, round(y) - half,
                                      round(x) + half, round(y) + half)
    fits = (FRAME_EDGE_PX <= left and right <= width - FRAME_EDGE_PX
            and FRAME_EDGE_PX <= top and bottom <= height - FRAME_EDGE_PX)
    return box if fits else None


def behind_a_building(camera, roofs, point):
    towards = projection.sub(point, camera.eye)
    return any((at := projection.entry(camera, roof.low, roof.high, towards)) is not None and at < 1
               for roof in roofs)


def windows_of(camera, roofs, plants):
    """The squares of the plants in clear view that are nearest the middle of the picture."""
    middle = (projection.SIZE[0] / 2, projection.SIZE[1] / 2)
    framed = [(box, plant) for plant in plants if (box := window_of(camera, plant))]
    framed.sort(key=lambda seen: math.dist(middle, ((seen[0][0] + seen[0][2]) / 2,
                                                    (seen[0][1] + seen[0][3]) / 2)))
    windows = []
    for box, plant in framed:
        if len(windows) == PLACED_PLANTS:
            break
        if not behind_a_building(camera, roofs, middle_of(plant)):
            windows.append(box)
    return windows


def always_kept(plant):
    return not plant["species"].startswith("bed-") and (
        plant["height"] >= 4 or plant["radius"] >= 2 or
        plant["species"] in {"cypress", "holm-oak", "holm-oak-wide", "olive", "roof-cypress-tub", "roof-olive"})


def check_placement(run, reduced=False):
    """The run differs from bare where the release's layout puts the plants."""
    layout = projection.read_layout(city_layout)
    plants = json.loads((gardens / "garden-layout.json").read_bytes())["plants"]
    if reduced:
        # Project only plants guaranteed to survive every budget, excluding bed sheets.
        plants = [plant for plant in plants if always_kept(plant)]
    roofs = projection.roofs(layout.table)
    for view in PLACEMENT_VIEWS:
        windows = windows_of(view_camera(layout, view), roofs, plants)
        if not windows:
            fail(f"no plant of the layout can be looked for in {view}")
        moved = changed_pixels((run, view), ("bare", view))
        showing = sum(share_of(moved.crop(box)) >= PLANT_SHARE for box in windows)
        print(f"home-gardens: placement {view}: {showing} of {len(windows)} projected plants show "
              f"in run {run}")
        if showing < len(windows) * SHOWING_SHARE:
            fail(f"the new plants do not stand where the layout puts them in {view} of run {run}")


def require_unstored_gardens(run):
    settings = (run_folder(run) / "data/aetherfall/settings.txt").read_text()
    if any(line.startswith("game.gardens") for line in settings.splitlines()):
        fail(f"the settings of run {run} name a Gardens choice, so it does not show the default")


# Independently measured from R13. Counts are outdoor plants, detail meshes,
# close meshes and complete far groups, in that order. Beds are extra placements.
R13_LAYOUT = "20c0b6b2d102ca9e351440c1fd49ed5c821a106317848abf0365eeae921355b2"
AUTO_GARDENS = {
    "Minimum": (4, 15, (19543, 101, 0, 0)),  # 55 plants and 46 earth sheets
    "Compact": (6, 20, (26058, 212, 29, 344)),
    "Balanced": (8, 50, (65146, 212, 120, 553)),
    "High": (12, 80, (104234, 212, 120, 927)),
}


# R15 added 85 outdoor plants. R16 through R20 reuse those placements.
# R21 lowers one elder with its ledge and keeps the same groups and counts.
R15_GARDEN_LAYOUTS = {
    "4905c8be5530409e043596b87a72f5d5baba9fa524f8e49cf806243eb659cae6",
    "2aa7275c4a42534f4c9af100326d34baaeaf0b6912fbe20c4a6ded42327cd721",
    "1fc6508b9635ad9baeb0f1aaf4380bb42bf2823191c05f7091b3d0d87d79d6e7",
    "b2fceeb8f851ba97a3e8d1b28797a585a8d7067480c98c53f803430442a6dc5b",
    "6fa77a5e8cddd5596a9b460ddb26a372c9e0c330df61f590d00c7ff6c2c6ab2c",
    "7af7b39e2fef25573cf508e36500a077d5b63527f01508a7c6cfd0e116460a94",
}
R15_SELECTIONS = {
    "Minimum": (19556, 101, 0, 0),
    "Compact": (26075, 212, 29, 343),
    "Balanced": (65189, 212, 120, 554),
    "High": (104302, 212, 120, 927),
}


# The seven plants in the R22 courtyard pot are outside the far groups.
R22_LAYOUT = "65c2582d142f4fd7aa7a1a79a20eebcc3f8291d07ba29cf903ea04b0a8b818db"
# R23 changes the register recorded by the layout. All plant IDs stay the same.
R23_LAYOUT = "0050c3505eed7950d71853e14e0670f7176dc5ae96869cad40074239ffaaaee7"
R24_LAYOUT = "cb2a765be3244ca87506b8d998a1f1a0ce17ffce523203b6a38c6a73e4b9e56d"
R25_LAYOUT = "8bb44fefdf882039ad66eb0b9779481ede22fe86814d61bd0e86d6dc40d15d80"
R26_LAYOUT = "de345a482550b70acb5081dde50336295aea192d02d1e3ffed3464bbb17b15a4"
R27_LAYOUT = "6cf82c48a0a6d0f250561aa639d4bfc9ad348732e274800683eca5a210832f73"
R28_LAYOUT = "dd85b1788efae89036af015ff1fe86bab2d583ebb8fddee01d7b6c0e1357fe39"
R22_SELECTIONS = {
    "Minimum": (19557, 101, 0, 0),
    "Compact": (26077, 212, 29, 343),
    "Balanced": (65192, 212, 120, 554),
    "High": (104308, 212, 120, 927),
}
# The 29 relocated plants in R25 leave one fewer complete distant group
# at Compact. The other three budgets retain their previous counts.
R25_SELECTIONS = {**R22_SELECTIONS, "Compact": (26077, 212, 29, 342)}


def check_measured_selection(run, profile, digest, actual):
    since_r25 = (R25_LAYOUT, R26_LAYOUT, R27_LAYOUT, R28_LAYOUT)
    if digest in (R22_LAYOUT, R23_LAYOUT, R24_LAYOUT, *since_r25):
        selections = R25_SELECTIONS if digest in since_r25 else R22_SELECTIONS
        if actual != selections[profile]:
            fail(f"run {run} does not match the measured R22 through R28 selection for {profile}")
        return
    if digest != R13_LAYOUT and digest not in R15_GARDEN_LAYOUTS:
        print(f"home-gardens: no measured Auto selection for layout {digest} on {profile}")
    if digest == R13_LAYOUT and actual != AUTO_GARDENS[profile][2]:
        fail(f"run {run} does not match the measured R13 selection for {profile}")
    if digest in R15_GARDEN_LAYOUTS and actual != R15_SELECTIONS[profile]:
        fail(f"run {run} does not match the measured R15 selection for {profile}")


def check_auto_gardens(run, profile, log, visits=1):
    gb, percent, _ = AUTO_GARDENS[profile]
    chosen = re.findall(rf"Home garden preset: {gb} GB plants=(\d+) beds=(\d+) "
                        r"detail=(\d+) close=(\d+) far=(\d+)", log)
    if len(chosen) != visits or len(set(chosen)) != 1:
        fail(f"run {run} expected {visits} matching Auto selections for {profile}")
    count, beds, detail, close, far = map(int, chosen[0])
    raw = (gardens / "garden-layout.json").read_bytes()
    layout = json.loads(raw)
    plants = layout["plants"]
    sheets = sum(p["species"].startswith("bed-") for p in plants)
    total = len(plants) - sheets
    if beds != sheets or not max(total * percent // 100, sum(map(always_kept, plants))) <= count <= total:
        fail(f"run {run} has the wrong number of plants or beds on {profile}")
    check_measured_selection(run, profile, hashlib.sha256(raw).hexdigest(), (count, detail, close, far))
    expected = f"Home gardens: Auto fitted {gb} GB detail={detail} close={close} far={far}"
    if log.count(expected) != visits or "Home: garden close mesh unavailable" in log:
        fail(f"run {run} did not fit the selected models: {expected}")
    if visits == 2:
        # Ultra shares every Auto base model. The distance earth includes extra plants.
        distance = sum(not name.startswith("bed-earth-") for name in layout["species"])
        scenes, _ = replacement_counts()
        reuse = f"reusing {detail + distance} species models and {scenes} replacement scenes"
        events = re.findall(r"Home gardens: (fitted|reusing .*? replacement scenes)", log)
        if events != ["fitted", reuse, "fitted", reuse, "fitted"]:
            fail(f"run {run} did not reuse the shared files on both switches: {events}")
    return count + beds


def check_new_player():
    """The first picture must fit the gardens selected from the driver's available memory."""
    require_unstored_gardens(NEW_PLAYER)
    log = log_of(NEW_PLAYER)
    profile = re.search(r"Startup graphics: .* profile=(\w+) ", log)
    if not profile or profile[1] not in (*AUTO_GARDENS, "Full"):
        fail(f"run {NEW_PLAYER} did not identify its startup graphics profile")
    reduced = profile[1] != "Full"
    if reduced:
        count = check_auto_gardens(NEW_PLAYER, profile[1], log)
        require_fitted_gardens(NEW_PLAYER, 1, count)
    else:
        require_fitted_gardens(NEW_PLAYER, 1)
        if "Home gardens: Ultra draws " not in log:
            fail(f"run {NEW_PLAYER} expected Ultra gardens on Full")
    require_fits_under_the_covers(NEW_PLAYER, first_picture_marks(NEW_PLAYER), 1)
    for shot in CLOSE:
        require_one_camera(shot, "bare", NEW_PLAYER)
        require_other((NEW_PLAYER, shot), ("off", shot), "a new player sees the old plants")
        require_other((NEW_PLAYER, shot), ("bare", shot), "a new player sees no new plant")
    check_placement(NEW_PLAYER, reduced)


def drawn_from_close(camera, plant):
    """Whether Ultra surely draws a plant of a close species from its close mesh in this view."""
    size_class = 2 ** (math.ceil(2 * math.log2(max(2 * plant["radius"], plant["height"]))) / 2)
    focal_px = camera.focal * projection.SIZE[1] / 2
    root = plant["east"], projection.CITY_ROOT_M + plant["elevation"]["close"], plant["south"]
    if plant["species"] in CLOSE_MESH_FOR_NEAR_VIEWS:
        middle = max(size_class * focal_px / CLOSE_ONLY_NEAR_PX, CLOSE_ONLY_NEAR_AT_LEAST_M)
        whole_until = middle - SLOW_CHANGE_M / 2
    else:
        whole_until = size_class * focal_px / CLOSE_PX * (1 - SWITCH_MARGIN)
    return math.dist(root, camera.eye) <= whole_until


def close_plant_windows():
    """The squares in the East Exchange view of the plants in clear view that Ultra draws from a
    close mesh."""
    layout = projection.read_layout(city_layout)
    plants = json.loads((gardens / "garden-layout.json").read_bytes())["plants"]
    camera, species = view_camera(layout, "exchange"), close_species()
    near = [plant for plant in plants
            if plant["species"] in species and drawn_from_close(camera, plant)]
    windows = windows_of(camera, projection.roofs(layout.table), near)
    if not windows:
        fail("no plant of the layout stands near enough in exchange to be drawn from its close mesh")
    return windows


def shares_moved(first, second, windows):
    """How much of each square of the East Exchange view differs between two runs."""
    moved = changed_pixels((first, "exchange"), (second, "exchange"))
    return [share_of(moved.crop(box)) for box in windows]


def check_close_plants():
    """Where the close meshes stand, Ultra shows plants, and not the ones it draws from copies of
    the detail meshes. A plant that something hides shows in no run and is left out; one that shows
    in High or from its detail mesh alone has a close mesh that draws nothing."""
    windows = close_plant_windows()
    in_ultra, in_copies, in_high = (shares_moved(run, "bare", windows)
                                    for run in ("ultra", "ultra-copies", "high"))
    for box, close, *others in zip(windows, in_ultra, in_copies, in_high):
        if close < PLANT_SHARE <= max(others):
            fail(f"Ultra shows no plant where its close meshes stand: in the square {box} "
                 f"ultra-exchange differs from bare-exchange in only {close:.2%}, "
                 f"ultra-copies-exchange in {others[0]:.2%} and high-exchange in {others[1]:.2%}")
    showing = [box for box, share in zip(windows, in_ultra) if share >= PLANT_SHARE]
    print(f"home-gardens: close plants in exchange: {len(showing)} of {len(windows)} show in run "
          "ultra")
    if len(showing) < len(windows) * SHOWING_SHARE:
        fail("Ultra shows no plant where its close meshes stand: ultra-exchange and bare-exchange "
             f"differ in {len(showing)} of {len(windows)} places")
    shares = shares_moved("ultra", "ultra-copies", showing)
    print("home-gardens: close plants in exchange: ultra and ultra-copies differ in "
          f"{', '.join(f'{share:.2%}' for share in shares)}; at least {CLOSE_MESH_SHARE_MIN:.0%} "
          "is asked for")
    least, box = min(zip(shares, showing))
    if least < CLOSE_MESH_SHARE_MIN:
        fail(f"Ultra draws its close plants as detail meshes: in the square {box} ultra-exchange and "
             f"ultra-copies-exchange differ in only {least:.2%}")


def check_large_pictures():
    check_plain_runs(LARGE_PLAIN_RUNS)
    require_new_plants_nearer("off-large", LARGE_PLAIN_RUNS)
    check_golden_runs("off-golden", "high-golden", "off-large")


def require_close_meshes_drawn(run, lines):
    """Ultra planted every close mesh of the release, ranged for a picture `lines` high."""
    text = log_of(run)
    if "Home: garden close mesh unavailable" in text:
        fail(f"run {run} lost a close mesh")
    drawn = (f"Home gardens: Ultra draws the close meshes of {len(close_species())} species, "
             f"ranged for {lines} lines")
    if drawn not in text:
        fail(f"run {run} did not log: {drawn}")


def check_ultra_logs():
    require_fitted_gardens("ultra", 2)
    require_close_meshes_drawn("ultra", projection.SIZE[1])
    require_fitted_gardens("ultra-copies", 2)
    require_close_meshes_drawn("ultra-copies", projection.SIZE[1])
    require_close_meshes_drawn("ultra-large", int(large_size.split("x")[1]))
    settings = (run_folder("ultra") / "data/aetherfall/settings.txt").read_text()
    if "game.gardens = ultra" not in settings.splitlines():
        fail("Settings did not store Gardens ultra")
    print(re.search(re.escape(fit_line()) + r".*", log_of("ultra"))[0])


def check_ultra_first_pictures():
    """Ultra turned on in Settings is in the first picture of the return, and a stored one in the
    first picture of the launch."""
    require_fits_under_the_covers("ultra", first_picture_marks("ultra")[-2:], 1)
    require_fits_under_the_covers("ultra-large", first_picture_marks("ultra-large"), 1)


def check_ultra_pictures():
    require_other(("ultra", "opening"), ("off", "opening"), "the opening did not change")
    returned = ("ultra", "return")
    require_other(returned, ("off", "opening"), "the return shows the old plants")
    require_same(returned, ("ultra", "before"),
                 "the first picture after the return is not the one from before it")
    for shot in CLOSE:
        require_one_camera(shot, "bare", "ultra")
        require_other(("ultra", shot), ("off", shot), "the city was not taken over")
        require_other(("ultra", shot), ("bare", shot), "no plant shows where the old ones stood")
    apart = changed(("ultra", "opening"), ("high", "opening"))
    if apart >= OTHER_CAMERA_SHARE:
        fail(f"run ultra did not open on the view of run high: they differ in {apart:.2%}")
    require_one_camera("exchange", "bare", "high", "ultra", "ultra-copies")
    require_other(("ultra", "exchange"), ("high", "exchange"),
                  "Ultra does not differ from High near the camera")
    check_close_plants()


def check_ultra():
    check_ultra_logs()
    check_ultra_pictures()
    check_ultra_first_pictures()
    check_plain_runs(ULTRA_LARGE_RUNS)
    require_new_plants_nearer("off-large", ULTRA_LARGE_RUNS)


def check_auto_switch():
    run = "auto-switch"
    log = log_of(run)
    if "profile=Minimum " not in log or "gardens unavailable" in log:
        fail("the automatic 4 GB planting was unavailable")
    first_map = log.find("Home camera map: reading ")
    if first_map < 0 or first_map < log.find("Home gardens: fitted plants="):
        fail("camera map missing or started before the gardens were fitted")
    parts = re.findall(r"Home camera map: reading (\d+) parts", log)
    if len(set(parts)) != 1:
        fail(f"camera read the temporary city during the switch: {parts}")
    require_close_meshes_drawn(run, projection.SIZE[1])
    count = check_auto_gardens(run, "Minimum", log, visits=2)
    fits = re.findall(r"Home gardens: fitted plants=.*? mesh_bytes=", log)
    if fits != [fit_line(count), fit_line(), fit_line(count)]:
        fail(f"Ultra must restore the full planting between the two Auto fits: {fits}")
    settings = (run_folder(run) / "data/aetherfall/settings.txt").read_text().splitlines()
    if "game.gardens = auto" not in settings:
        fail("Gardens Auto was not saved")
    require_other((run, "automatic"), (run, "full"), "Ultra showed no extra plants")
    require_same((run, "automatic"), (run, "restored"), "Auto did not restore the original planting")
    print(f"home-gardens: Auto restored all {count} placements after full Ultra")


def judge_the_walk():
    check_logs()
    check_pictures()
    check_return()
    check_first_pictures()
    check_placement("high")
    check_new_player()
    check_large_pictures()
    if close_species():
        check_ultra()
    print(f"home-gardens: the pictures and logs passed. Judge by eye in {base}/walk-home-gardens-*: "
          "ivory, wisteria, grove and orchard of off, high and new-player from the same camera, the "
          "opening, at222 and grove (close) of off, low and high, and the opening and nearer of "
          "low-large, high-large and high-golden. From a release with close meshes also exchange of "
          "high, ultra and ultra-copies, and the opening and nearer of ultra-large.")


if __name__ == "__main__":
    judge(check_auto_switch if sys.argv[5:] == ["--auto-switch"] else judge_the_walk)
PY
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi
