#!/bin/sh
# Install Aetherfall from nothing and offer to start it, on macOS and Linux. Windows has install.ps1.
#   sh install.sh [--yes] [--portable] [--into FOLDER]
#   curl -fsSL https://raw.githubusercontent.com/bemcho/aetherfall/main/install.sh | sh
# Running it again does only what is still to do. It holds nothing but functions until the last
# line, so that a download of this script that was cut short runs nothing.

usage() {
    cat <<'EOF'
Usage: sh install.sh [--yes] [--portable] [--into FOLDER]
  --yes          install missing tools without asking. Nothing is ever deleted without asking.
  --portable     skip CPU-specific tuning, for another computer of the same architecture.
  --into FOLDER  where to put the game, when this script is run outside a copy of it.
EOF
}

# Colours are for a person at a terminal. A log, NO_COLOR (https://no-color.org) and a terminal
# without colours get the same words plain. Red is only for errors and for what deletes.
choose_colours() {
    plain='' strong='' red='' green='' yellow='' cyan='' command=''
    [ -t 1 ] && [ -t 2 ] && [ -z "${NO_COLOR:-}" ] || return 0
    case ${TERM:-dumb} in dumb) return 0 ;; esac
    escape=$(printf '\033[')
    plain=${escape}0m strong=${escape}1m red="${escape}1;31m" green="${escape}1;32m"
    yellow=${escape}33m cyan=${escape}36m command="${escape}1;36m"
}

say() {
    printf '%sinstall:%s %s\n' "$cyan" "$plain" "$*"
}

say_done() {
    printf '%sinstall:%s %s%s%s\n' "$cyan" "$plain" "$green" "$*" "$plain"
}

warn() {
    printf '%sinstall:%s %s\n' "$yellow" "$plain" "$*"
}

stop() {
    printf '%sinstall:%s %s\n' "$red" "$plain" "$*" >&2
    exit 1
}

# Stops after a program that failed. A program ended by a signal keeps the signal's exit code.
give_up() {
    status=$1
    shift
    case $status in
        129 | 130 | 131 | 143) exit "$status" ;;
    esac
    stop "$@"
}

finish() {
    # A closed terminal can signal twice. Save the first status and defer
    # another interrupt in the same command, before the traps can be disabled.
    status=$? changing_lock=yes
    trap '' HUP INT QUIT TERM
    # Only a new $! belongs to this question. The reader can inherit
    # ignored TERM and ignores keyboard interrupts in the background.
    if [ -n "$before_reader" ] && [ "${!:-none}" != "$before_reader" ]; then
        kill -KILL "$!" 2>/dev/null || :
        wait "$!" 2>/dev/null || :
    fi
    release_lock
    [ -z "$temporary" ] || rm -f -- "${temporary:?}"
    restore_terminal
    case $status in
        0 | 1 | 129 | 130 | 131 | 143) exit "$status" ;;
    esac
    printf '%sinstall:%s stopped, see the message above. Run this again when that is solved.\n' "$red" "$plain" >&2
    exit 1
}

has() {
    command -v "$1" > /dev/null 2>&1
}

read_options() {
    assume_yes=no
    portable=no
    into=
    while [ "$#" -gt 0 ]; do
        case $1 in
            --yes) assume_yes=yes ;;
            --portable) portable=yes ;;
            --into)
                case ${2:-} in
                    '' | -*) stop '--into needs a folder: sh install.sh --into FOLDER' ;;
                esac
                into=$2
                shift ;;
            --help)
                usage
                exit 0 ;;
            *) stop "unknown option $1. Use: sh install.sh [--yes] [--portable] [--into FOLDER]" ;;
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
        warn 'There is no terminal to ask in. The city and the game are installed all the same, but tools only with --yes. Nothing is deleted and the game is not started.'
    fi
}

restore_terminal() {
    [ -n "$terminal_settings" ] || return 0
    stty "$terminal_settings" 2> /dev/null < /dev/tty ||
        warn 'The terminal could not be set back as it was. Type: stty sane' || :
    terminal_settings=
}

# Keys pressed while the script was busy would answer the next question. This reads them away
# without waiting, and fails where the terminal cannot be set to do that.
discard_typed_input() {
    terminal_settings=$(stty -g 2> /dev/null < /dev/tty) || return 1
    discarded=0
    stty -icanon min 0 time 0 2> /dev/null < /dev/tty && cat < /dev/tty > /dev/null || discarded=1
    restore_terminal
    return "$discarded"
}

