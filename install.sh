#!/bin/sh
# Install Aetherfall from nothing and offer to start it, on macOS and Linux. Windows has install.ps1.
#   sh install.sh [--yes] [--into FOLDER]
#   curl -fsSL https://raw.githubusercontent.com/bemcho/aetherfall/main/install.sh | sh
# Running it again does only what is still to do. It holds nothing but functions until the last
# line, so that a download of this script that was cut short runs nothing.

usage() {
    cat <<'EOF'
Usage: sh install.sh [--yes] [--into FOLDER]
  --yes          install what is missing without asking. Nothing is ever deleted without asking.
  --into FOLDER  where to put the game, when this script is run outside a copy of it.
EOF
}

say() {
    printf 'install: %s\n' "$*"
}

stop() {
    printf 'install: %s\n' "$*" >&2
    exit 1
}

# Stops after a program that failed. A program ended by a signal keeps the signal's exit code.
give_up() {
    status=$1
    shift
    case $status in
        130 | 143) exit "$status" ;;
    esac
    stop "$@"
}

finish() {
    status=$?
    rm -f -- "$temporary"
    case $status in
        0 | 1 | 130 | 143) exit "$status" ;;
    esac
    printf 'install: stopped, see the message above. Run this again when that is solved.\n' >&2
    exit 1
}

has() {
    command -v "$1" > /dev/null 2>&1
}

read_options() {
    assume_yes=no
    into=
    while [ "$#" -gt 0 ]; do
        case $1 in
            --yes) assume_yes=yes ;;
            --into)
                case ${2:-} in
                    '' | -*) stop '--into needs a folder: sh install.sh --into FOLDER' ;;
                esac
                into=$2
                shift ;;
            --help)
                usage
                exit 0 ;;
            *) stop "unknown option $1. Use: sh install.sh [--yes] [--into FOLDER]" ;;
        esac
        shift
    done
}

# Questions go through the terminal itself: with "curl | sh" the standard input is this script.
look_for_terminal() {
    if (: < /dev/tty > /dev/tty) 2> /dev/null; then
        terminal=yes
    else
        terminal=no
        say 'There is no terminal to ask in, so nothing is installed without --yes, nothing is deleted and the game is not started.'
    fi
}

# True only for a yes typed in the terminal.
ask() {
    [ "$terminal" = yes ] || return 1
    printf '%s [y/N] ' "$1" > /dev/tty
    answer=
    read -r answer < /dev/tty || return 1
    case $answer in
        [Yy] | [Yy][Ee][Ss]) return 0 ;;
    esac
    return 1
}

may_install() {
    [ "$assume_yes" = yes ] || ask "$1"
}

read_system() {
    system=$(uname -s)
    machine=$(uname -m)
    case $system in
        Darwin)
            [ "$machine" = arm64 ] || say 'Nobody has tried the game on an Intel Mac yet. Going on.' ;;
        Linux)
            [ "$machine" = x86_64 ] || say "Nobody has tried the game on Linux on $machine yet. Going on." ;;
        *) stop 'this script is for macOS and Linux. On Windows, run install.ps1.' ;;
    esac
}

is_checkout() {
    [ -f "$1/tools/install_city.sh" ] && [ -f "$1/crates/aetherfall/Cargo.toml" ]
}

# The copy of the game that this script is part of, if it was started from one.
own_checkout() {
    [ "${0##*/}" = install.sh ] && [ -f "$0" ] || return 1
    folder=$(cd "$(dirname "$0")" && pwd) || return 1
    is_checkout "$folder" && printf '%s\n' "$folder"
}

# ---- What is missing ----

has_library() {
    has pkg-config && pkg-config --exists "$1"
}

