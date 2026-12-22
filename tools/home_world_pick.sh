#!/usr/bin/env bash
# The one pick of the Tree wall on the Table, for the question, news and news-Europe walks. Source it;
# walk_home_news.sh does, and the other two source that.
#
# Screen point at 1280x720, as X:Y, seen from table.ron's opening camera (focus 0 m E, 200 m S, 970 m,
# 60 degrees; live Home opens on it for a new Month and for a continued save alike). Live Home draws the
# Rock City, and a click on it picks the first building box the ray from the eye enters (pick.rs
# TableSolids::place_under), not the label above it; the walk city logs `Home picked <key>` for it
# (input.rs walk_city), and toggle_tree_wall_on_click opens the panel.
# TreeWall is table_city.ron's 52 x 38 x 35 m box centred 283 m E, 222 m S, roof at 1634.5 m. At the
# opening camera its roof is the teal conservatory roof that the Tree wall label stands on, so the pick
# is on that roof, 12 px below the chip (the chip's centre is 903:350 and the roof's centre projects to
# about 905:362). Read off day16 of verify 0cded0c8 (1280x720, x 880-925, y 365-384); the old 930:400
# was the flat table's footprint and now meets bare ground. On release 2c4e6706 the opening focus
# stands 12.4 m higher (1619.95 m) and the same roof projects to x 874-927, y 356-386
# (home_city_projection.py), so the point stays on it.
# test_walk_home_news.py recomputes the roof from table_city.ron with world_city_query below and fails if this
# point leaves it.
# Nothing may cover the point: the news walks dismiss the digest (x 280-1000, y 378-666) with Escape
# first, and no Home window or HUD control reaches it.
world_tree_wall=903:375

# The steps that click the Tree wall and wait for the game's own pick line, so that a click that missed
# the building fails here, before the panel check on the capture that follows.
tree_wall_pick_steps() {
    printf '%s' "at:$world_tree_wall drag:1:0:0:0.1 waitlog:Home\\spicked\\stree_wall\$:15"
}

# The projection of the Table's opening camera at 1280x720, from the committed data and the installed city layout
# (AETHERFALL_CITY_LAYOUT_DIR, default the installed release in the player's data,
# $HOME/.local/share/aetherfall/release-2c4e6706-r6-look02-ktx2/city), so a pick can be checked without a screenshot. The notes and the code are in home_city_projection.py. Exit 3 with "city layout missing: ..." when
# the layout is not installed.
#   world_city_query project EAST UP SOUTH   the screen point as X:Y
#   world_city_query library                 the screen point of the Library marker's anchor
#   world_city_query owner X:Y               the place of the first roof box the ray enters, or "none"
#   world_city_query roof PLACE              the four corners of the place's roof top, each as X:Y
world_city_query() {
    local here
    here=$(dirname "${BASH_SOURCE[0]}")
    python3 -B "$here/home_city_projection.py" "$here/.." \
        "${AETHERFALL_CITY_LAYOUT_DIR:-$HOME/.local/share/aetherfall/release-2c4e6706-r6-look02-ktx2/city}" "$@"
}