# A signal just as the shell enters read can leave it waiting for a key.
# Wait lets the installer run its traps. For the folder question only,
# return the text in a private file. Otherwise only an explicit yes succeeds.
read_prompt() {
    before_reader=${!:-none}
    (
        printf '%s %s' "$1" "$plain" > /dev/tty || exit 1
        read -r answer < /dev/tty || exit 1
        if [ "$#" -eq 2 ]; then
            printf '%s\n' "$answer" > "$2" || exit 1
            exit 0
        fi
        case $answer in
            [Yy] | [Yy][Ee][Ss]) exit 0 ;;
            *) exit 1 ;;
        esac
    ) &
    reply_status=0
    wait "$!" || reply_status=$?
    before_reader=
    return "$reply_status"
}

read_yes() {
    read_prompt "$1 ${command}[y/N]"
}

ask() {
    [ "$terminal" = yes ] || return 1
    discard_typed_input || warn 'Keys pressed before this question may answer it.'
    read_yes "$1"
}

# Nothing is deleted for a yes that may have been typed before the question was there.
ask_to_delete() {
    [ "$terminal" = yes ] || return 1
    if ! discard_typed_input; then
        warn 'Left where it is: this terminal cannot clear the keys that were pressed earlier.'
        return 1
    fi
    read_yes "$1"
}

may_install() {
    [ "$assume_yes" = yes ] || ask "$1"
}

read_system() {
    system=$(uname -s)
    machine=$(uname -m)
    case $system in
        Darwin)
            [ "$machine" = arm64 ] || warn 'Nobody has tried the game on an Intel Mac yet. Going on.' ;;
        Linux)
            [ "$machine" = x86_64 ] || warn "Nobody has tried the game on Linux on $machine yet. Going on." ;;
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

    warn 'Missing on this computer:'
    [ -z "$parts" ] || printf '%s\n' "$parts" | sed "s/^[^ ]* /  ${yellow}-$plain /"
    [ "$rust_is_missing" = no ] || echo "  ${yellow}-$plain Rust, the programming language the game is written in"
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
    printf '  %ssudo apt-get install%s%s%s\n' "$command" "$apt_options" "$packages" "$plain"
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
    temporary=$(trap '' HUP INT QUIT TERM; exec mktemp "${TMPDIR:-/tmp}/aetherfall-rustup.XXXXXX")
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

# Sets clone_folder. Not for $( ): only this shell's own trap can set the terminal back.
choose_place_to_clone() {
    place=$into
    if [ -z "$place" ]; then
        discard_typed_input || warn 'Keys pressed before this question may answer it.'
        # A signal must leave mktemp time to tell finish which file to remove.
        temporary=$(trap '' HUP INT QUIT TERM; exec mktemp "${TMPDIR:-/tmp}/aetherfall-folder.XXXXXX") ||
            stop 'cannot make a private answer file. Check TMPDIR or use --into FOLDER.'
        read_prompt "Where shall the game go? Press Enter for $command./aetherfall:" "$temporary" &&
            read -r place < "$temporary" || stop 'no folder was named. Run this again.'
        rm -f -- "$temporary"
        temporary=
        place=${place:-aetherfall}
        case $place in
            '~/'*) place=$HOME/${place#??} ;;
        esac
    fi
    case $place in
        /*) clone_folder=$place ;;
        *) clone_folder=./${place#./} ;;
    esac
}

# An existing copy of the game is used as it is: never pulled, reset or changed.
clone_and_hand_over() {
    choose_place_to_clone
    if is_checkout "$clone_folder"; then
        say "Using the copy of the game in $strong$clone_folder$plain."
    else
        say "Getting the game into $strong$clone_folder$plain."
        git clone https://github.com/bemcho/aetherfall.git "$clone_folder" < /dev/null ||
            give_up $? "the game could not be copied into $clone_folder. Check the connection, or choose an empty folder with --into."
    fi
    [ -f "$clone_folder/install.sh" ] ||
        stop "the copy in $clone_folder is older and has no install.sh. Run git pull there, then sh install.sh."
    exec sh "$clone_folder/install.sh" "$@"
}

# ---- The city ----

# /bin/sh, not sh: in some builds of "busybox sh" that name, and unzip with it, are busybox's own,
# and its unzip cannot do what tools/install_city.sh asks of it.
run_city_installer() {
    AETHERFALL_LOCK_HELD=$lock_held /bin/sh tools/install_city.sh "$@"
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
    target=$(run_city_installer --target) ||
        give_up $? 'this copy of the game does not say which city it needs, see the message above. Get a fresh copy and run this again.'
    data=${target%/*}
    release=${target##*/}
    downloads=$data/downloads
    lock=$data/.install-lock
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
    is_number "$free_kb" ||
        stop "cannot tell how much space is free in $data. Check that the disk is ready and run this again."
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
    stop "$1 did not arrive correctly, so it was ${red}removed$plain. Run this again to download it."
}