# One line for each part that a Linux build lacks: its Debian package, then its name in words.
# The three libraries are those that alsa-sys, libudev-sys and wayland-sys ask pkg-config for.
missing_linux_parts() {
    has git || echo 'git Git'
    has curl || echo 'curl curl'
    has unzip || echo 'unzip unzip'
    has cc || echo 'build-essential a C compiler'
    has pkg-config || echo 'pkg-config pkg-config'
    has_library alsa || echo 'libasound2-dev the ALSA development files, for sound'
    has_library libudev || echo 'libudev-dev the udev development files, for game pads'
    has_library wayland-client || echo 'libwayland-dev the Wayland development files, for the window'
}

missing_mac_parts() {
    xcode-select -p > /dev/null 2>&1 || echo "xcode Apple's command-line tools, with the compiler and Git"
}

# rustup puts Rust in a folder that only new terminals know about.
take_cargo_env() {
    cargo_env=${CARGO_HOME:-$HOME/.cargo}/env
    if ! has cargo && [ -f "$cargo_env" ]; then
        . "$cargo_env"
    fi
}

get_what_is_missing() {
    take_cargo_env
    case $system in
        Darwin) parts=$(missing_mac_parts) ;;
        *) parts=$(missing_linux_parts) ;;
    esac
    rust_is_missing=no
    has cargo || rust_is_missing=yes
    [ -n "$parts" ] || [ "$rust_is_missing" = yes ] || return 0

    say 'Missing on this computer:'
    [ -z "$parts" ] || printf '%s\n' "$parts" | sed 's/^[^ ]* /  - /'
    [ "$rust_is_missing" = no ] || echo '  - Rust, the programming language the game is written in'
    if [ -n "$parts" ]; then
        case $system in
            Darwin) install_apple_tools ;;
            *) install_packages ;;
        esac
    fi
    [ "$rust_is_missing" = no ] || install_rust
}

# Apple installs in a window of its own and does not say when it is done, so this run ends here.
install_apple_tools() {
    may_install "Open Apple's window that installs its command-line tools (xcode-select --install)?" ||
        stop "install Apple's command-line tools with: xcode-select --install. Then run this again."
    xcode-select --install ||
        give_up $? "Apple's window did not open. Run xcode-select --install yourself, then run this again."
    stop "Apple's own window is open. When it is done, run this again."
}

install_packages() {
    packages=$(printf '%s\n' "$parts" | awk '{ printf " %s", $1 }')
    has apt-get || stop 'install these with your package manager, then run this again.'
    apt_options=
    if [ "$assume_yes" = yes ]; then
        apt_options=' -y'
    fi
    say 'This command installs them:'
    printf '  sudo apt-get install%s%s\n' "$apt_options" "$packages"
    may_install 'Run it now?' || stop 'run that command yourself, then run this again.'
    answers_from=/dev/null
    if [ "$terminal" = yes ]; then
        answers_from=/dev/tty
    fi
    # Unquoted on purpose: each package is one argument.
    sudo apt-get install $apt_options $packages < "$answers_from" ||
        give_up $? 'the packages were not installed. Try "sudo apt-get update", then run this again.'
}

install_rust() {
    may_install "Install Rust now with rustup, its official installer (https://rustup.rs)?" ||
        stop 'install Rust from https://rustup.rs, then run this again.'
    temporary=$(mktemp "${TMPDIR:-/tmp}/aetherfall-rustup.XXXXXX")
    curl --proto '=https' --tlsv1.2 -sSf -o "$temporary" https://sh.rustup.rs < /dev/null ||
        give_up $? 'the Rust installer could not be downloaded. Check the connection and run this again.'
    sh "$temporary" -y < /dev/null ||
        give_up $? 'Rust was not installed, see the message above. Then run this again.'
    rm -f -- "$temporary"
    take_cargo_env
    has cargo || stop 'Rust is installed. Open a new terminal and run this again.'
}

# ---- A copy of the game ----

require_a_place_to_clone() {
    [ -n "$into" ] || [ "$terminal" = yes ] ||
        stop 'there is no terminal to ask where the game shall go. Run this again with --into FOLDER.'
}

