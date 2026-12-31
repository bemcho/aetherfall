#!/bin/sh
# Install the city files that come as a separate archive into the game's data folder, on macOS and
# Linux. Windows has tools/install_city.ps1.
#   sh tools/install_city.sh [ARCHIVE]
# Without ARCHIVE it takes the one that this version of the game needs from ~/Downloads.
# --target prints the installation folder. --update lists usable updates.
# --base describes a release made from the previous full archive and one update.
set -eu

# As in install.sh: colours for a person at a terminal, the same words plain for everything else.
plain='' red='' green='' cyan=''
if [ -t 1 ] && [ -t 2 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-dumb}" != dumb ]; then
    escape=$(printf '\033[')
    plain=${escape}0m red="${escape}1;31m" green="${escape}1;32m" cyan=${escape}36m
fi

say() {
    printf '%sinstall-city:%s %s\n' "$cyan" "$plain" "$*"
}

fail() {
    printf '%sinstall-city:%s %s\n' "$red" "$plain" "$*" >&2
    exit 1
}

data_folder() {
    case $(uname -s) in
        Darwin) printf '%s\n' "$HOME/Library/Application Support/aetherfall" ;;
        *)
            # The game ignores a relative XDG_DATA_HOME, as the XDG specification says.
            case ${XDG_DATA_HOME:-} in
                /*) printf '%s\n' "$XDG_DATA_HOME/aetherfall" ;;
                *) printf '%s\n' "$HOME/.local/share/aetherfall" ;;
            esac ;;
    esac
}

# The folder that this version of the game reads, such as release-2c4e6706-r8e1.
release_of_the_game() {
    sed -n 's|^ *folder_in_data: "\(release-[A-Za-z0-9._-]*\)/city",$|\1|p' "$root/crates/aetherfall/src/home/art/city.rs"
}

check_sums() {
    # A complete walk needs both the surveyor and its movement library.
    awk '$2 == "figures/Tidewarden-Bevy.glb" { skin = 1 }
         $2 == "figures/m04-moves.glb" { moves = 1 }
         END { exit !(skin && moves) }' "$1/walk/SHA256SUMS" || return 1
    for part in city gardens greenhouse walk; do
        if [ ! -f "$1/$part/SHA256SUMS" ]; then
            # Some archives came without a greenhouse list.
            case $part in
                greenhouse) continue ;;
                *) return 1 ;;
            esac
        fi
        # Every Mac has shasum. The options are the ones that all versions of both programs know.
        if command -v shasum > /dev/null; then
            (cd "$1/$part" && shasum -a 256 -c SHA256SUMS > /dev/null) || return 1
        else
            (cd "$1/$part" && sha256sum -c SHA256SUMS > /dev/null) || return 1
        fi
    done
}

# The checkout pins the update before any of its contents can be used.
# With no filename, return all supported bases installed on this computer.
update_for() {
    [ -f "$root/tools/city_updates.txt" ] || return 0
    updates=$(awk -v target="$release" '
        { sub(/\r$/, "") }
        !NF || /^#/ { next }
        NF != 5 || $1 !~ /^release-[a-zA-Z0-9_.-]+-r[a-zA-Z0-9]+$/ ||
            $2 !~ /^release-[a-zA-Z0-9_.-]+-r[a-zA-Z0-9]+$/ || $1 == $2 ||
            $3 !~ /^aetherfall-city-r[a-zA-Z0-9]+-to-r[a-zA-Z0-9]+\.zip$/ ||
            $4 !~ /^[1-9][0-9]*$/ || length($5) != 64 || $5 !~ /^[0-9a-f]+$/ ||
            seen[$3]++ || pair[$1,$2]++ { exit 1 }
        $2 == target { print $1, $3, $4, $5 }
    ' "$root/tools/city_updates.txt") || fail 'invalid city update list'
    while read -r previous file bytes digest; do
        [ -n "$previous" ] || continue
        if [ -n "${2:-}" ]; then
            [ "$previous" = "$2" ] || continue
        elif [ -n "$1" ]; then
            [ "$file" = "$1" ] || continue
        else
            [ -d "$data/$previous" ] && [ ! -L "$data/$previous" ] || continue
        fi
        printf '%s %s %s %s\n' "$previous" "$file" "$bytes" "$digest"
    done <<EOF
$updates
EOF
}

base_update() {
    info=$(awk '
        { sub(/\r$/, "") }
        $1 == "base-release" { if (NF != 2 || from != "") exit 1; from = $2 }
        $1 == "base-unpacked-bytes" { if (NF != 2 || bytes != "") exit 1; bytes = $2 }
        END {
            if (from != "" || bytes != "") {
                if (!from || bytes !~ /^[1-9][0-9]*$/) exit 1
                print from, bytes
            }
        }
    ' "$root/tools/city_archive.txt") || fail 'invalid base release'
    [ -n "$info" ] || return 0
    read -r from base_bytes <<EOF
$info
EOF
    row=$(update_for "" "$from") || exit 1
    [ -n "$row" ] || fail 'no matching update from the base release'
    printf '%s %s\n' "$row" "$base_bytes"
}

check_archive() {
    [ -f "$1" ] && [ "$(wc -c < "$1")" -eq "$2" ] || fail 'archive size or checksum mismatch'
    if command -v shasum > /dev/null; then
        actual=$(shasum -a 256 < "$1")
    else
        actual=$(sha256sum < "$1")
    fi
    [ "${actual%% *}" = "$3" ] || fail 'archive checksum mismatch'
}

# Exit 3 permits the outer installer to fetch the full pack. A failed
# transfer, an interrupt or a disk error should instead stop the installation.
bad_base() {
    printf '%sinstall-city:%s cannot reuse files from %s\n' "$red" "$plain" "$base" >&2
    exit 3
}

regular_tree() {
    [ -d "$1" ] && [ ! -L "$1" ] || return 1
    unusual=$(find "$1" ! -type f ! -type d -print) || return 1
    [ -z "$unusual" ]
}

# Check paths before any copy. Each changed file must belong to exactly one
# target list. Files that disappeared between releases are never copied.
check_update_inventory() (
    cd "$1" || exit 1
    find . -type f -print | LC_ALL=C awk '
        FILENAME != "-" {
            split(FILENAME, dirs, "/")
            name = substr($0, 67)
            path = "./" dirs[1] "/" name
            if (substr($0, 1, 64) !~ /^[a-f0-9]+$/ || substr($0, 65, 2) != "  " ||
                name !~ /^[a-zA-Z0-9._ \/-]+$/ || ("/" name "/") ~ /\/\.\.?\/|\/\// ||
                listed[path]++) exit 1
            next
        }
        /^\.\/SEAL\.json$/ || /^\.\/(city|gardens|greenhouse|walk)\/SHA256SUMS$/ { next }
        !($0 in listed) { exit 1 }
    ' city/SHA256SUMS gardens/SHA256SUMS greenhouse/SHA256SUMS walk/SHA256SUMS -
)

reuse_files() {
    regular_tree "$base" || bad_base
    regular_tree "$1" && [ -f "$1/SEAL.json" ] || fail 'invalid city update'
    check_update_inventory "$1" || fail 'invalid file list or unlisted file in city update'
    for part in city gardens greenhouse walk; do
        list=$1/$part/SHA256SUMS
        [ -s "$list" ] || fail "missing update file list for $part"
        while IFS= read -r row; do
            name=${row#*  }
            dest=$1/$part/$name
            [ ! -f "$dest" ] || continue
            src=$base/$part/$name
            [ -f "$src" ] || bad_base
            [ -d "${dest%/*}" ] || mkdir -p "${dest%/*}"
            if [ -n "$base_zip" ]; then
                # This base lives only in our staging directory.
                mv "$src" "$dest" || fail "could not move $src"
            else
                cp "$src" "$dest" || fail "could not copy $src"
            fi
        done < "$list"
    done
}

base_zip=
if [ "$#" -eq 3 ] && [ "$2" = --base-archive ] && [ -n "$3" ]; then
    base_zip=$3
elif [ "$#" -gt 1 ]; then
    fail 'usage: sh tools/install_city.sh [ARCHIVE [--base-archive ZIP] | --target | --update | --base]'
fi
root=$(cd "$(dirname "$0")/.." && pwd)
release=$(release_of_the_game)
[ -n "$release" ] || fail 'cannot read which city this version of the game needs'
data=$(data_folder)
target="$data/$release"
lock="$data/.install-lock"
if [ "${1:-}" = --target ]; then
    printf '%s\n' "$target"
    exit 0
fi
if [ "${1:-}" = --update ]; then
    update_for ""
    exit 0
fi
if [ "${1:-}" = --base ]; then
    base_update
    exit 0
fi
archive=${1:-"$HOME/Downloads/aetherfall-city-${release##*-}.zip"}

if [ -e "$target" ]; then
    check_sums "$target" || fail "$target is incomplete or changed. Move it away and run this again."
    say "${green}already installed and complete:$plain $target"
    exit 0
fi

# BusyBox sh can prefer its own unzip even when the full one is on PATH.
unzip_file() {
    /usr/bin/env unzip "$@"
}
[ -f "$archive" ] || fail "no archive at $archive. Name it: sh tools/install_city.sh ARCHIVE"
update=$(update_for "${archive##*/}") || exit 1
if [ -n "$update" ]; then
    read -r previous file bytes digest <<EOF