# Through a link the script would write, or delete, in a place that is not its own.
refuse_link() {
    [ ! -L "$1" ] || stop "$1 is a link. ${red}Remove$plain the link and run this again."
}

# NAME SIZE: after an answer that the server sent to its end. Going on from a file that is too
# short would end the same way every time, so it goes.
discard_if_short() {
    [ "$(size_of "$downloads/$1.part")" -lt "$2" ] || return 0
    rm -f -- "${downloads:?}/${1:?}.part"
    stop "the published $1 does not fit this version of the game: it is shorter than tools/city_archive.txt says. What arrived was ${red}removed$plain. Get a fresh copy of the game and run this again."
}

# PART FINAL SIZE SHA256
keep_if_whole() {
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
        warn 'The server cannot go on where the download stopped, so it starts again.'
        rm -f -- "$2"
        status=0
        code=$(run_curl "$1" "$2") || status=$?
    fi
    [ "$status" -ne 0 ] || return 0
    [ "$status" -ne 23 ] ||
        stop 'the download could not be written: the disk is probably full. Make room and run this again: it goes on where it stopped.'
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
    refuse_link "$final.part"
    if [ "$(size_of "$final.part")" -lt "$2" ]; then
        say "Downloading $strong$1$plain ($yellow$(human_size $(($2 / 1024)))$plain)."
        transfer "$address/$1" "$final.part"
        discard_if_short "$1" "$2"
    fi
    keep_if_whole "$final.part" "$final" "$2" "$3"
}

join_pieces() {
    joined=$downloads/$archive_name.part
    refuse_link "$joined"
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
    refuse_link "$downloads"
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
        warn "$own_copy is not the city that this version needs. It stays there; the right one is downloaded."
    fi
    require_room "$(bytes_to_download)"
    download_archive
}

# Finish must know who owns the lock after either mkdir or rmdir.
interrupted() {
    [ -n "$changing_lock" ] || exit "$1"
    pending_exit=$1
}

# One run at a time downloads into the data folder. tools/install_city.sh takes the same folder
# as its lock when it runs alone. mkdir makes the folder or fails: two runs cannot both get it.
try_lock() {
    pending_exit=
    changing_lock=yes
    if (trap '' HUP INT QUIT TERM; exec mkdir "$lock" 2> /dev/null); then
        lock_held=$lock
    fi
    changing_lock=
    [ -z "$pending_exit" ] || exit "$pending_exit"
    [ -n "$lock_held" ]
}

release_lock() {
    [ -n "$lock_held" ] || return 0
    pending_exit=
    changing_lock=yes
    # A group signal can stop the child before its trap runs. In that case
    # leave our lock for finish. After a successful removal it may be someone else's.
    if (trap '' HUP INT QUIT TERM; exec rmdir "$lock_held"); then
        lock_held=
    elif [ -z "$pending_exit" ]; then
        warn "${red}Delete$plain the folder $lock_held by hand." || :
        lock_held=
    fi
    changing_lock=
    [ -z "$pending_exit" ] || exit "$pending_exit"
}