place_to_clone() {
    place=$into
    if [ -z "$place" ]; then
        printf 'Where shall the game go? Press Enter for ./aetherfall: ' > /dev/tty
        read -r place < /dev/tty || stop 'no folder was named. Run this again.'
        place=${place:-aetherfall}
        case $place in
            '~/'*) place=$HOME/${place#??} ;;
        esac
    fi
    case $place in
        /*) printf '%s\n' "$place" ;;
        *) printf './%s\n' "${place#./}" ;;
    esac
}

# An existing copy of the game is used as it is: never pulled, reset or changed.
clone_and_hand_over() {
    folder=$(place_to_clone)
    if is_checkout "$folder"; then
        say "Using the copy of the game in $folder."
    else
        say "Getting the game into $folder."
        git clone https://github.com/bemcho/aetherfall.git "$folder" < /dev/null ||
            give_up $? "the game could not be copied into $folder. Check the connection, or choose an empty folder with --into."
    fi
    [ -f "$folder/install.sh" ] ||
        stop "the copy in $folder is older and has no install.sh. Run git pull there, then sh install.sh."
    exec sh "$folder/install.sh" "$@"
}

# ---- The city ----

# /bin/sh, not sh: in some builds of "busybox sh" that name, and unzip with it, are busybox's own,
# and its unzip cannot do what tools/install_city.sh asks of it.
run_city_installer() {
    /bin/sh tools/install_city.sh "$@"
}

is_number() {
    case $1 in
        '' | *[!0123456789]*) return 1 ;;
    esac
}

# Letters, digits, dot, underscore and hyphen: nothing that a shell or a path reads as more.
is_plain_name() {
    case $1 in
        '' | .* | -* | *[!ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789._-]*) return 1 ;;
    esac
}

list_value() {
    awk -v key="$1" '$1 == key { print $2 }' tools/city_archive.txt | tr -d '\r'
}

refuse_damaged_list() {
    stop 'tools/city_archive.txt is damaged. Get a fresh copy of the game and run this again.'
}

# Sets the archive's name, size and sum, its pieces if it has any, and the space it needs.
read_list() {
    listed=$(awk '!/^#/ && NF == 3' tools/city_archive.txt | tr -d '\r')
    unpacked_bytes=$(list_value unpacked-bytes)
    margin_bytes=$(list_value margin-bytes)
    is_number "$unpacked_bytes" && is_number "$margin_bytes" && [ -n "$listed" ] || refuse_damaged_list
    while read -r name size sum; do
        is_plain_name "$name" && is_number "$size" && [ "${#sum}" -eq 64 ] || refuse_damaged_list
    done <<EOF
$listed
EOF
    read -r archive_name archive_size archive_sum <<EOF
$listed
EOF
    pieces=$(printf '%s\n' "$listed" | sed 1d)
}

# http is allowed for one address only: a server on this computer, as the tests run it.
is_local_address() {
    case $1 in
        http://127.0.0.1:*) ;;
        *) return 1 ;;
    esac
    port=${1#http://127.0.0.1:}
    is_number "${port%%/*}"
}

find_city_folder() {
    target=$(run_city_installer --target) || give_up $? 'see the message above.'
    data=${target%/*}
    release=${target##*/}
    downloads=$data/downloads
    address=${AETHERFALL_CITY_URL:-https://github.com/bemcho/aetherfall/releases/download/city-${release##*-}}
    protocol='=https'
    if is_local_address "$address"; then
        protocol='=http'
    fi
}

size_of() {
    if [ -f "$1" ]; then
        echo $(($(wc -c < "$1")))
    else
        echo 0
    fi
}

sum_of() {
    # Every Mac has shasum, and Linux has at least sha256sum.
    if has shasum; then
        shasum -a 256 "$1"
    else
        sha256sum "$1"
    fi | awk '{ print $1 }'
}