$update
EOF
    base=$data/$previous
    check_archive "$archive" "$bytes" "$digest"
fi
if [ -n "$base_zip" ]; then
    info=$(base_update) || exit 1
    [ -n "$update" ] && [ "${info% *}" = "$update" ] || fail 'wrong update for this base archive'
    whole=$(awk '!/^#/ && NF == 3 { sub(/\r$/, ""); print; exit }' "$root/tools/city_archive.txt")
    read -r file bytes digest <<EOF
$whole
EOF
    [ "$file" = "aetherfall-city-${previous##*-}.zip" ] || fail 'wrong full archive for this base'
    check_archive "$base_zip" "$bytes" "$digest"
    base_files=$(unzip_file -Z1 "$base_zip") || fail 'cannot list the base archive'
    printf '%s\n' "$base_files" | awk -v folder="$previous/" '
        index($0, folder) != 1 || /(^|\/)\.\.?($|\/)|\/\/|\\/ || seen[$0]++ { exit 1 }
    ' || fail 'unexpected path in base archive'
    unset base_files
fi
listing=$(unzip_file -Z1 "$archive" 2> /dev/null) ||
    fail "cannot list $archive. Check the archive and install unzip with -Z1 support (Info-ZIP). On Debian and Ubuntu: sudo apt install unzip. On Alpine: apk add unzip"