# Compare remaining transfer bytes, excluding the room for joining the full ZIP.
select_update() {
    candidates=$(run_city_installer --update) || return 1
    [ -n "$candidates" ] || return 0
    best=$(bytes_to_download)
    if [ -n "$pieces" ]; then best=$((best - archive_size)); fi
    choice=
    while read -r previous name size sum; do
        needed=$(bytes_missing "$name" "$size")
        if [ -f "$HOME/Downloads/$name" ] && fits "$HOME/Downloads/$name" "$size" "$sum"; then
            needed=0
        fi
        if [ "$needed" -lt "$best" ]; then
            best=$needed
            choice="$previous $name $size $sum"
        fi
    done <<EOF
$candidates
EOF
    printf '%s\n' "$choice"
}

# For an update-only release, the full ZIP is still hosted on the base
# release. An installed base avoids downloading and extracting it.
install_from_base() {
    read -r previous update_name update_size update_sum base_bytes <<EOF
$1
EOF
    [ "$archive_name" = "aetherfall-city-${previous##*-}.zip" ] || refuse_damaged_list
    archive_name=$update_name
    archive_size=$update_size
    archive_sum=$update_sum
    pieces=
    find_archive
    patch=$archive
    read_list
    if [ -d "$data/$previous" ] && [ ! -L "$data/$previous" ]; then
        result=0
        run_city_installer "$patch" || result=$?
        case $result in
            0) return ;;
            3) warn "The local copy of $previous is incomplete. Getting a clean base archive." ;;
            *) give_up "$result" 'the city update could not be installed' ;;
        esac
    fi
    address=${AETHERFALL_CITY_URL:-https://github.com/bemcho/aetherfall/releases/download/city-${previous##*-}}
    # The two extractions share one temporary folder. Unchanged files move into place.
    patch_bytes=$(LC_ALL=C /usr/bin/env unzip -Z -t "$patch" 2>/dev/null |
        awk '$4 == "bytes" && $5 == "uncompressed," { print $3 }')
    is_number "$patch_bytes" || patch_bytes=$unpacked_bytes
    staged=$((base_bytes + patch_bytes))
    if [ "$staged" -gt "$unpacked_bytes" ]; then unpacked_bytes=$staged; fi
    find_archive
    run_city_installer "$patch" --base-archive "$archive" ||
        give_up $? 'the base and city update could not be installed'
}

# tools/install_city.sh owns the city: it unpacks, checks every file and leaves a good city alone.
install_city() {
    if [ -e "$target" ]; then
        run_city_installer ||
            give_up $? 'the installed city is not right, see the line above.'
        return
    fi
    mkdir -p "$data"
    try_lock ||
        stop "cannot make the lock folder $lock. If another installation is running, wait for it. If none is, a crash or a power cut left that folder: ${red}delete$plain it, and any folder $data/.install-city.* too, and run this again."
    base_update=$(run_city_installer --base) || give_up $? 'cannot read the base city release'
    if [ -n "$base_update" ]; then
        install_from_base "$base_update"
        release_lock
        return
    fi
    # Prefer a complete local ZIP. Otherwise a matching previous city can
    # supply unchanged files while the standard downloader fetches one update.
    update=
    if [ ! -f "$downloads/$archive_name" ] && [ ! -f "$HOME/Downloads/$archive_name" ]; then
        update=$(select_update) || give_up $? 'cannot read the city update list'
    fi
    if [ -n "$update" ]; then
        read -r previous archive_name archive_size archive_sum <<EOF
$update
EOF
        pieces=
        say "Updating from $strong$previous$plain. The existing city stays in place."
        find_archive
        result=0
        run_city_installer "$archive" || result=$?
        read_list
        case $result in
            0) release_lock; return ;;
            3) warn 'The previous files do not match. Downloading the full city.' ;;
            *) give_up "$result" 'the city update could not be installed' ;;
        esac
    fi
    find_archive
    run_city_installer "$archive" ||
        give_up $? 'the city was not installed, see the line above. Then run this again.'
    release_lock
}

# A git pull while this script runs can make the source need another city than the one installed.
require_the_same_city() {
    needed=$(run_city_installer --target) ||
        give_up $? 'the copy of the game changed while this ran, see the message above. Run this again.'
    [ "$needed" = "$target" ] ||
        stop "the copy of the game changed while this ran: it now needs the city ${needed##*/}, not $release. Run this again."
}

# ---- The build ----

# The revision of a checkout without changes. Fails for any other folder.
clean_revision() {
    changes=$(git status --porcelain 2> /dev/null) || return 1
    [ -z "$changes" ] || return 1
    git rev-parse HEAD 2> /dev/null
}