# FILE SIZE SHA256
fits() {
    [ -f "$1" ] && [ "$(size_of "$1")" -eq "$2" ] && [ "$(sum_of "$1")" = "$3" ]
}

human_size() {
    awk -v kb="$1" 'BEGIN {
        if (kb >= 1048576) printf "%.1f GB\n", kb / 1048576
        else printf "%d MB\n", int((kb + 1023) / 1024)
    }'
}

free_kb_for() {
    existing=$1
    while [ ! -d "$existing" ]; do
        existing=$(dirname "$existing")
    done
    df -Pk "$existing" | awk 'NR == 2 { for (i = 2; i <= NF; i++) if ($i ~ /%$/) { print $(i - 1); exit } }'
}

# BYTES still to be downloaded, beside what unpacking needs.
require_room() {
    needed_kb=$((($1 + unpacked_bytes + margin_bytes) / 1024))
    free_kb=$(free_kb_for "$data")
    is_number "$free_kb" || stop "cannot tell how much space is free in $data."
    [ "$free_kb" -ge "$needed_kb" ] ||
        stop "not enough free space in $data: the city needs $(human_size "$needed_kb"), and $(human_size "$free_kb") are free. Make room and run this again."
}

# NAME SIZE: how much of a listed file is not here yet.
bytes_missing() {
    present=$(size_of "$downloads/$1")
    [ "$present" -gt 0 ] || present=$(size_of "$downloads/$1.part")
    [ "$present" -le "$2" ] || present=0
    echo $(($2 - present))
}

bytes_to_download() {
    if [ -z "$pieces" ]; then
        bytes_missing "$archive_name" "$archive_size"
        return
    fi
    # The pieces and the joined archive lie side by side until the player deletes them.
    total=$archive_size
    while read -r name size sum; do
        total=$((total + $(bytes_missing "$name" "$size")))
    done <<EOF
$pieces
EOF
    echo "$total"
}

# A file of the script's own that is not what the list says is of no use: it goes, and the run stops.
discard() {
    rm -f -- "$1"
    stop "$1 did not arrive correctly, so it was removed. Run this again to download it."
}

# PART FINAL SIZE SHA256
keep_if_whole() {
    [ "$(size_of "$1")" -ge "$3" ] ||
        stop "the download of ${2##*/} stopped early. Run this again: it goes on where it stopped."
    say "Checking ${2##*/}."
    fits "$1" "$3" "$4" || discard "$1"
    mv -- "$1" "$2"
}

# ADDRESS FILE: prints the server's answer code.
run_curl() {
    curl --fail --location --proto "$protocol" --continue-at - --progress-bar \
        --write-out '%{http_code}' --output "$2" "$1" < /dev/null
}

# ADDRESS FILE
transfer() {
    status=0
    code=$(run_curl "$1" "$2") || status=$?
    # 33 and 36: the server cannot go on from the middle of a file.
    if [ "$status" -eq 33 ] || [ "$status" -eq 36 ]; then
        say 'The server cannot go on where the download stopped, so it starts again.'
        rm -f -- "$2"
        status=0
        code=$(run_curl "$1" "$2") || status=$?
    fi
    [ "$status" -ne 0 ] || return 0
    [ "$code" != 404 ] ||
        stop "this city is not published yet ($1 was not found). If you have $archive_name, put it in your Downloads folder and run this again."
    give_up "$status" 'the download stopped. Check the connection and run this again: it goes on where it stopped.'
}

# NAME SIZE SHA256: puts one listed file into the downloads folder.
fetch() {
    final=$downloads/$1
    if [ -e "$final" ]; then
        fits "$final" "$2" "$3" || discard "$final"
        return 0
    fi
    [ ! -L "$final.part" ] || stop "$final.part is a link. Remove the link and run this again."
    if [ "$(size_of "$final.part")" -lt "$2" ]; then
        say "Downloading $1 ($(human_size $(($2 / 1024))))."
        transfer "$address/$1" "$final.part"
    fi
    keep_if_whole "$final.part" "$final" "$2" "$3"
}