[ "$(printf '%s\n' "$listing" | sed 's|/.*||' | sort -u)" = "$release" ] ||
    fail "$archive does not hold $release, the city that this version of the game needs"
if [ -n "$update" ]; then
    printf '%s\n' "$listing" | awk '/(^|\/)\.\.?($|\/)|\/\/|\\/ || seen[$0]++ { exit 1 }' ||
        fail 'unsafe or duplicate update filename'
fi
unset listing

mkdir -p "$data"
unpacked=
lock_held=
cleanup() {
    # A closed window sends its signal twice, and the second one would stop this.
    trap '' HUP INT QUIT TERM
    if [ -n "$unpacked" ]; then
        chmod -R u+rwX "$unpacked"
        rm -rf "${unpacked:?}"
    fi
    if [ -n "$lock_held" ]; then
        rmdir "$lock_held"
    fi
}
# As in install.sh, wait for mkdir to say whose lock it is before cleaning up.
taking_lock=
interrupted() {
    [ -n "$taking_lock" ] || exit "$1"
    pending_exit=$1
}
trap cleanup EXIT
trap 'interrupted 129' HUP
trap 'interrupted 130' INT
trap 'interrupted 131' QUIT
trap 'interrupted 143' TERM
# One run at a time installs into the data folder. install.sh takes this lock itself and says so.
if [ "${AETHERFALL_LOCK_HELD:-}" != "$lock" ]; then
    pending_exit=
    taking_lock=yes
    if (trap '' HUP INT QUIT TERM; exec mkdir "$lock" 2> /dev/null); then
        lock_held=$lock
    fi
    taking_lock=
    [ -z "$pending_exit" ] || exit "$pending_exit"
    [ -n "$lock_held" ] ||
        fail "cannot make the lock folder $lock. If another installation is running, wait for it. If none is, a crash or a power cut left that folder: ${red}delete$plain it, and any folder $data/.install-city.* too, and run this again."
fi
# Unpacked beside its final place, so that the last step is one rename.
unpacked=$(trap '' HUP INT QUIT TERM; exec mktemp -d "$data/.install-city.XXXXXX")
if [ -n "$base_zip" ]; then
    base=$unpacked/$previous
    say "unpacking base $base_zip"
    unzip_file -q "$base_zip" -d "$unpacked" || fail 'could not unpack the base city'
fi
say "unpacking $archive"
unzip_file -q "$archive" -d "$unpacked" || fail 'the archive is damaged or the disk is full'
chmod -R u+rwX "$unpacked"
if [ -n "$update" ]; then
    say "reusing unchanged files from $base"
    reuse_files "$unpacked/$release"
fi
say 'checking every file'
if ! check_sums "$unpacked/$release"; then
    [ -z "$update" ] || bad_base
    fail 'the archive is damaged: download it again'
fi
# mv would put the city inside a folder that appeared meanwhile.
[ ! -e "$target" ] || fail "$target appeared while this run was unpacking. Run this again: it checks that city."
mv "$unpacked/$release" "$target"
say "${green}installed in$plain $target"
