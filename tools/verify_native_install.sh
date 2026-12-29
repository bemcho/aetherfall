#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# Linux integration probe. Build the installer release, check a repeat install,
# replay the same golden logs with the native compiler flags and launch Home.
set -euo pipefail
tree=${PWQ_TREE:?use pwq test -- --native-install}
out=${PWQ_OUT:?use pwq test -- --native-install}/native-install
cd "$tree"
. "$tree/tools/walk_flags.sh"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo} RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}
export CARGO_NET_OFFLINE=true RUSTUP_AUTO_INSTALL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS CARGO_BUILD_TARGET
unset CARGO_PROFILE_RELEASE_CODEGEN_UNITS
mkdir -- "$out"
export XDG_DATA_HOME="$out/data"
mkdir -p "$out/home" "$XDG_DATA_HOME/aetherfall"
target=$(HOME="$out/home" sh tools/install_city.sh --target)
release=${AETHERFALL_CITY_DIR%/city}
if [[ ! -x $walk || ! -d $release/city || $target != "$XDG_DATA_HOME/aetherfall/${release##*/}" ]]; then
    echo 'The queue walker and the matching installed city are required.' >&2
    exit 1
fi
# Only the installed release is shared. The installer checks it before building.
ln -s -- "$release" "$target"
trap 'unlink "$target"' EXIT
for pass in first repeat; do
    # The walker resolves its X11 helpers and Python from the account home.
    # Isolate installer downloads here and let the walker create its own XDG roots.
    HOME="$out/home" setsid -w sh install.sh </dev/null | tee "$out/$pass.log"
done
grep -Eq 'Release build: CPU native,|built already[.] CPU native[.]' "$out/first.log"
grep -Fq 'built already. CPU native.' "$out/repeat.log"
read -r revision identity digest <target/release/.install-sh
[[ $revision == "$(git rev-parse HEAD)" && $identity =~ ^[0-9a-f]{64}$ ]]
printf '%s  target/release/aetherfall\n' "$digest" | sha256sum --check
cp target/release/.install-sh "$out/stamp.txt"
CARGO_PROFILE_RELEASE_CODEGEN_UNITS=8 CARGO_BUILD_RUSTFLAGS="-Ctarget-cpu=native -Cmetadata=af$identity" \
    cargo test --release -p af_sim -p af_home --test golden -- --format=pretty

export NO_COLOR=1 RUST_LOG=warn,aetherfall=info,gt_playtest=info
ROADSIDE_WALK_OUT="$out/walk" "$walk" -t native-install -c "$tree" \
    -b target/release/aetherfall -S 1280x720 -T 300 -r 'Home shown after' \
    -i 'sleep:2 shot:home' -- "${walk_still_flags[@]}"
log="$out/walk/game.log"
grep -F 'Startup hardware:' "$log"
grep -F 'Startup graphics:' "$log"
grep -F 'Home shown after' "$log"
test -s "$out/walk/native-install-home.png"
if grep -E '(^|[[:space:]])ERROR[[:space:]]|panicked at' "$log"; then exit 1; fi