join_pieces() {
    joined=$downloads/$archive_name.part
    : > "$joined"
    while read -r name size sum; do
        cat "$downloads/$name" >> "$joined" ||
            give_up $? 'the pieces could not be joined. Make room on the disk and run this again.'
    done <<EOF
$pieces
EOF
    keep_if_whole "$joined" "$downloads/$archive_name" "$archive_size" "$archive_sum"
}

download_archive() {
    mkdir -p "$downloads"
    if [ -z "$pieces" ]; then
        fetch "$archive_name" "$archive_size" "$archive_sum"
        return
    fi
    while read -r name size sum; do
        fetch "$name" "$size" "$sum"
    done <<EOF
$pieces
EOF
    join_pieces
}

# Sets archive to a whole and checked archive, downloading it only if there is none.
find_archive() {
    # A linked folder could be the player's own Downloads, where nothing may be removed.
    [ ! -L "$downloads" ] || stop "$downloads is a link. Remove the link and run this again."
    archive=$downloads/$archive_name
    if [ -e "$archive" ]; then
        say "Checking $archive, downloaded before."
        fits "$archive" "$archive_size" "$archive_sum" || discard "$archive"
        require_room 0
        return
    fi
    own_copy=$HOME/Downloads/$archive_name
    if [ -f "$own_copy" ]; then
        say "Checking $own_copy."
        if fits "$own_copy" "$archive_size" "$archive_sum"; then
            archive=$own_copy
            require_room 0
            return
        fi
        say "$own_copy is not the city that this version needs. It stays there; the right one is downloaded."
    fi
    require_room "$(bytes_to_download)"
    download_archive
}

# tools/install_city.sh owns the city: it unpacks, checks every file and leaves a good city alone.
install_city() {
    if [ -e "$target" ]; then
        run_city_installer ||
            give_up $? 'the installed city is not right, see the line above.'
        return
    fi
    find_archive
    run_city_installer "$archive" ||
        give_up $? 'the city was not installed, see the line above. Then run this again.'
}

# ---- The build ----

# The revision of a checkout without changes. Fails for any other folder.
clean_revision() {
    changes=$(git status --porcelain 2> /dev/null) || return 1
    [ -z "$changes" ] || return 1
    git rev-parse HEAD 2> /dev/null
}

# A stamp names the revision that was built, so that a second run builds nothing.
build_game() {
    stamp=target/release/.install-sh
    revision=$(clean_revision) || revision=
    if [ -n "$revision" ] && [ -x target/release/aetherfall ] &&
        [ "$(cat "$stamp" 2> /dev/null)" = "$revision" ]; then
        say 'The game is built already.'
        return
    fi
    say 'Building the game. The first time takes long: it downloads and compiles the engine.'
    CARGO_TARGET_DIR="$checkout/target" cargo build --release -p aetherfall < /dev/null ||
        give_up $? 'the game did not build. If the message above asks for a newer Rust, install rustup from https://rustup.rs. Then run this again.'
    [ -x target/release/aetherfall ] || stop 'the build ended without the program target/release/aetherfall.'
    if [ -n "$revision" ]; then
        printf '%s\n' "$revision" > "$stamp"
    else
        rm -f -- "$stamp"
    fi
}

# ---- Cleaning up ----

is_real_folder() {
    [ -d "$1" ] && [ ! -L "$1" ]
}

is_real_file() {
    [ -f "$1" ] && [ ! -L "$1" ]
}

folder_kb() {
    du -sk "$@" | awk '{ total += $1 } END { print total }'
}

# The city's files are installed read-only, so they are made writable first.
remove_folder() {
    chmod -R u+rwX "$1" && rm -rf -- "$1" ||
        give_up $? "$1 could not be deleted completely. Delete it by hand."
    say "Deleted $1."
}