say_room_for_the_build() {
    free_kb=$(free_kb_for "$checkout")
    if is_number "$free_kb"; then
        say "Free space where the game is built: $yellow$(human_size "$free_kb")$plain. A first build needs several GB."
    else
        say 'A first build needs several GB of free space.'
    fi
}

# Aim for 2 GiB per compiler with 2 GiB left over. Keep at least two jobs
# on a multicore host unless the caller has set CARGO_BUILD_JOBS.
build_jobs() {
    case $system in
        Darwin)
            cores=$(sysctl -n hw.logicalcpu 2>/dev/null) || return 1
            bytes=$(sysctl -n hw.memsize 2>/dev/null) || return 1 ;;
        Linux)
            cores=$(nproc 2>/dev/null) || return 1
            bytes=$(awk '/^MemAvailable:/ {printf "%.0f", $2 * 1024}' /proc/meminfo 2>/dev/null) || return 1 ;;
        *) return 1 ;;
    esac
    is_number "$cores" && is_number "$bytes" || return 1
    [ "$cores" -gt 0 ] && [ "$bytes" -gt 0 ] || return 1
    awk -v cores="$cores" -v bytes="$bytes" 'BEGIN {
        jobs = int(bytes / 2147483648) - 1
        if (jobs < 2) jobs = 2
        print jobs < cores ? jobs : cores
    }'
}

# Rust selects instructions for its own host. Include its CPU name and enabled
# features in Cargo's fingerprint too: the word "native" alone never changes.
build_identity() {
    compiler=$(rustc -vV 2>/dev/null) || compiler=
    # Split large crates for parallel LLVM work too. A fixed count lets Cargo
    # reuse the same result when available RAM and the job count change.
    codegen_units=${CARGO_PROFILE_RELEASE_CODEGEN_UNITS:-8}
    mode=portable
    native_cpu=
    features=
    if [ "${RUSTFLAGS+x}${CARGO_ENCODED_RUSTFLAGS+x}${CARGO_BUILD_RUSTFLAGS+x}" ]; then
        mode=custom
    elif [ "$portable" = no ] && [ -n "$compiler" ]; then
        if [ "$system" = Darwin ] && { [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || :)" = 1 ] ||
            { [ "$machine" = arm64 ] && [ "${compiler#*x86_64-apple-darwin}" != "$compiler" ]; }; }; then
            warn 'Rosetta or Intel Rust on Apple Silicon. Using a portable build. Use an arm64 terminal and native Rust to tune for Apple Silicon.'
        elif features=$(rustc -Ctarget-cpu=native --print cfg 2>/dev/null) &&
            cpus=$(rustc --print target-cpus 2>/dev/null); then
            native_cpu=$(printf '%s\n' "$cpus" | awk '$1 == "native" {print; exit}')
            if [ -n "$native_cpu" ] && [ -n "$features" ]; then mode=native; fi
        fi
    fi
    identity=$(printf '%s\n' "$mode" "$compiler" "$native_cpu" "$features" "$codegen_units" --all-features \
        "${RUSTFLAGS:-}" "${CARGO_ENCODED_RUSTFLAGS:-}" \
        "${CARGO_BUILD_RUSTFLAGS:-}" | sum_of -)
    [ "${#identity}" -eq 64 ] || stop 'could not identify the compiler settings'
}

# Keep all Cargo settings local to this build, including when piped into sh.
compile_game() (
    if [ "$mode" = native ]; then
        export CARGO_BUILD_RUSTFLAGS="-Ctarget-cpu=native -Cmetadata=af$identity"
    fi
    if [ -z "${CARGO_BUILD_JOBS:-}" ] && jobs=$(build_jobs); then
        export CARGO_BUILD_JOBS="$jobs"
    fi
    export CARGO_PROFILE_RELEASE_CODEGEN_UNITS="$codegen_units"
    say "Release build: CPU $mode, compiler jobs ${CARGO_BUILD_JOBS:-automatic}, codegen units $codegen_units."
    export CARGO_TARGET_DIR="$checkout/target" CARGO_BUILD_BUILD_DIR="$checkout/target"
    exec cargo build --release -p aetherfall --all-features < /dev/null
)