# The listed names, and their unfinished downloads, that are in the downloads folder.
own_downloads() {
    for listed_name in $(printf '%s\n' "$listed" | awk '{ print $1 }'); do
        for name in "$listed_name" "$listed_name.part"; do
            if is_real_file "$downloads/$name"; then
                echo "$name"
            fi
        done
    done
}

offer_downloads() {
    is_real_folder "$downloads" || return 0
    names=$(own_downloads)
    [ -n "$names" ] || return 0
    total=0
    say "Downloaded files in $downloads:"
    for name in $names; do
        total=$((total + $(size_of "$downloads/$name")))
        echo "  - $name"
    done
    ask "Delete the downloaded city archive ($(human_size $((total / 1024))))? The installed city does not need it." || return 0
    for name in $names; do
        if is_real_file "$downloads/$name"; then
            rm -f -- "$downloads/$name"
            say "Deleted $downloads/$name."
        fi
    done
}

# The city folder of another version of the game. Never a link, never the city in use.
is_old_city() {
    is_real_folder "$1" || return 1
    is_plain_name "${1##*/}" || return 1
    # -ef: the same folder by any name, also when the city in use is reached through a link.
    ! [ "$1" -ef "$target" ]
}

offer_old_cities() {
    for folder in "$data"/release-*; do
        is_old_city "$folder" || continue
        ask "Delete the older city ${folder##*/} ($(human_size "$(folder_kb "$folder")"))? Another copy of the game may still need it." || continue
        is_old_city "$folder" || continue
        remove_folder "$folder"
    done
}

offer_build_leftovers() {
    # A linked target folder may be shared with other projects.
    is_real_folder target && is_real_folder target/release || return 0
    leftovers=
    for name in deps build incremental .fingerprint; do
        if is_real_folder "target/release/$name"; then
            leftovers="$leftovers target/release/$name"
        fi
    done
    [ -n "$leftovers" ] || return 0
    # Unquoted on purpose: these are the fixed names above, without spaces.
    ask "Delete what the build left in target/release ($(human_size "$(folder_kb $leftovers)"))? The game keeps working, but the next update compiles everything again." || return 0
    for leftover in $leftovers; do
        if is_real_folder "$leftover"; then
            remove_folder "$checkout/$leftover"
        fi
    done
}

offer_clean_up() {
    [ "$terminal" = yes ] || return 0
    offer_downloads
    offer_old_cities
    offer_build_leftovers
}

# ---- Starting ----

quoted() {
    printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"
}

# The program itself is started: "cargo run" would build again after the clean-up.
offer_to_start() {
    say 'Aetherfall is ready. To start it later:'
    printf '  cd %s && BEVY_ASSET_ROOT="$PWD" target/release/aetherfall\n' "$(quoted "$checkout")"
    ask 'Start the game now?' || return 0
    BEVY_ASSET_ROOT="$checkout" ./target/release/aetherfall < /dev/null ||
        give_up $? 'the game stopped with an error, see its messages above.'
}

install_in_checkout() {
    # Compared before the folder changes: a relative --into is meant from where the run started.
    if [ -n "$into" ] && ! [ "$into" -ef "$checkout" ]; then
        say "--into counts only outside a copy of the game. Using $checkout."
    fi
    cd "$checkout"
    find_city_folder
    read_list
    install_city
    build_game
    offer_clean_up
    offer_to_start
}

main() {
    set -eu
    unset CDPATH
    temporary=
    trap finish EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    read_options "$@"
    look_for_terminal
    read_system
    if checkout=$(own_checkout); then
        get_what_is_missing
        install_in_checkout
    else
        require_a_place_to_clone
        get_what_is_missing
        clone_and_hand_over "$@"
    fi
}

# The braces make a line that was cut short a syntax error instead of a run without its options.
{ main "$@"; }