build_game() {
    # A target build writes elsewhere and can leave an older host program here.
    [ -z "${CARGO_BUILD_TARGET:-}" ] ||
        stop 'unset CARGO_BUILD_TARGET to install for this computer. Use cargo build for a different target.'
    stamp=target/release/.install-sh
    program=target/release/aetherfall
    build_identity
    revision=$(clean_revision) || revision=
    [ -n "$compiler" ] || revision=
    if [ -n "$revision" ] && [ -x "$program" ] && [ -f "$stamp" ] &&
        [ "$(cat "$stamp" 2> /dev/null)" = "$revision $identity $(sum_of "$program")" ]; then
        say_done "The game is built already. CPU $mode."
        return
    fi
    say_room_for_the_build
    say 'Building the game. The first time takes long: it downloads and compiles the engine.'
    compile_game ||
        give_up $? 'the game did not build, see the message above. A full disk can cause this. For a CPU compatibility problem try sh install.sh --portable. If it asks for a newer Rust, install rustup from https://rustup.rs. Then run this again.'
    [ -x target/release/aetherfall ] ||
        stop 'the build ended without the program target/release/aetherfall. If you have set a build target for Cargo (build.target or CARGO_BUILD_TARGET), remove it and run this again.'
    if [ -n "$revision" ]; then
        printf '%s %s %s\n' "$revision" "$identity" "$(sum_of "$program")" > "$stamp"
    else
        rm -f -- "${stamp:?}"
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

# A city that was unpacked by hand can have read-only folders, and nothing in those can be deleted.
# The files stay as they are: one may have a second name elsewhere, which shares its permissions.
remove_folder() {
    find "$1" -type d ! -perm -700 -exec chmod u+rwx {} \; && rm -rf -- "${1:?}" ||
        give_up $? "$1 could not be deleted completely. ${red}Delete$plain it by hand."
    say "${red}Deleted$plain $1."
}

# A plain name keeps the list of names safe to split at spaces.
name_if_own_file() {
    if is_plain_name "${1##*/}" && is_real_file "$1"; then
        echo "${1##*/}"
    fi
}

# The city archives in the downloads folder, of this version and of others, whole or unfinished,
# and the listed pieces.
own_downloads() {
    for file in "$downloads"/aetherfall-city-*.zip "$downloads"/aetherfall-city-*.zip.part; do
        name_if_own_file "$file"
    done
    for piece in $(printf '%s\n' "$pieces" | awk '{ print $1 }'); do
        name_if_own_file "$downloads/$piece"
        name_if_own_file "$downloads/$piece.part"
    done
}

delete_downloads_if_asked() {
    names=$(own_downloads)
    [ -n "$names" ] || return 0
    total=0
    say "Downloaded files in $strong$downloads$plain:"
    for name in $names; do
        total=$((total + $(size_of "$downloads/$name")))
        echo "  ${red}-$plain $name"
    done
    ask_to_delete "${red}Delete$plain these downloaded city files ($yellow$(human_size $((total / 1024)))$plain)? The installed city does not need them." || return 0
    for name in $names; do
        if is_real_file "$downloads/$name"; then
            rm -f -- "${downloads:?}/${name:?}"
            say "${red}Deleted$plain $downloads/$name."
        fi
    done
}

offer_downloads() {
    is_real_folder "$downloads" || return 0
    # Another run may be writing one of these files.
    if ! try_lock; then
        warn "The downloaded files are left: another installation may be running. If none is, ${red}delete$plain the folder $lock."
        return 0
    fi
    delete_downloads_if_asked
    release_lock
}

# The city of another version: a folder of the kind that the script installs, never a link and
# never the city in use.
is_other_city() {
    is_real_folder "$1" && is_real_folder "$1/city" && is_real_folder "$1/gardens" || return 1
    is_plain_name "${1##*/}" || return 1
    [ "${1##*/}" != "$release" ] || return 1
    # -ef finds the city in use under any name, also behind a link. 0 is the same folder and 1
    # another one; anything else means that this shell cannot tell, so the folder stays.
    compared=0
    [ "$1" -ef "$target" ] || compared=$?
    [ "$compared" -eq 1 ]
}

offer_other_cities() {
    for folder in "$data"/release-*; do
        is_other_city "$folder" || continue
        ask_to_delete "${red}Delete$plain another city version, $strong${folder##*/}$plain ($yellow$(human_size "$(folder_kb "$folder")")$plain)? Another copy of the game may still need it." || continue
        is_other_city "$folder" || continue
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
    ask_to_delete "${red}Delete$plain what the build left in ${strong}target/release$plain ($yellow$(human_size "$(folder_kb $leftovers)")$plain)? The game keeps working, but the next update compiles everything again." || return 0
    for leftover in $leftovers; do
        if is_real_folder "$leftover"; then
            remove_folder "$checkout/$leftover"
        fi
    done
}

offer_clean_up() {
    [ "$terminal" = yes ] || return 0
    offer_downloads
    offer_other_cities
    offer_build_leftovers
}

# ---- The menu of applications and the desktop ----

# A text in a .desktop file, where \ begins an escape.
desktop_text() {
    printf '%s' "$1" | sed 's/\\/\\\\/g'
}

# One word of a command in a .desktop file: in quotes, and there % begins a code.
desktop_word() {
    desktop_text "\"$(printf '%s' "$1" | sed 's/["`$\\]/\\&/g; s/%/%%/g')\""
}

game_entry() {
    cat << EOF
[Desktop Entry]
Type=Application
Name=Aetherfall
Exec=sh $(desktop_word "$checkout/aether.sh")
Icon=$(desktop_text "$checkout/assets/icon/aetherfall-256.png")
StartupWMClass=aetherfall
Categories=Game;StrategyGame;
EOF
}

# A taskbar on Wayland also takes the icon from here: it looks for a file named like the window.
add_to_the_app_menu() {
    menu=${data%/*}/applications
    if mkdir -p "$menu" && game_entry > "$menu/aetherfall.desktop"; then
        say_done 'Aetherfall is in the menu of applications.'
    else
        warn "$menu/aetherfall.desktop could not be written, so the taskbar may show the game without its icon."
    fi
}

desktop_folder() {
    xdg-user-dir DESKTOP 2> /dev/null || printf '%s\n' "$HOME/Desktop"
}

put_on_the_desktop() {
    desktop=$(desktop_folder)
    # A computer without a desktop has no such folder, or names the home folder instead.
    [ -d "$desktop" ] && [ "${desktop%/}" != "${HOME%/}" ] || return 0
    shortcut=$desktop/aetherfall.desktop
    if [ -L "$shortcut" ]; then
        warn "$shortcut is a link, so it is left as it is."
        return 0
    fi
    if ! game_entry > "$shortcut" || ! chmod u+x "$shortcut"; then
        warn "$shortcut could not be made ready to start. The menu of applications starts the game too."
        return 0
    fi
    say_done 'Aetherfall is on the desktop.'
    # GNOME starts a shortcut only once it is marked as trusted.
    if command -v gio > /dev/null && ! gio set "$shortcut" metadata::trusted true 2> /dev/null; then
        say 'If a click on it does nothing, right-click it and choose Allow Launching.'
    fi
}

add_entries_of_the_game() {
    [ "$system" = Linux ] || return 0
    add_to_the_app_menu
    put_on_the_desktop
}

# ---- Starting ----

quoted() {
    printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"
}

offer_to_start() {
    say_done 'Aetherfall is ready. To start it later:'
    printf '  %ssh %s%s\n' "$command" "$(quoted "$checkout/aether.sh")" "$plain"
    ask 'Start the game now?' || return 0
    sh ./aether.sh < /dev/null ||
        give_up $? 'the game stopped with an error, see its messages above.'
}

install_in_checkout() {
    # Compared before the folder changes: a relative --into is meant from where the run started.
    if [ -n "$into" ] && ! [ "$into" -ef "$checkout" ]; then
        warn "--into counts only outside a copy of the game. Using $checkout."
    fi
    cd "$checkout"
    find_city_folder
    read_list
    install_city
    require_the_same_city
    build_game
    require_the_same_city
    add_entries_of_the_game
    offer_clean_up
    offer_to_start
}

main() {
    set -eu
    unset CDPATH
    choose_colours
    temporary=
    lock_held=
    changing_lock=
    before_reader=
    terminal_settings=
    trap finish EXIT
    trap 'interrupted 129' HUP
    trap 'interrupted 130' INT
    trap 'interrupted 131' QUIT
    trap 'interrupted 143' TERM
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
