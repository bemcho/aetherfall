"""Run install.sh against a small city, a server on this computer and a private HOME.

The script runs in a copy of a small checkout. Its PATH holds only fakes and a few plain tools, so
nothing reaches the network, the real HOME or the computer's packages. A terminal is a pty.
"""

import hashlib
import http.server
import os
from pathlib import Path
import pty
import re
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import termios
import threading
import time
import tomllib
import unittest

from test_install_city import CITY_SOURCE, FILES, ROOT, write_archive

SCRIPT = ROOT / "install.sh"
ARCHIVE_LIST = ROOT / "tools/city_archive.txt"
BUSYBOX = shutil.which("busybox")
BASH = shutil.which("bash")

RELEASE = "release-test-r9"
ARCHIVE = "aetherfall-city-r9.zip"
PLAIN_TOOLS = ("sh", "awk", "sed", "cat", "rm", "mkdir", "mv", "cp", "chmod", "mktemp", "dirname",
               "wc", "du", "sort", "tr", "head", "sha256sum", "sleep", "rmdir", "find")

ARCHIVE_QUESTION = "Delete these downloaded city files"
OTHER_CITY_QUESTION = "Delete another city version"
LEFTOVER_QUESTION = "Delete what the build left"
CLEAN_UP_QUESTIONS = (ARCHIVE_QUESTION, OTHER_CITY_QUESTION, LEFTOVER_QUESTION)
ESCAPE = "\x1b["
PLAIN, RED = f"{ESCAPE}0m", f"{ESCAPE}1;31m"
COLOURS = tuple(f"{ESCAPE}{code}m" for code in ("1", "1;31", "1;32", "33", "36", "1;36"))
PROMPT = re.compile(r"[^\r\n]*(\[y/N\]|\./aetherfall:) ")

# Makes the pty the program's controlling terminal, and lets signals end it as in a real shell.
LAUNCH = """
import os, signal, sys
signal.signal(signal.SIGINT, signal.SIG_DFL)
signal.signal(signal.SIGHUP, signal.SIG_DFL)
signal.signal(signal.SIGQUIT, signal.SIG_DFL)
if os.environ.get("IGNORE_TERM"):
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
if sys.argv[1]:
    os.open(sys.argv[1], os.O_RDWR)
os.execvp(sys.argv[2], sys.argv[2:])
"""

# Keep the session leader alive. Otherwise its exit sends HUP to a reader
# left on the terminal, hiding the leak. Every reader inherits the pipe.
CHECK_READER = """
import os, select, signal, subprocess, sys
reader, writer = os.pipe()
child = subprocess.Popen(sys.argv[1:], pass_fds=(writer,))
os.close(writer)
signal.signal(signal.SIGINT, signal.SIG_IGN)
code = child.wait()
if not select.select([reader], [], [], 2)[0]:
    sys.exit("A reader still holds the terminal after the installer exited")
sys.exit(code)
"""

FAKES = {
    "uname": """case $1 in -m) echo "${FAKE_MACHINE:-x86_64}" ;; *) echo "${FAKE_SYSTEM:-Linux}" ;; esac""",
    "nproc": 'echo "${FAKE_CORES:-12}"',
    "sysctl": """case "$*" in
    *hw.logicalcpu*) echo "${FAKE_CORES:-12}" ;;
    *hw.memsize*) echo "${FAKE_RAM:-17179869184}" ;;
    *sysctl.proc_translated*) echo "${FAKE_ROSETTA:-0}" ;;
    *) exit 1 ;;
esac""",
    "rustc": """case "$*" in
    *-vV*) echo "rustc ${FAKE_RUSTC:-1.100.0}"; echo "host: ${FAKE_HOST:-x86_64-unknown-linux-gnu}" ;;
    *target-cpus*) echo "    native - Select the CPU of the current host (currently ${FAKE_CPU:-skylake})." ;;
    *target-cpu=native*) [ -z "${FAKE_NO_NATIVE:-}" ] || exit 1
        echo 'target_arch="x86_64"'; echo "target_feature=${FAKE_FEATURE:-avx2}" ;;
    *) exit 1 ;;
esac""",
    "cc": "exit 0",
    "git": """case $1 in
    status) printf '%s' "${FAKE_CHANGES:-}" ;;
    rev-parse) cat "$SCRATCH/revision" ;;
    clone) cp -R "$TEMPLATE" "$3" ;;
esac""",
    "cargo": """echo "compiler ${CARGO_BUILD_RUSTFLAGS:-}|${RUSTFLAGS:-}|${CARGO_ENCODED_RUSTFLAGS:-}|${CARGO_BUILD_JOBS:-}" >> "$CALLS"
echo "codegen ${CARGO_PROFILE_RELEASE_CODEGEN_UNITS:-}" >> "$CALLS"
[ -z "${FAKE_BUILD_STATUS:-}" ] || exit "$FAKE_BUILD_STATUS"
[ "${FAKE_PULL_DURING:-}" != build ] ||
    cp "$SCRATCH/pulled city.rs" "$TEMPLATE/crates/aetherfall/src/home/art/city.rs"
[ -z "${FAKE_NO_PROGRAM:-}" ] || exit 0
mkdir -p "$CARGO_TARGET_DIR/release/deps" "$CARGO_TARGET_DIR/release/build" \\
    "$CARGO_TARGET_DIR/release/incremental" "$CARGO_TARGET_DIR/release/.fingerprint"
echo object > "$CARGO_TARGET_DIR/release/deps/engine.o"
program="$CARGO_TARGET_DIR/release/aetherfall"
printf '#!/bin/sh\\necho "game in $(pwd) with $BEVY_ASSET_ROOT" >> "$CALLS"\\n' > "$program"
chmod +x "$program\"""",
    "pkg-config": """case " ${FAKE_MISSING_LIBRARIES:-} " in *" $2 "*) exit 1 ;; esac""",
    "apt-get": "exit 0",
    "sudo": 'exec "$@"',
    "xcode-select": """[ "$1" != -p ] || exit "${FAKE_XCODE_STATUS:-0}\"""",
    "df": """[ -n "${FAKE_FREE_KB:-}" ] || exec "$REAL_DF" "$@"
printf 'Filesystem 1024-blocks Used Available Capacity Mounted on\\n'
printf 'a disk 9000000 0 %s 1%% /mnt/a disk\\n' "$FAKE_FREE_KB\"""",
    "unzip": """if [ -n "${FAKE_UNPACK_SIGNAL:-}" ] && [ "$1" = -q ]; then
    echo half > "$4/half unpacked"
    kill -"$FAKE_UNPACK_SIGNAL" 0
    sleep 5
    exit 1
fi
"$REAL_UNZIP" "$@" || exit
if [ -n "${FAKE_CITY_APPEARS:-}" ] && [ "$1" = -q ]; then
    mkdir -p "$FAKE_CITY_APPEARS"
fi
if [ "${FAKE_PULL_DURING:-}" = unpacking ] && [ "$1" = -q ]; then
    cp "$SCRATCH/pulled city.rs" "$TEMPLATE/crates/aetherfall/src/home/art/city.rs"
fi""",
    "stty": """[ -z "${FAKE_STTY_STATUS:-}" ] || exit "$FAKE_STTY_STATUS"
"$REAL_STTY" "$@" || exit
if [ -n "${FAKE_SIGNAL_AT_STTY:-}" ] && [ "$1" = -icanon ]; then
    kill -"$FAKE_SIGNAL_AT_STTY" 0
    sleep 5
fi""",
    "curl": """case "$*" in
    *https://sh.rustup.rs*)
        while [ "$1" != -o ]; do shift; done
        printf '%s\\n' 'mkdir -p "$HOME/.cargo/bin"' 'cp "$SCRATCH/cargo" "$HOME/.cargo/bin/cargo"' \\
            'echo "PATH=\\"$HOME/.cargo/bin:\\$PATH\\"" > "$HOME/.cargo/env"' \\
            'echo "rustup-init $*" >> "$CALLS"' > "$2" ;;
    *' http://127.0.0.1:'[0123456789]*/*)
        case "$*" in
            *@*) ;;
            *)
                [ -z "${FAKE_CURL_STATUS:-}" ] || { printf 200; exit "$FAKE_CURL_STATUS"; }
                exec "$REAL_CURL" "$@" ;;
        esac
        echo "refused: $*" >> "$CALLS"
        exit 7 ;;
    *)
        echo "refused: $*" >> "$CALLS"
        printf 404
        exit 22 ;;
esac""",
}


class CityServer(http.server.ThreadingHTTPServer):
    """Serves the release's files, with or without resume, and can break off a download."""

    daemon_threads = True

    def __init__(self):
        super().__init__(("127.0.0.1", 0), CityRequest)
        self.files = {}
        self.requests = []
        self.resumes = True
        self.cut_next = False
        self.stall_next = False
        self.stalled = threading.Event()
        self.released = threading.Event()

    @property
    def address(self):
        return f"http://127.0.0.1:{self.server_address[1]}/release"

    def handle_error(self, request, client_address):
        pass  # A client that was stopped in the middle is expected.


class CityRequest(http.server.BaseHTTPRequestHandler):
    def log_message(self, *arguments):
        pass

    def do_GET(self):
        server = self.server
        name = self.path.rsplit("/", 1)[1]
        asked = self.headers.get("Range")
        server.requests.append((name, asked))
        if name not in server.files:
            self.send_error(404)
            return
        data = server.files[name]
        start = int(asked[6:-1]) if asked and server.resumes else 0
        self.send_response(206 if start else 200)
        if start:
            self.send_header("Content-Range", f"bytes {start}-{len(data) - 1}/{len(data)}")
        self.send_header("Content-Length", str(len(data) - start))
        self.end_headers()
        body = data[start:]
        if server.cut_next or server.stall_next:
            body = body[:len(body) // 2]
        self.wfile.write(body)
        self.wfile.flush()
        server.cut_next = False
        if server.stall_next:
            server.stall_next = False
            server.stalled.set()
            server.released.wait(20)


class Run:
    def __init__(self, code, output, terminal_reads_lines=None):
        self.code = code
        self.output = output
        self.terminal_reads_lines = terminal_reads_lines


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def tree(root):
    """Every file and link below root with its content, so that two moments can be compared."""
    found = {}
    for path in sorted(root.rglob("*")) if root.is_dir() else [root]:
        if path.is_symlink():
            found[str(path)] = f"link to {os.readlink(path)}"
        elif path.is_file():
            found[str(path)] = path.read_bytes()
        else:
            found[str(path)] = "folder"
    return found


class Installation(unittest.TestCase):
    """The scratch computer that every case installs on."""

    shell = ("sh",)

    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="install test ")
        self.addCleanup(self.remove_scratch, scratch)
        self.scratch = Path(scratch.name)
        self.home = self.scratch / "a home"
        self.data = self.home / ".local/share/aetherfall"
        self.city = self.data / RELEASE
        self.download = self.data / "downloads" / ARCHIVE
        self.calls = self.scratch / "calls"
        self.programs = self.scratch / "programs"
        for folder in (self.home / "Downloads", self.programs, self.scratch / "tmp",
                       self.scratch / "elsewhere"):
            folder.mkdir(parents=True)
        self.calls.touch()
        (self.scratch / "revision").write_text("revision-1\n")
        self.make_programs()
        self.archive = self.make_archive()
        self.checkout = self.make_checkout(self.scratch / "the game")
        self.server = CityServer()
        # A short poll, or each case would wait half a second for its server to stop.
        threading.Thread(target=self.server.serve_forever, args=(0.02,), daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.addCleanup(self.server.released.set)
        self.server.files[ARCHIVE] = self.archive
        self.environment = {
            "PATH": str(self.programs), "HOME": str(self.home), "TMPDIR": str(self.scratch / "tmp"),
            "SCRATCH": str(self.scratch), "CALLS": str(self.calls), "TEMPLATE": str(self.checkout),
            "REAL_CURL": shutil.which("curl"), "REAL_UNZIP": shutil.which("unzip"),
            "REAL_DF": shutil.which("df"), "REAL_STTY": shutil.which("stty"),
            "AETHERFALL_CITY_URL": self.server.address,
        }
        self.network_refusals_expected = False
        self.addCleanup(self.assert_nothing_tried_the_network)

    def remove_scratch(self, scratch):
        subprocess.run(["chmod", "-R", "u+rwX", scratch.name], check=True)
        scratch.cleanup()

    def assert_nothing_tried_the_network(self):
        if not self.network_refusals_expected:
            self.assertEqual(self.called("refused:"), [])

    @property
    def menu_entry(self):
        return self.data.parent / "applications/aetherfall.desktop"

    def make_programs(self):
        for name in PLAIN_TOOLS:
            (self.programs / name).symlink_to(shutil.which(name))
        for name, body in FAKES.items():
            program = self.programs / name
            program.write_text(f'#!/bin/sh\necho "{name} $*" >> "$CALLS"\n{body}\n')
            program.chmod(0o755)
        shutil.copy(self.programs / "cargo", self.scratch / "cargo")

    def add_program(self, name, *lines):
        program = self.programs / name
        program.write_text("\n".join(("#!/bin/sh", *lines, "")))
        program.chmod(0o755)

    def make_archive(self):
        path = self.scratch / "made.zip"
        write_archive(path, release=RELEASE)
        return path.read_bytes()

    def make_checkout(self, checkout):
        (checkout / "tools").mkdir(parents=True)
        (checkout / "crates/aetherfall/src/home/art").mkdir(parents=True)
        shutil.copy(SCRIPT, checkout / "install.sh")
        shutil.copy(ROOT / "aether.sh", checkout / "aether.sh")
        shutil.copy(ROOT / "tools/install_city.sh", checkout / "tools/install_city.sh")
        (checkout / "crates/aetherfall/Cargo.toml").write_text("[package]\n")
        (checkout / "crates/aetherfall/src/home/art/city.rs").write_text(
            f'    folder_in_data: "{RELEASE}/city",\n')
        self.write_list(checkout, [(ARCHIVE, self.archive)])
        return checkout

    def write_list(self, checkout, files):
        lines = ["# a small city", "unpacked-bytes 4000", "margin-bytes 1000"]
        lines += [f"{name} {len(data)} {sha256(data)}" for name, data in files]
        (checkout / "tools/city_archive.txt").write_text("\n".join(lines) + "\n")

    def release_in_pieces(self):
        half = len(self.archive) // 2
        pieces = {f"{ARCHIVE}-1of2": self.archive[:half], f"{ARCHIVE}-2of2": self.archive[half:]}
        self.write_list(self.checkout, [(ARCHIVE, self.archive), *pieces.items()])
        self.server.files = dict(pieces)
        return pieces

    # ---- running ----

    def command(self, options, script):
        script = script or self.checkout / "install.sh"
        return [*self.shell, str(script), *options]

    def start(self, command, terminal_name, **streams):
        self.assertTrue(self.environment["HOME"].startswith(str(self.scratch)), "not a private HOME")
        return subprocess.Popen([sys.executable, "-I", "-c", LAUNCH, terminal_name, *command],
                                env=self.environment, start_new_session=True, **streams)

    def install(self, *options, answers=None, script=None, piped=False, cwd=None, typed_ahead=""):
        """Runs with a terminal. A question is answered with Enter unless answers names it.

        typed_ahead is in the terminal before the script asks anything."""
        command = self.command(options, script)
        if piped:
            command = [*self.shell, "-s", "--", *options]
        master, slave = pty.openpty()
        try:
            os.write(master, typed_ahead.encode())
            process = self.start(command, os.ttyname(slave), cwd=cwd or self.scratch / "elsewhere",
                                 stdin=subprocess.PIPE if piped else subprocess.DEVNULL,
                                 stdout=slave, stderr=slave)
            if piped:
                process.stdin.write(SCRIPT.read_bytes())
                process.stdin.close()
            output = self.converse(process, master, answers or {})
            reads_lines = bool(termios.tcgetattr(slave)[3] & termios.ICANON)
            return Run(process.wait(), output, reads_lines)
        finally:
            os.close(master)
            os.close(slave)

    def converse(self, process, master, answers):
        output, answered, deadline = "", 0, time.monotonic() + 60
        while True:
            self.assertLess(time.monotonic(), deadline, f"no end:\n{output}")
            if select.select([master], [], [], 0.02)[0]:
                output += os.read(master, 4096).decode(errors="replace")
            elif process.poll() is not None:
                return output
            prompt = PROMPT.search(output, answered)
            if prompt:
                answered = prompt.end()
                reply = next((reply for key, reply in answers.items() if key in prompt[0]), "")
                if isinstance(reply, signal.Signals):
                    process.send_signal(reply)
                else:
                    os.write(master, reply if isinstance(reply, bytes) else f"{reply}\n".encode())

    def install_without_terminal(self, *options, script=None, cwd=None):
        process = self.start(self.command(options, script), "", cwd=cwd or self.scratch / "elsewhere",
                             stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT)
        output = process.communicate(timeout=60)[0].decode()
        return Run(process.returncode, output)

    # ---- looking ----

    def called(self, start):
        return [line for line in self.calls.read_text().splitlines() if line.startswith(start)]

    def builds(self):
        return self.called("cargo build")

    def assert_done(self, run):
        self.assertEqual(run.code, 0, run.output)

    def assert_stopped(self, run, message):
        self.assertEqual(run.code, 1, run.output)
        self.assertIn(message, run.output)

    def assert_city_installed(self):
        for part, files in FILES.items():
            for name, content in files.items():
                self.assertEqual((self.city / part / name).read_bytes(), content)


class InstallCases:
    """Cases that run under every shell. They fake no program that busybox has built in."""

    def test_native_cpu_and_toolchain_changes_must_rebuild_even_at_one_revision(self):
        for change in ({}, {"FAKE_CPU": "zen4"}, {"FAKE_FEATURE": "fma"},
                       {"FAKE_RUSTC": "1.101.0"}):
            self.environment.update(change)
            self.assert_done(self.install())
            self.assert_done(self.install())
        builds = self.called("compiler ")
        self.assertEqual(len(builds), 4, builds)
        self.assertTrue(all("target-cpu=native" in line for line in builds))
        # Cargo itself must see the difference if a checkout moves to a new CPU.
        self.assertEqual(len({line.split("|")[0] for line in builds}), 4)

    def test_portable_and_native_do_not_reuse_each_others_program(self):
        self.assert_done(self.install())
        self.assert_done(self.install("--portable"))
        self.assert_done(self.install("--portable"))
        self.assert_done(self.install())
        self.assertEqual(["target-cpu=native" in row for row in self.called("compiler ")],
                         [True, False, True])

    def test_native_probe_failure_uses_portable_and_recovers(self):
        self.environment["FAKE_NO_NATIVE"] = "1"
        self.assert_done(self.install())
        del self.environment["FAKE_NO_NATIVE"]
        self.assert_done(self.install())
        self.assertEqual(["target-cpu=native" in row for row in self.called("compiler ")],
                         [False, True])

    def test_mac_uses_native_arm_and_limits_jobs_by_memory(self):
        self.environment.update(FAKE_SYSTEM="Darwin", FAKE_MACHINE="arm64", FAKE_CPU="apple-m4",
                                FAKE_HOST="aarch64-apple-darwin", FAKE_RAM=str(8 << 30))
        self.assert_done(self.install())
        first = self.called("compiler ")[0]
        self.assertIn("target-cpu=native", first)
        self.assertEqual(first.split("|")[-1], "3")
        # Available memory and core counts can change without invalidating the binary.
        self.environment.update(FAKE_RAM=str(128 << 30), FAKE_CORES="8")
        self.assert_done(self.install())
        self.assertEqual(len(self.builds()), 1)
        self.environment["FAKE_CHANGES"] = " M src/main.rs"
        self.assert_done(self.install())
        self.assertEqual(self.called("compiler ")[-1].split("|")[-1], "8")

    def test_build_uses_multiple_jobs_on_multicore_hosts_even_when_ram_is_tight(self):
        self.environment.update(FAKE_SYSTEM="Darwin", FAKE_HOST="aarch64-apple-darwin",
                                FAKE_MACHINE="arm64", FAKE_RAM=str(4 << 30),
                                FAKE_CHANGES=" M src/main.rs")
        for cores, jobs in [(8, 2), (2, 2), (1, 1)]:
            self.environment["FAKE_CORES"] = str(cores)
            run = self.install()
            self.assert_done(run)
            self.assertEqual(self.called("compiler ")[-1].split("|")[-1], str(jobs))
            self.assertIn(f"compiler jobs {jobs}", run.output)

    def test_linux_build_splits_large_crates_and_respects_both_cargo_overrides(self):
        self.environment.update(FAKE_CORES="2")
        run = self.install()
        self.assert_done(run)
        self.assertEqual(self.called("compiler ")[0].split("|")[-1], "2")
        self.assertIn("codegen units 8", run.output)
        self.environment.update(CARGO_BUILD_JOBS="1", CARGO_PROFILE_RELEASE_CODEGEN_UNITS="4")
        self.assert_done(self.install())
        self.assert_done(self.install())
        self.assertEqual(self.called("codegen "), ["codegen 8", "codegen 4"])
        self.assertEqual(self.called("compiler ")[-1].split("|")[-1], "1")
        self.assert_done(self.install("--portable"))
        self.assertEqual(self.called("codegen ")[-1], "codegen 4")

    def test_intel_mac_can_build_natively_and_rosetta_uses_a_portable_fallback(self):
        self.environment.update(FAKE_SYSTEM="Darwin", FAKE_MACHINE="x86_64",
                                FAKE_HOST="x86_64-apple-darwin")
        self.assert_done(self.install())
        self.environment["FAKE_ROSETTA"] = "1"
        run = self.install()
        self.assert_done(run)
        self.assertIn("Rosetta", run.output)
        self.assertEqual(["target-cpu=native" in row for row in self.called("compiler ")],
                         [True, False])

    def test_native_apple_silicon_terminal_with_intel_rust_skips_cpu_tuning(self):
        self.environment.update(FAKE_SYSTEM="Darwin", FAKE_MACHINE="arm64",
                                FAKE_HOST="x86_64-apple-darwin")
        run = self.install()
        self.assert_done(run)
        self.assertIn("Intel Rust on Apple Silicon", run.output)
        self.assertNotIn("target-cpu=native", self.called("compiler ")[0])
        self.environment.update(FAKE_HOST="aarch64-apple-darwin", FAKE_CPU="apple-m4")
        self.assert_done(self.install())
        self.assertIn("target-cpu=native", self.called("compiler ")[-1])

    def test_caller_flags_and_jobs_win_without_exposing_them_in_the_stamp(self):
        self.environment.update(RUSTFLAGS="-Clink-arg=custom-input", CARGO_BUILD_JOBS="2")
        self.assert_done(self.install())
        self.assertEqual(self.called("compiler "), ["compiler |-Clink-arg=custom-input||2"])
        self.environment["RUSTFLAGS"] = "-Ctarget-cpu=other"
        self.assert_done(self.install())
        self.assertEqual(len(self.builds()), 2)
        self.assertNotIn("target-cpu=other",
                         (self.checkout / "target/release/.install-sh").read_text())

    def test_explicit_cargo_target_cannot_reuse_an_old_host_executable(self):
        self.assert_done(self.install())
        self.environment.update(CARGO_BUILD_TARGET="aarch64-apple-darwin", FAKE_NO_PROGRAM="1")
        self.assert_stopped(self.install(), "CARGO_BUILD_TARGET")
        self.assertEqual(len(self.builds()), 1)

    def test_cargo_build_and_encoded_flags_override_automatic_tuning(self):
        self.environment.update(CARGO_BUILD_RUSTFLAGS="-Clink-arg=mine", CARGO_BUILD_JOBS="3")
        self.assert_done(self.install())
        del self.environment["CARGO_BUILD_RUSTFLAGS"]
        self.environment["CARGO_ENCODED_RUSTFLAGS"] = "-C\x1fopt-level=2"
        self.assert_done(self.install())
        self.assertEqual(self.called("compiler "), [
            "compiler -Clink-arg=mine|||3", "compiler ||-C\x1fopt-level=2|3",
        ])

    def test_replaced_program_and_legacy_stamp_cannot_bypass_the_build(self):
        self.assert_done(self.install())
        release = self.checkout / "target/release"
        (release / ".install-sh").write_text("revision-1\n")
        self.assert_done(self.install())
        (release / "aetherfall").write_text("a different executable")
        self.assert_done(self.install())
        self.assertEqual(len(self.builds()), 3)

    def test_an_old_build_without_game_features_is_not_reused(self):
        self.assert_done(self.install("--portable"))
        stamp = self.checkout / "target/release/.install-sh"
        revision, current, program = stamp.read_text().split()
        # The previous installer recorded the compiler and CPU but no feature set.
        inputs = ["portable", "rustc 1.100.0\nhost: x86_64-unknown-linux-gnu",
                  "", "", "8", "", "", ""]
        old = hashlib.sha256(("\n".join(inputs) + "\n").encode()).hexdigest()
        self.assertNotEqual(current, old)
        stamp.write_text(f"{revision} {old} {program}\n")
        self.assert_done(self.install("--portable"))
        self.assertEqual(len(self.builds()), 2)
        self.assertEqual(stamp.read_text().split()[1], current)

    def pull_a_newer_city_during(self, step):
        (self.scratch / "pulled city.rs").write_text('    folder_in_data: "release-test-r10/city",\n')
        self.environment["FAKE_PULL_DURING"] = step

    def test_a_pull_while_the_city_installs_stops_before_the_long_build(self):
        self.pull_a_newer_city_during("unpacking")
        run = self.install()
        self.assert_stopped(run, "release-test-r10")
        self.assertIn("Run this again", run.output)
        self.assertEqual(self.builds(), [])

    def test_a_pull_during_the_build_never_offers_a_game_without_its_city(self):
        self.pull_a_newer_city_during("build")
        run = self.install(answers={"Start the game now?": "y"})
        self.assert_stopped(run, "release-test-r10")
        self.assertNotIn("Aetherfall is ready", run.output)
        self.assertNotIn(OTHER_CITY_QUESTION, run.output)
        self.assertEqual(self.called("game in"), [])

    def test_portable_is_forwarded_to_a_fresh_clone(self):
        self.assert_done(self.install("--into", "fresh", "--portable", piped=True))
        self.assertNotIn("target-cpu", self.called("compiler ")[0])

    def test_a_fresh_install_downloads_checks_builds_and_says_how_to_start(self):
        run = self.install()
        self.assert_done(run)
        self.assert_city_installed()
        self.assertEqual(self.download.read_bytes(), self.archive)
        self.assertEqual(self.builds(), ["cargo build --release -p aetherfall --all-features"])
        self.assertIn(f"sh '{self.checkout}/aether.sh'", run.output)
        self.assertEqual(self.called("game"), [])

    def test_a_yes_to_the_start_runs_the_program_from_the_checkout_with_its_assets(self):
        self.assert_done(self.install(answers={"Start the game": "y"}))
        self.assertEqual(self.called("game"), [f"game in {self.checkout} with {self.checkout}"])
        self.assertEqual(len(self.builds()), 1)

    def test_a_second_run_downloads_nothing_and_builds_nothing(self):
        self.assert_done(self.install())
        run = self.install()
        self.assert_done(run)
        self.assertEqual(len(self.server.requests), 1)
        self.assertEqual(len(self.builds()), 1)
        self.assertIn("built already", run.output)
        self.assertIn("already installed", run.output)

    def test_a_new_revision_and_a_changed_checkout_are_built_again(self):
        self.assert_done(self.install())
        (self.scratch / "revision").write_text("revision-2\n")
        self.assert_done(self.install())
        self.environment["FAKE_CHANGES"] = " M src/main.rs"
        self.assert_done(self.install())
        self.assert_done(self.install())
        self.assertEqual(len(self.builds()), 4)

    def test_a_right_zip_in_downloads_is_used_and_survives_a_yes_to_everything(self):
        own = self.home / "Downloads" / ARCHIVE
        own.write_bytes(self.archive)
        self.assert_done(self.install(answers=dict.fromkeys(CLEAN_UP_QUESTIONS, "y")))
        self.assert_city_installed()
        self.assertEqual(self.server.requests, [])
        self.assertEqual(own.read_bytes(), self.archive)

    def test_a_wrong_zip_in_downloads_stays_and_the_right_one_is_downloaded(self):
        own = self.home / "Downloads" / ARCHIVE
        own.write_bytes(b"something else")
        run = self.install(answers=dict.fromkeys(CLEAN_UP_QUESTIONS, "y"))
        self.assert_done(run)
        self.assertIn("It stays there", run.output)
        self.assert_city_installed()
        self.assertEqual(own.read_bytes(), b"something else")

    def test_a_cut_download_goes_on_where_it_stopped(self):
        self.server.cut_next = True
        self.assert_stopped(self.install(), "run this again: it goes on where it stopped")
        part = Path(f"{self.download}.part")
        self.assertEqual(part.stat().st_size, len(self.archive) // 2)
        self.assert_done(self.install())
        self.assertEqual(self.server.requests[-1], (ARCHIVE, f"bytes={len(self.archive) // 2}-"))
        self.assert_city_installed()

    def test_a_server_without_resume_starts_again_and_the_file_is_whole(self):
        self.download.parent.mkdir(parents=True)
        Path(f"{self.download}.part").write_bytes(self.archive[:100])
        self.server.resumes = False
        run = self.install()
        self.assert_done(run)
        self.assertIn("so it starts again", run.output)
        self.assertEqual(self.download.read_bytes(), self.archive)

    def test_a_wrong_sum_removes_that_download_alone_and_says_to_run_again(self):
        self.server.files[ARCHIVE] = self.archive[:-1] + b"?"
        self.download.parent.mkdir(parents=True)
        neighbour = self.download.parent / "a neighbour"
        neighbour.write_bytes(b"kept")
        self.assert_stopped(self.install(), "Run this again to download it")
        self.assertEqual(sorted(self.download.parent.iterdir()), [neighbour])
        self.assertFalse(self.city.exists())
        self.assertEqual(self.builds(), [])

    def test_a_published_file_that_is_too_short_is_discarded_and_said_not_to_fit(self):
        self.server.files[ARCHIVE] = self.archive[:-10]
        self.assert_stopped(self.install(), "does not fit this version of the game")
        self.assertEqual(list(self.download.parent.iterdir()), [])
        self.server.files[ARCHIVE] = self.archive
        self.assert_done(self.install())
        self.assertEqual(self.server.requests[-1], (ARCHIVE, None))

    def test_a_linked_part_is_not_downloaded_into(self):
        save = self.home / "my save.ron"
        save.write_bytes(b"save")
        self.download.parent.mkdir(parents=True)
        Path(f"{self.download}.part").symlink_to(save)
        self.assert_stopped(self.install(), "is a link")
        self.assertEqual(save.read_bytes(), b"save")

    def test_a_linked_part_is_not_joined_into(self):
        self.release_in_pieces()
        save = self.home / "my save.ron"
        save.write_bytes(b"save")
        self.download.parent.mkdir(parents=True)
        Path(f"{self.download}.part").symlink_to(save)
        self.assert_stopped(self.install(), "is a link")
        self.assertEqual(save.read_bytes(), b"save")

    def test_a_yes_typed_before_the_start_question_does_not_start_the_game(self):
        run = self.install(typed_ahead="y\ny\n")
        self.assert_done(run)
        self.assertEqual(self.called("game"), [])
        self.assertTrue(run.terminal_reads_lines)

    def test_a_city_that_is_not_published_says_so_and_names_the_downloads_way(self):
        self.server.files = {}
        run = self.install()
        self.assert_stopped(run, "not published yet")
        self.assertIn("Downloads folder", run.output)

    def test_pieces_are_joined_into_the_archive(self):
        self.release_in_pieces()
        self.assert_done(self.install())
        self.assert_city_installed()
        self.assertEqual(self.download.read_bytes(), self.archive)

    def test_a_damaged_piece_is_removed_alone_and_only_it_is_fetched_again(self):
        pieces = self.release_in_pieces()
        first, second = pieces
        self.server.files[second] = b"?" * len(pieces[second])
        self.assert_stopped(self.install(), "Run this again to download it")
        self.assertEqual([entry.name for entry in self.download.parent.iterdir()], [first])
        self.server.files[second] = pieces[second]
        self.server.requests.clear()
        self.assert_done(self.install())
        self.assertEqual([name for name, _ in self.server.requests], [second])
        self.assert_city_installed()

    def test_without_a_terminal_it_installs_the_city_and_asks_deletes_and_starts_nothing(self):
        old = self.data / "release-old-r1"
        old.mkdir(parents=True)
        run = self.install_without_terminal()
        self.assert_done(run)
        self.assertIn("The city and the game are installed all the same, but tools only with --yes",
                      run.output)
        self.assertNotIn("[y/N]", run.output)
        self.assert_city_installed()
        self.assertTrue(old.is_dir())
        self.assertTrue(self.download.is_file())
        self.assertEqual(self.called("game"), [])

    def test_questions_work_when_the_script_itself_comes_through_a_pipe(self):
        run = self.install("--into", "from a pipe", piped=True, answers={"Start the game": "y"})
        self.assert_done(run)
        self.assertNotIn("--into counts only", run.output)
        clone = self.scratch / "elsewhere/from a pipe"
        self.assertEqual(self.called("game"), [f"game in {clone} with {clone}"])

    def test_outside_a_checkout_it_asks_where_and_takes_aetherfall_for_enter(self):
        run = self.install(piped=True)
        self.assert_done(run)
        self.assertIn("Where shall the game go?", run.output)
        self.assertEqual(self.called("git clone"), [
            "git clone https://github.com/bemcho/aetherfall.git ./aetherfall"])
        self.assertTrue((self.scratch / "elsewhere/aetherfall/target/release/aetherfall").is_file())

    def test_a_folder_typed_before_the_question_where_is_not_taken(self):
        self.assert_done(self.install(piped=True, typed_ahead="typed too early\n"))
        self.assertEqual(self.called("git clone"), [
            "git clone https://github.com/bemcho/aetherfall.git ./aetherfall"])

    def test_ctrl_c_at_the_folder_question_stops_before_cloning(self):
        # A single try can miss the signal arriving just as read begins.
        for _ in range(20):
            run = self.install(piped=True, answers={"Where shall the game go": b"\x03"})
            self.assertEqual(run.code, 130, run.output)
            self.assertTrue(run.terminal_reads_lines)
        self.assertEqual(self.called("git clone"), [])
        self.assertEqual(list((self.scratch / "tmp").iterdir()), [])

    def test_ctrl_d_at_the_folder_question_does_not_clone(self):
        run = self.install(piped=True, answers={"Where shall the game go": b"\x04"})
        self.assert_stopped(run, "no folder was named")
        self.assertEqual(self.called("git clone"), [])
        self.assertEqual(list((self.scratch / "tmp").iterdir()), [])

    def test_the_folder_question_keeps_spaces_and_backslashes(self):
        folder = r"my games\west"
        self.assert_done(self.install(piped=True, answers={"Where shall the game go": folder}))
        self.assertTrue((self.scratch / "elsewhere" / folder / "install.sh").is_file())
        self.assertEqual(list((self.scratch / "tmp").iterdir()), [])

    def test_a_copy_of_the_script_alone_clones_into_the_named_folder(self):
        alone = self.home / "Downloads/install.sh"
        shutil.copy(SCRIPT, alone)
        clone = self.scratch / "my games"
        self.assert_done(self.install("--into", str(clone), script=alone))
        self.assertTrue((clone / "target/release/aetherfall").is_file())

    def test_an_existing_checkout_at_that_place_is_used_and_not_cloned_or_changed(self):
        clone = self.scratch / "elsewhere/aetherfall"
        shutil.copytree(self.checkout, clone)
        mine = clone / "my notes"
        mine.write_bytes(b"mine")
        self.assert_done(self.install("--into", "aetherfall", piped=True))
        self.assertEqual(self.called("git clone"), [])
        self.assertEqual([call for call in self.called("git") if re.search("pull|reset|checkout", call)],
                         [])
        self.assertEqual(mine.read_bytes(), b"mine")

    def test_without_a_terminal_or_into_it_does_not_clone_and_says_so(self):
        alone = self.home / "install.sh"
        shutil.copy(SCRIPT, alone)
        self.environment["FAKE_MISSING_LIBRARIES"] = "alsa"
        self.assert_stopped(self.install_without_terminal("--yes", script=alone), "--into FOLDER")
        self.assertEqual(self.called("git"), [])
        self.assertEqual(self.called("apt-get"), [])


class InstallWithSh(InstallCases, Installation):
    pass


@unittest.skipUnless(BUSYBOX, "busybox is not on this computer")
class InstallWithBusyboxSh(InstallCases, Installation):
    shell = (BUSYBOX, "sh")

    def setUp(self):
        super().setUp()
        # Some ash builds choose their own applets before looking on PATH.
        script = self.checkout / "install.sh"
        script.write_text('uname() { "$SCRATCH/programs/uname" "$@"; }\n'
                          'sysctl() { "$SCRATCH/programs/sysctl" "$@"; }\n'
                          'nproc() { "$SCRATCH/programs/nproc" "$@"; }\n'
                          + script.read_text())


@unittest.skipUnless(BASH, "bash is not on this computer")
class InstallWithBashPosix(InstallCases, Installation):
    shell = (BASH, "--posix")


class WhatIsMissing(Installation):
    def missing_rust(self):
        (self.programs / "cargo").unlink()

    def test_missing_parts_are_listed_once_and_installed_by_the_shown_command_after_a_yes(self):
        self.environment["FAKE_MISSING_LIBRARIES"] = "alsa wayland-client"
        self.missing_rust()
        run = self.install(answers={"Run it now": "y", "Install Rust": "y"})
        self.assert_done(run)
        self.assertEqual(run.output.count("Missing on this computer:"), 1)
        self.assertLess(run.output.index("Rust, the programming language"),
                        run.output.index("sudo apt-get install"))
        self.assertIn("sudo apt-get install libasound2-dev libwayland-dev", run.output)
        self.assertEqual(self.called("sudo"), ["sudo apt-get install libasound2-dev libwayland-dev"])

    def test_a_no_to_the_packages_installs_nothing_and_changes_nothing(self):
        self.environment["FAKE_MISSING_LIBRARIES"] = "libudev"
        for reply in ("n", ""):
            self.assert_stopped(self.install(answers={"Run it now": reply}), "run that command yourself")
        self.assertEqual(self.called("sudo"), [])
        self.assertEqual(self.server.requests, [])
        self.assertFalse(self.data.exists())

    def test_without_a_terminal_packages_need_yes(self):
        self.environment["FAKE_MISSING_LIBRARIES"] = "alsa"
        self.assert_stopped(self.install_without_terminal(), "run that command yourself")
        self.assertEqual(self.called("sudo"), [])
        self.assert_done(self.install_without_terminal("--yes"))
        self.assertEqual(self.called("sudo"), ["sudo apt-get install -y libasound2-dev"])

    def test_a_missing_tool_is_named_and_another_linux_is_told_to_install_it_itself(self):
        (self.programs / "apt-get").unlink()
        (self.programs / "cc").unlink()
        run = self.install()
        self.assert_stopped(run, "with your package manager")
        self.assertIn("- a C compiler", run.output)

    def test_a_yes_typed_before_an_install_question_installs_nothing(self):
        self.environment["FAKE_MISSING_LIBRARIES"] = "alsa"
        self.assert_stopped(self.install(typed_ahead="y\ny\n"), "run that command yourself")
        self.assertEqual(self.called("sudo"), [])

    def test_missing_rust_is_installed_after_a_yes_and_found_in_the_same_run(self):
        self.missing_rust()
        self.assert_done(self.install(answers={"Install Rust": "y"}))
        self.assertEqual(self.called("rustup-init"), ["rustup-init -y"])
        self.assertEqual(len(self.builds()), 1)

    def test_missing_rust_is_not_installed_after_no_or_enter(self):
        self.missing_rust()
        for reply in ("n", ""):
            self.assert_stopped(self.install(answers={"Install Rust": reply}), "https://rustup.rs")
        self.assertEqual(self.called("curl"), [])
        self.assertFalse((self.home / ".cargo").exists())

    def test_without_a_terminal_rust_needs_yes(self):
        self.missing_rust()
        self.assert_stopped(self.install_without_terminal(), "https://rustup.rs")
        self.assert_done(self.install_without_terminal("--yes"))

    def test_apples_tools_open_their_own_window_after_a_yes_and_the_run_ends(self):
        self.environment |= {"FAKE_SYSTEM": "Darwin", "FAKE_MACHINE": "arm64", "FAKE_XCODE_STATUS": "2"}
        self.assert_stopped(self.install(), "xcode-select --install")
        self.assertNotIn("xcode-select --install", self.called("xcode-select"))
        run = self.install(answers={"Apple's window": "y"})
        self.assert_stopped(run, "When it is done, run this again")
        self.assertIn("xcode-select --install", self.called("xcode-select"))
        self.assertEqual(self.builds(), [])

    def test_a_mac_installs_into_application_support(self):
        self.environment |= {"FAKE_SYSTEM": "Darwin", "FAKE_MACHINE": "arm64"}
        run = self.install()
        self.assert_done(run)
        self.assertNotIn("Nobody has tried", run.output)
        self.assertTrue((self.home / "Library/Application Support/aetherfall" / RELEASE).is_dir())

    def test_untried_machines_are_named_and_it_goes_on(self):
        for system, machine, words in (("Darwin", "x86_64", "Intel Mac"),
                                       ("Linux", "aarch64", "Linux on aarch64")):
            self.environment |= {"FAKE_SYSTEM": system, "FAKE_MACHINE": machine}
            run = self.install()
            self.assert_done(run)
            self.assertIn(words, run.output)

    def test_windows_is_sent_to_the_windows_script(self):
        self.environment["FAKE_SYSTEM"] = "MINGW64_NT-10.0"
        self.assert_stopped(self.install(), "install.ps1")


class SafeStops(Installation):
    def test_a_disk_too_small_stops_before_anything_is_downloaded(self):
        self.environment["FAKE_FREE_KB"] = "3"
        self.assert_stopped(self.install(), "not enough free space")
        self.assertEqual(self.server.requests, [])
        self.assertEqual(list(self.data.iterdir()), [])

    def test_a_full_disk_during_the_download_is_called_that(self):
        self.environment["FAKE_CURL_STATUS"] = "23"
        run = self.install()
        self.assert_stopped(run, "the disk is probably full")
        self.assertNotIn("Check the connection", run.output)

    def test_a_city_that_cannot_be_told_and_unknown_free_space_say_what_to_do(self):
        self.environment["FAKE_FREE_KB"] = "?"
        self.assert_stopped(self.install(), "Check that the disk is ready and run this again")
        (self.checkout / "crates/aetherfall/src/home/art/city.rs").write_text("\n")
        self.assert_stopped(self.install(), "Get a fresh copy and run this again")

    def test_the_free_room_is_said_before_the_build(self):
        run = self.install()
        self.assertLess(run.output.index("A first build needs several GB"),
                        run.output.index("Building the game"))

    def test_a_failed_build_stops_although_an_older_program_is_there(self):
        self.assert_done(self.install())
        (self.scratch / "revision").write_text("revision-2\n")
        self.environment["FAKE_BUILD_STATUS"] = "101"
        run = self.install()
        self.assert_stopped(run, "A full disk can cause this")
        self.assertNotIn("Aetherfall is ready", run.output)

    def test_a_hang_up_that_ended_the_build_alone_keeps_its_code(self):
        self.environment["FAKE_BUILD_STATUS"] = "129"
        self.assertEqual(self.install().code, 129)

    def test_a_build_without_the_program_says_what_to_do(self):
        self.environment["FAKE_NO_PROGRAM"] = "yes"
        self.assert_stopped(self.install(), "remove it and run this again")

    def test_the_download_address_is_this_versions_release_over_https_only(self):
        del self.environment["AETHERFALL_CITY_URL"]
        self.network_refusals_expected = True
        self.assert_stopped(self.install(), "not published yet")
        [refused] = self.called("refused:")
        self.assertIn(f"https://github.com/bemcho/aetherfall/releases/download/city-r9/{ARCHIVE}",
                      refused)
        self.assertIn("--proto =https ", refused)
        self.assertIn("--fail --location", refused)

    def test_plain_http_is_allowed_for_this_computer_alone(self):
        self.network_refusals_expected = True
        for address in ("http://127.0.0.1:80@example.invalid", "http://127.0.0.1.example.invalid"):
            self.environment["AETHERFALL_CITY_URL"] = address
            self.install()
        self.assertEqual(len(self.called("refused:")), 2)
        for refused in self.called("refused:"):
            self.assertIn("--proto =https ", refused)

    def test_a_linked_downloads_folder_is_refused_so_that_nothing_behind_it_is_removed(self):
        own = self.home / "Downloads" / ARCHIVE
        own.write_bytes(b"the player's own file")
        self.data.mkdir(parents=True)
        self.download.parent.symlink_to(self.home / "Downloads")
        self.assert_stopped(self.install(), "is a link")
        self.assertEqual(own.read_bytes(), b"the player's own file")

    def start_and_stall_in_the_download(self):
        self.server.stall_next = True
        process = self.start(self.command((), None), "", stdin=subprocess.DEVNULL,
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        self.assertTrue(self.server.stalled.wait(30))
        return process

    def test_an_interrupted_download_keeps_the_signals_code_and_the_next_run_completes(self):
        for name, code in ((signal.SIGINT, 130), (signal.SIGHUP, 129)):
            self.server.stalled.clear()
            process = self.start_and_stall_in_the_download()
            os.killpg(process.pid, name)
            output = process.communicate(timeout=30)[0].decode()
            self.assertEqual(process.returncode, code, output)
            self.assertEqual([entry.name for entry in self.data.iterdir()], ["downloads"])
        self.assert_done(self.install())
        self.assert_city_installed()

    def test_a_second_run_during_a_download_is_refused_and_touches_nothing(self):
        first = self.start_and_stall_in_the_download()
        self.assert_stopped(self.install(), "cannot make the lock folder")
        self.assertEqual(len(self.server.requests), 1)
        self.server.released.set()
        output = first.communicate(timeout=30)[0].decode()
        self.assertEqual(first.returncode, 1, output)
        self.assertFalse((self.data / ".install-lock").exists())

    def test_a_lock_left_by_a_crash_is_named_with_when_to_delete_it(self):
        lock = self.data / ".install-lock"
        lock.mkdir(parents=True)
        run = self.install()
        self.assert_stopped(run, str(lock))
        self.assertIn("If none is, a crash or a power cut left that folder: delete it", run.output)
        self.assertIn(".install-city.", run.output)
        self.assertTrue(lock.is_dir())
        self.assertEqual(self.server.requests, [])

    def wrap_tool(self, name, body):
        wrapper = self.programs / name
        self.environment[f"REAL_{name.upper()}"] = str(wrapper.resolve())
        wrapper.unlink()
        wrapper.write_text("#!/bin/sh\n" + body)
        wrapper.chmod(0o755)

    def test_interrupting_mktemp_leaves_no_folder_answer_or_partial_city(self):
        self.wrap_tool("mktemp", r'''name=$("$REAL_MKTEMP" "$@") || exit
kill -INT 0
printf '%s\n' "$name"
''')
        for piped in (True, False):
            with self.subTest(piped=piped):
                run = self.install(piped=piped)
                self.assertEqual(run.code, 130, run.output)
                self.assertEqual(self.called("git clone"), [])
                if piped:
                    self.assertEqual(list((self.scratch / "tmp").iterdir()), [])
                else:
                    self.assertEqual(list(self.data.glob(".install*")), [])

        (self.programs / "cargo").unlink()
        run = self.install("--yes")
        self.assertEqual(run.code, 130, run.output)
        self.assertEqual(self.called("rustup-init"), [])
        self.assertEqual(list((self.scratch / "tmp").iterdir()), [])

    def interrupt_first_lock_removal(self, *, nonempty=False):
        lock = self.data / ".install-lock"
        self.environment["LOCK"] = str(lock)
        self.environment["NONEMPTY"] = "yes" if nonempty else "no"
        self.wrap_tool("rmdir", '''if [ "$1" = "$LOCK" ] && [ ! -e "$SCRATCH/first" ]; then
    : > "$SCRATCH/first"
    if [ "$NONEMPTY" = yes ]; then : > "$LOCK/keep"; fi
    kill -INT "$PPID"
    exit 130
fi
exec "$REAL_RMDIR" "$@"
''')
        return lock

    def test_interruption_before_rmdir_starts_releases_our_lock_on_exit(self):
        lock = self.interrupt_first_lock_removal()
        run = self.install()
        self.assertEqual(run.code, 130, run.output)
        self.assertTrue((self.scratch / "first").exists())
        self.assertFalse(lock.exists(), run.output)
        self.assertNotIn("by hand", run.output)
        self.assert_done(self.install())

    def interrupt_twice_during_release(self, *, nonempty):
        # A child interrupted before it removes the lock leaves cleanup to the
        # exit trap. Send a different signal just before cleanup masks signals.
        script = self.checkout / "install.sh"
        source = script.read_text()
        mask = "    trap '' HUP INT QUIT TERM\n"
        self.assertEqual(source.count(mask), 1)
        script.write_text(source.replace(mask, '    kill -TERM "$$"\n' + mask))
        lock = self.interrupt_first_lock_removal(nonempty=nonempty)
        run = self.install()
        self.assertTrue((self.scratch / "first").exists(), run.output)
        self.assertTrue(run.terminal_reads_lines)
        return lock, run

    def test_a_second_signal_on_exit_cannot_strand_our_lock(self):
        lock, run = self.interrupt_twice_during_release(nonempty=False)
        self.assertFalse(lock.exists(), run.output)
        self.assertNotIn("by hand", run.output)
        self.assertEqual(run.code, 130, run.output)

    def test_a_second_signal_cannot_hide_a_lock_that_really_needs_attention(self):
        lock, run = self.interrupt_twice_during_release(nonempty=True)
        self.assertTrue((lock / "keep").exists(), run.output)
        self.assertEqual(run.output.count(f"Delete the folder {lock} by hand."), 1, run.output)
        self.assertEqual(run.code, 130, run.output)

    def test_interrupt_during_release_leaves_the_next_installers_lock_alone(self):
        self.wrap_tool("rmdir", '''"$REAL_RMDIR" "$@" || exit
if [ "$1" = "$LOCK" ] && [ ! -e "$SCRATCH/next" ]; then
    mkdir "$LOCK" || exit
    : > "$SCRATCH/next"
    kill -INT "$PPID"
fi
''')
        lock = self.data / ".install-lock"
        self.environment["LOCK"] = str(lock)
        run = self.install()
        self.assertEqual(run.code, 130, run.output)
        self.assertTrue((self.scratch / "next").exists())
        self.assertTrue(lock.is_dir(), run.output)

    def test_interrupting_mkdir_releases_only_a_lock_this_run_created(self):
        lock = self.data / ".install-lock"
        self.wrap_tool("mkdir", '''"$REAL_MKDIR" "$@"
code=$?
case "$1" in */.install-lock) kill -INT "${SIGNAL_GROUP:-$PPID}" ;; esac
exit "$code"
''')
        local = self.home / "Downloads" / ARCHIVE
        local.write_bytes(self.archive)
        for script in ("install.sh", "tools/install_city.sh"):
            for group, already_taken in ((False, False), (False, True), (True, False), (True, True)):
                with self.subTest(script=script, group=group, already_taken=already_taken):
                    self.environment["SIGNAL_GROUP"] = "0" if group else ""
                    if already_taken:
                        lock.mkdir(exist_ok=True)
                    run = self.install(script=self.checkout / script)
                    self.assertEqual(run.code, 130, run.output)
                    self.assertEqual(lock.is_dir(), already_taken)
                    self.assertEqual(self.server.requests, [])
                    if already_taken:
                        lock.rmdir()

    def test_a_city_that_appears_while_unpacking_is_not_filled_with_a_second_one(self):
        self.environment["FAKE_CITY_APPEARS"] = str(self.city)
        self.assert_stopped(self.install(), "appeared while this run was unpacking")
        self.assertEqual(list(self.city.iterdir()), [])
        self.assertEqual(sorted(entry.name for entry in self.data.iterdir()), ["downloads", RELEASE])

    def test_interrupted_unpacking_leaves_no_half_city_and_the_next_run_completes(self):
        for name, code in (("HUP", 129), ("INT", 130), ("QUIT", 131), ("TERM", 143)):
            self.environment["FAKE_UNPACK_SIGNAL"] = name
            run = self.install()
            self.assertEqual(run.code, code, run.output)
            self.assertEqual([entry.name for entry in self.data.iterdir()], ["downloads"])
        del self.environment["FAKE_UNPACK_SIGNAL"]
        self.assert_done(self.install())
        self.assert_city_installed()
        self.assertEqual(len(self.server.requests), 1)

    def signal_again_during(self, tool):
        """A closed window ends its programs twice: the second time may come during the clean-up."""
        first_on_path = self.scratch / f"signalling {tool}"
        first_on_path.mkdir()
        program = first_on_path / tool
        # It leaves the path before it starts the real tool: that may itself look for the next one.
        program.write_text(f'#!/bin/sh\n: > "$SIGNALLED_AGAIN"\nkill -"$FAKE_UNPACK_SIGNAL" 0\nPATH="$PLAIN_PATH"\nexec {tool} "$@"\n')
        program.chmod(0o755)
        self.environment["PLAIN_PATH"] = str(self.programs)
        self.environment["SIGNALLED_AGAIN"] = str(self.signalled_again)
        self.environment["PATH"] = f"{first_on_path}:{self.programs}"

    def test_a_second_signal_does_not_stop_the_clean_up(self):
        self.signalled_again = self.scratch / "signalled again"
        for tool in ("chmod", "rm", "rmdir"):
            self.signal_again_during(tool)
            for name, code in (("HUP", 129), ("INT", 130), ("QUIT", 131), ("TERM", 143)):
                with self.subTest(tool=tool, signal=name):
                    self.environment["FAKE_UNPACK_SIGNAL"] = name
                    self.signalled_again.unlink(missing_ok=True)
                    run = self.install()
                    self.assertTrue(self.signalled_again.exists(), f"{tool} never ran: no second signal came")
                    self.assertEqual(run.code, code, run.output)
                    self.assertEqual([entry.name for entry in self.data.iterdir()], ["downloads"])

    def test_a_script_cut_short_anywhere_does_nothing(self):
        script = SCRIPT.read_bytes().rstrip(b"\n")
        line_ends = [match.end() for match in re.finditer(b"\n", script)]
        last_line = range(line_ends[-1], len(script))
        for length in {len(script) // 2, *line_ends, *last_line}:
            subprocess.run([*self.shell], input=script[:length], env=self.environment,
                           cwd=self.scratch / "elsewhere", capture_output=True, check=False,
                           start_new_session=True, timeout=30)
            self.assertEqual(self.calls.read_text(), "", f"cut after {length} bytes")
        self.assertEqual(list(self.home.rglob("*")), [self.home / "Downloads"])

    def test_the_whole_script_through_a_pipe_does_something(self):
        self.install("--into", "control", piped=True)
        self.assertNotEqual(self.calls.read_text(), "")

    def test_an_unknown_option_and_into_without_a_folder_stop_before_anything(self):
        self.assert_stopped(self.install("--delete-everything"), "unknown option")
        self.assert_stopped(self.install("--into"), "--into needs a folder")
        self.assert_stopped(self.install("--into", "--yes"), "--into needs a folder")
        self.assertEqual(self.calls.read_text(), "")

    def test_a_damaged_list_stops_before_any_download(self):
        (self.checkout / "tools/city_archive.txt").write_text(
            f"unpacked-bytes 1\nmargin-bytes 1\n../x 3 {'0' * 64}\n")
        self.assert_stopped(self.install(), "is damaged")
        self.assertEqual(self.server.requests, [])


class WithShasum(Installation):
    """A Mac checks every sum with shasum."""

    def setUp(self):
        super().setUp()
        program = self.programs / "shasum"
        program.write_text('#!/bin/sh\necho "shasum $*" >> "$CALLS"\nshift 2\nexec sha256sum "$@"\n')
        program.chmod(0o755)

    def test_the_download_and_the_city_are_checked_with_shasum(self):
        self.assert_done(self.install())
        self.assertIn(f"shasum -a 256 {self.download}.part", self.called("shasum"))
        self.assertIn("shasum -a 256 -c SHA256SUMS", self.called("shasum"))

    def test_a_wrong_sum_is_found_with_shasum_too(self):
        self.server.files[ARCHIVE] = self.archive[:-1] + b"?"
        self.assert_stopped(self.install(), "Run this again to download it")
        self.assertFalse(self.city.exists())


class CleaningUp(Installation):
    """An installed game among saves, settings, other files and two older cities."""

    def setUp(self):
        super().setUp()
        self.assert_done(self.install())
        for name, content in {"home/save.ron": b"save", "home/save-slots/1.ron": b"slot",
                              "settings.txt": b"settings", "my file": b"foreign",
                              "notes/list": b"foreign folder", "release-notes.txt": b"a file",
                              "release-x y/city/wall": b"odd name",
                              "release-x y/gardens/bed": b"odd name"}.items():
            self.write(self.data / name, content)
        self.write(self.home / "Downloads/holiday.zip", b"not ours")
        self.write(self.home / "Downloads" / ARCHIVE, b"the player's own download")
        self.write(self.download.parent / "another.zip", b"not listed")
        self.write(self.scratch / "linked/city/wall", b"behind a link")
        self.write(self.scratch / "linked/gardens/bed", b"behind a link")
        (self.data / "release-x").symlink_to(self.scratch / "linked")
        self.old_cities = [self.data / "release-old-r1", self.data / "release-old-r2"]
        for old in self.old_cities:
            self.write(old / "city/wall.glb", b"old wall")
            self.write(old / "gardens/bed", b"old bed")
            (old / "city/a link").symlink_to(self.scratch / "linked")
            (old / "city/wall.glb").chmod(0o444)
            (old / "city").chmod(0o555)
        self.leftovers = [self.checkout / "target/release" / name
                          for name in ("deps", "build", "incremental", ".fingerprint")]
        self.protected = self.snapshot()

    def write(self, path, content):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)

    def snapshot(self):
        kept = [self.data / name for name in (
            "home", "settings.txt", "my file", "notes", "release-notes.txt", "release-x",
            "release-x y", "downloads/another.zip", RELEASE)]
        kept += [self.home / "Downloads", self.scratch / "linked",
                 self.checkout / "target/release/aetherfall"]
        return {path: content for root in kept for path, content in tree(root).items()}

    def clean_up(self, answers):
        run = self.install(answers=answers)
        self.assert_done(run)
        self.assertEqual(self.snapshot(), self.protected, run.output)
        return run

    def what_is_left(self):
        return {ARCHIVE_QUESTION: self.download.is_file(),
                OTHER_CITY_QUESTION: all(old.is_dir() for old in self.old_cities),
                LEFTOVER_QUESTION: all(folder.is_dir() for folder in self.leftovers)}

    def test_each_question_names_what_it_would_delete_and_its_size(self):
        run = self.clean_up({})
        for words in (f"- {ARCHIVE}", "Delete another city version, release-old-r1 (",
                      "Delete another city version, release-old-r2 (", "target/release ("):
            self.assertIn(words, run.output)
        self.assertEqual(run.output.count(OTHER_CITY_QUESTION), 2)
        self.assertNotIn("release-x", run.output)

    def test_enter_and_no_delete_nothing_and_leave_saves_and_settings_alone(self):
        for reply in ("", "n", "no", "yess"):
            self.clean_up(dict.fromkeys(CLEAN_UP_QUESTIONS, reply))
            self.assertEqual(set(self.what_is_left().values()), {True}, reply)

    def test_yes_to_everything_deletes_only_what_was_named_and_never_a_save(self):
        self.clean_up(dict.fromkeys(CLEAN_UP_QUESTIONS, "y"))
        self.assertFalse(self.download.exists())
        self.assertFalse(any(path.exists() for path in (*self.old_cities, *self.leftovers)))
        self.assert_city_installed()

    def test_deleting_a_city_leaves_a_shared_file_read_only_under_its_other_name(self):
        shared = self.scratch / "shared wall"
        shared.hardlink_to(self.old_cities[0] / "city/wall.glb")
        self.clean_up({OTHER_CITY_QUESTION: "y"})
        self.assertFalse(self.old_cities[0].exists())
        self.assertEqual(shared.stat().st_mode & 0o777, 0o444)

    def test_a_yes_to_one_question_deletes_that_alone(self):
        for question in (LEFTOVER_QUESTION, OTHER_CITY_QUESTION, ARCHIVE_QUESTION):
            before = self.what_is_left()
            self.clean_up({question: "y"})
            self.assertEqual(self.what_is_left(), before | {question: False})

    def test_after_the_leftovers_are_gone_the_next_run_builds_nothing(self):
        self.clean_up({LEFTOVER_QUESTION: "y"})
        self.clean_up({})
        self.assertEqual(len(self.builds()), 1)

    def test_a_linked_target_folder_is_not_offered(self):
        shared = self.scratch / "shared target"
        (self.checkout / "target").rename(shared)
        (self.checkout / "target").symlink_to(shared)
        run = self.clean_up(dict.fromkeys(CLEAN_UP_QUESTIONS, "y"))
        self.assertNotIn(LEFTOVER_QUESTION, run.output)
        self.assertTrue((shared / "release/deps/engine.o").is_file())

    def test_keys_typed_before_the_questions_delete_nothing(self):
        run = self.install(typed_ahead="y\ny\ny\ny\ny")
        self.assert_done(run)
        self.assertEqual(set(self.what_is_left().values()), {True}, run.output)
        self.assertTrue(run.terminal_reads_lines)

    def test_a_signal_while_typed_keys_are_cleared_leaves_the_terminal_as_it_was(self):
        for name, code in (("INT", 130), ("HUP", 129), ("QUIT", 131), ("TERM", 143)):
            self.environment["FAKE_SIGNAL_AT_STTY"] = name
            run = self.install()
            self.assertEqual(run.code, code, run.output)
            self.assertTrue(run.terminal_reads_lines, name)
            self.assertFalse((self.data / ".install-lock").exists())

    def test_where_typed_keys_cannot_be_cleared_nothing_is_deleted(self):
        self.environment["FAKE_STTY_STATUS"] = "1"
        run = self.clean_up(dict.fromkeys(CLEAN_UP_QUESTIONS, "y"))
        self.assertEqual(set(self.what_is_left().values()), {True}, run.output)
        self.assertIn("cannot clear the keys", run.output)

    def test_ctrl_d_at_a_question_is_a_no(self):
        run = self.clean_up(dict.fromkeys(CLEAN_UP_QUESTIONS, b"\x04"))
        self.assertEqual(set(self.what_is_left().values()), {True}, run.output)

    def assert_interrupted_question(self, reply, code):
        run = self.install(answers={ARCHIVE_QUESTION: reply})
        self.assertEqual(run.code, code, run.output)
        self.assertFalse((self.data / ".install-lock").exists())
        self.assertTrue(run.terminal_reads_lines)
        self.assertTrue(all(self.what_is_left().values()), run.output)
        self.assertEqual(self.snapshot(), self.protected, run.output)

    def test_ctrl_c_at_a_question_that_holds_the_lock_releases_it(self):
        self.assert_interrupted_question(b"\x03", 130)

    def test_ctrl_c_leaves_no_reader_behind_in_a_live_session(self):
        self.shell = (sys.executable, "-I", "-c", CHECK_READER, *self.shell)
        self.assert_interrupted_question(b"\x03", 130)

    def test_ctrl_c_also_stops_a_reader_that_ignores_term(self):
        self.environment["IGNORE_TERM"] = "yes"
        self.assert_interrupted_question(b"\x03", 130)

    def test_ctrl_backslash_at_a_question_releases_the_lock(self):
        self.assert_interrupted_question(b"\x1c", 131)

    def test_signalling_only_the_installer_at_a_question_releases_the_lock(self):
        for sig in (signal.SIGTERM, signal.SIGHUP, signal.SIGINT, signal.SIGQUIT):
            with self.subTest(signal=sig):
                self.assert_interrupted_question(sig, 128 + sig)

    def test_a_lock_of_another_run_keeps_the_downloaded_files(self):
        (self.data / ".install-lock").mkdir()
        run = self.clean_up({ARCHIVE_QUESTION: "y"})
        self.assertNotIn(ARCHIVE_QUESTION, run.output)
        self.assertTrue(self.download.is_file())
        self.assertTrue((self.data / ".install-lock").is_dir())

    def test_a_linked_downloads_folder_is_not_cleaned(self):
        kept = self.scratch / "kept downloads"
        self.download.parent.rename(kept)
        self.download.parent.symlink_to(kept)
        self.protected = self.snapshot()
        run = self.install(answers=dict.fromkeys(CLEAN_UP_QUESTIONS, "y"))
        self.assert_done(run)
        self.assertNotIn(ARCHIVE_QUESTION, run.output)
        self.assertEqual((kept / ARCHIVE).read_bytes(), self.archive)

    def test_a_linked_file_in_downloads_is_not_offered(self):
        mine = self.scratch / "linked/my archive"
        mine.write_bytes(b"mine")
        self.download.unlink()
        self.download.symlink_to(mine)
        self.protected = self.snapshot()
        run = self.clean_up(dict.fromkeys(CLEAN_UP_QUESTIONS, "y"))
        self.assertNotIn(ARCHIVE_QUESTION, run.output)
        self.assertTrue(self.download.is_symlink())

    def test_archives_of_other_versions_are_named_and_go_from_downloads_alone(self):
        others = [self.download.parent / name for name in
                  ("aetherfall-city-r1.zip", "aetherfall-city-r2.zip.part")]
        kept = [self.download.parent / "aetherfall-city-r1 copy.zip",
                self.home / "Downloads/aetherfall-city-r1.zip"]
        for path in (*others, *kept):
            self.write(path, b"another version")
        linked = self.download.parent / "aetherfall-city-r3.zip"
        linked.symlink_to(self.scratch / "linked/city/wall")
        self.protected = self.snapshot()
        run = self.clean_up({ARCHIVE_QUESTION: "y"})
        for path in others:
            self.assertIn(f"- {path.name}", run.output)
            self.assertFalse(path.exists())
        for path in kept:
            self.assertEqual(path.read_bytes(), b"another version")
        self.assertTrue(linked.is_symlink())

    def test_only_a_folder_with_a_city_and_gardens_is_another_city(self):
        self.write(self.data / "release-party-photos/us.jpg", b"party")
        self.write(self.data / "release-half/city/wall", b"half")
        self.write(self.data / "release-other-half/gardens/bed", b"half")
        run = self.install(answers=dict.fromkeys(CLEAN_UP_QUESTIONS, "y"))
        self.assert_done(run)
        for name in ("release-party-photos", "release-half", "release-other-half"):
            self.assertNotIn(name, run.output)
            self.assertTrue((self.data / name).is_dir())

    def test_a_shell_that_cannot_compare_folders_is_offered_no_city_to_delete(self):
        script = self.checkout / "install.sh"
        comparison = '[ "$1" -ef "$target" ]'
        self.assertIn(comparison, script.read_text())
        script.write_text(script.read_text().replace(comparison, '[ "$1" -no-such-test "$target" ]'))
        run = self.clean_up({OTHER_CITY_QUESTION: "y"})
        self.assertNotIn(OTHER_CITY_QUESTION, run.output)
        self.assertTrue(all(old.is_dir() for old in self.old_cities))

    def test_linked_build_leftovers_are_not_offered(self):
        shared = self.scratch / "shared"
        shared.mkdir()
        for leftover in self.leftovers:
            leftover.rename(shared / leftover.name)
            leftover.symlink_to(shared / leftover.name)
        run = self.clean_up(dict.fromkeys(CLEAN_UP_QUESTIONS, "y"))
        self.assertNotIn(LEFTOVER_QUESTION, run.output)
        self.assertTrue(all(leftover.is_symlink() for leftover in self.leftovers))
        self.assertTrue((shared / "deps/engine.o").is_file())

    def test_the_city_in_use_is_not_offered_when_its_folder_is_reached_through_a_link(self):
        real = self.data / "release-kept-elsewhere"
        self.city.rename(real)
        self.city.symlink_to(real)
        self.protected = self.snapshot()
        run = self.install(answers=dict.fromkeys(CLEAN_UP_QUESTIONS, "y"))
        self.assert_done(run)
        self.assertNotIn("release-kept-elsewhere (", run.output)
        self.assert_city_installed()


class Colours(Installation):
    """Colours are for people: a log, a simple terminal and NO_COLOR get the plain text."""

    def setUp(self):
        super().setUp()
        self.old_city = self.data / "release-1a2b3c-r7"
        for part in ("city", "gardens"):
            (self.old_city / part).mkdir(parents=True)
        self.environment["TERM"] = "xterm-256color"

    def assert_plain(self, output):
        self.assertNotIn(ESCAPE, output)

    def test_delete_is_red_in_the_question_and_in_what_was_done(self):
        run = self.install(answers={"another city version": "y"})
        self.assert_done(run)
        self.assertFalse(self.old_city.exists())
        self.assertIn(f"{RED}Delete{PLAIN} another city version", run.output)
        self.assertIn(f"{RED}Deleted{PLAIN} ", run.output)

    def test_every_colour_ends_on_its_own_line(self):
        run = self.install()
        self.assert_done(run)
        coloured = [line for line in run.output.splitlines() if ESCAPE in line]
        self.assertTrue(coloured)
        for line in coloured:
            self.assertGreater(line.rfind(PLAIN), max(line.rfind(code) for code in COLOURS), line)

    def test_the_words_are_the_same_with_and_without_colours(self):
        coloured = self.install()
        for made in (self.city, self.download.parent, self.checkout / "target"):
            shutil.rmtree(made)
        self.environment["NO_COLOR"] = "1"
        plain = self.install()
        self.assert_plain(plain.output)
        # The download's own progress line differs from run to run.
        words = [[line for line in re.sub(r"\x1b\[[0-9;]*m", "", run.output).splitlines()
                  if line.startswith("install")] for run in (coloured, plain)]
        self.assertEqual(*words)

    def test_an_error_has_a_red_name(self):
        run = self.install("--wrong")
        self.assert_stopped(run, "unknown option --wrong")
        self.assertIn(f"{RED}install:{PLAIN} ", run.output)

    def test_no_colours_for_a_simple_or_unnamed_terminal(self):
        for name in ("dumb", ""):
            with self.subTest(name):
                self.environment["TERM"] = name
                self.assert_plain(self.install().output)

    def test_no_colours_in_a_log(self):
        self.assert_plain(self.install_without_terminal().output)


class TheMenuOfApplications(Installation):
    """On Linux the game gets a .desktop file, which also gives its window an icon."""

    def lines(self):
        return dict(line.split("=", 1) for line in self.menu_entry.read_text().splitlines()[1:])

    def test_the_entry_starts_this_copy_and_names_its_icon(self):
        self.assert_done(self.install())
        lines = self.lines()
        self.assertEqual(lines["Exec"], f'sh "{self.checkout}/aether.sh"')
        self.assertEqual(lines["Icon"], f"{self.checkout}/assets/icon/aetherfall-256.png")
        self.assertTrue((ROOT / "assets/icon/aetherfall-256.png").is_file())

    def test_the_entry_is_named_like_the_games_window(self):
        source = (ROOT / "crates/aetherfall/src/lib.rs").read_text()
        self.assertIn(f'pub const GAME_ID: &str = "{self.menu_entry.stem}";', source)

    def test_signs_with_a_meaning_in_the_entry_are_escaped(self):
        checkout = self.checkout.rename(self.scratch / 'the "$5" 100% game')
        self.environment["TEMPLATE"] = str(checkout)
        self.assert_done(self.install(script=checkout / "install.sh"))
        self.assertEqual(self.lines()["Exec"],
                         rf'sh "{self.scratch}/the \\"\\$5\\" 100%% game/aether.sh"')

    @unittest.skipUnless(shutil.which("desktop-file-validate"), "needs desktop-file-validate")
    def test_the_desktops_own_checker_accepts_the_entry(self):
        self.assert_done(self.install())
        check = subprocess.run(["desktop-file-validate", self.menu_entry], capture_output=True, text=True)
        self.assertEqual((check.returncode, check.stdout), (0, ""))

    def test_an_entry_that_cannot_be_written_does_not_stop_the_installation(self):
        self.menu_entry.parent.parent.mkdir(parents=True, exist_ok=True)
        self.menu_entry.parent.write_text("a file in the way")
        run = self.install()
        self.assert_done(run)
        self.assertIn("aetherfall.desktop could not be written", run.output)
        self.assertIn("Aetherfall is ready", run.output)

    def test_a_mac_gets_no_entry(self):
        self.environment |= {"FAKE_SYSTEM": "Darwin", "FAKE_MACHINE": "arm64"}
        (self.home / "Desktop").mkdir()
        self.assert_done(self.install())
        self.assertFalse(list(self.home.rglob("*.desktop")))


class TheDesktop(Installation):
    """On Linux the game gets a shortcut on the desktop, where there is one."""

    def setUp(self):
        super().setUp()
        self.desktop = self.home / "Desktop"

    def test_the_shortcut_is_the_entry_of_the_menu_and_can_be_started(self):
        self.desktop.mkdir()
        self.assert_done(self.install())
        shortcut = self.desktop / "aetherfall.desktop"
        self.assertEqual(shortcut.read_text(), self.menu_entry.read_text())
        self.assertTrue(os.access(shortcut, os.X_OK))

    def test_the_shortcut_goes_where_the_computer_has_its_desktop(self):
        self.desktop = self.home / "Bureau de jeu"
        self.desktop.mkdir()
        self.add_program("xdg-user-dir", f"echo '{self.desktop}'")
        self.assert_done(self.install())
        self.assertTrue((self.desktop / "aetherfall.desktop").is_file())

    def test_a_failing_search_for_the_desktop_does_not_stop_the_installation(self):
        self.desktop.mkdir()
        self.add_program("xdg-user-dir", "exit 1")
        run = self.install()
        self.assert_done(run)
        self.assertTrue((self.desktop / "aetherfall.desktop").is_file())
        self.assertIn("Aetherfall is ready", run.output)

    def test_a_link_in_place_of_the_shortcut_is_left_with_its_file(self):
        self.desktop.mkdir()
        own_file = self.home / "own notes"
        own_file.write_text("mine")
        mode = own_file.stat().st_mode
        link = self.desktop / "aetherfall.desktop"
        link.symlink_to(own_file)
        run = self.install()
        self.assert_done(run)
        self.assertTrue(link.is_symlink())
        self.assertEqual((own_file.read_text(), own_file.stat().st_mode), ("mine", mode))
        self.assertIn(f"{link} is a link", run.output)

    def test_a_computer_without_a_desktop_gets_no_shortcut(self):
        run = self.install()
        self.assert_done(run)
        self.assertEqual(list(self.home.rglob("*.desktop")), [self.menu_entry])
        self.assertNotIn("could not be made ready", run.output)

    def test_a_desktop_without_marks_of_trust_gets_no_hint_about_them(self):
        self.desktop.mkdir()
        run = self.install()
        self.assert_done(run)
        self.assertNotIn("Allow Launching", run.output)

    def test_a_home_folder_named_as_the_desktop_gets_no_shortcut(self):
        self.add_program("xdg-user-dir", "echo \"$HOME/\"")
        self.assert_done(self.install())
        self.assertFalse((self.home / "aetherfall.desktop").exists())

    def test_the_shortcut_is_marked_as_trusted(self):
        self.desktop.mkdir()
        self.add_program("gio", "printf '%s\\n' \"$*\" > \"$HOME/gio asked\"")
        run = self.install()
        self.assert_done(run)
        self.assertEqual((self.home / "gio asked").read_text(),
                         f"set {self.desktop}/aetherfall.desktop metadata::trusted true\n")
        self.assertNotIn("Allow Launching", run.output)

    def test_a_shortcut_that_cannot_be_marked_as_trusted_says_what_to_do(self):
        self.desktop.mkdir()
        self.add_program("gio", "exit 1")
        run = self.install()
        self.assert_done(run)
        self.assertIn("Allow Launching", run.output)

    def test_a_shortcut_that_cannot_be_written_does_not_stop_the_installation(self):
        (self.desktop / "aetherfall.desktop").mkdir(parents=True)
        run = self.install()
        self.assert_done(run)
        self.assertIn(f"{self.desktop}/aetherfall.desktop could not be made ready", run.output)
        self.assertNotIn("Aetherfall is on the desktop", run.output)
        self.assertIn("Aetherfall is ready", run.output)


class TheRepositorysList(unittest.TestCase):
    """The list that ships, against the release that the game pins."""

    def setUp(self):
        lines = [line.split() for line in ARCHIVE_LIST.read_text().splitlines()
                 if line and not line.startswith("#")]
        self.base = next((row[1] for row in lines if row[0] == "base-release"), None)
        self.values = {row[0]: int(row[1]) for row in lines if len(row) == 2 and row[0] != "base-release"}
        self.files = [(line[0], int(line[1]), line[2]) for line in lines if len(line) == 3]

    def test_the_archive_belongs_to_the_release_that_the_game_pins(self):
        release = re.search(r'folder_in_data: "([^"/]+)/city"', CITY_SOURCE.read_text())[1]
        source = self.base or release
        self.assertEqual(self.files[0][0], f"aetherfall-city-{source.rsplit('-', 1)[1]}.zip")
        if self.base:
            self.assertNotEqual(source, release)
            self.assertGreater(self.values["base-unpacked-bytes"], 0)
            rows = (ROOT / "tools/city_updates.txt").read_text().splitlines()
            updates = [row for row in rows if row.split()[:2] == [source, release]]
            self.assertEqual(len(updates), 1)

    def test_native_defaults_include_every_game_feature(self):
        manifest = tomllib.loads((ROOT / "crates/aetherfall/Cargo.toml").read_text())
        features = manifest["features"]
        self.assertIn("walk-ragdoll", features)
        self.assertEqual(set(features.get("default", [])), features.keys() - {"default"})
        self.assertNotIn("bevy/dynamic_linking", sum(features.values(), []))

    def test_every_file_has_a_whole_sum_and_the_pieces_add_up(self):
        for _, size, total in self.files:
            self.assertGreater(size, 0)
            self.assertRegex(total, "^[0-9a-f]{64}$")
        if self.files[1:]:
            self.assertEqual(sum(size for _, size, _ in self.files[1:]), self.files[0][1])
        self.assertGreater(self.values["unpacked-bytes"], self.files[0][1])
        self.assertGreater(self.values["margin-bytes"], 0)

    def test_asking_for_the_citys_folder_changes_nothing(self):
        with tempfile.TemporaryDirectory(prefix="install test ") as home:
            run = subprocess.run(["sh", str(ROOT / "tools/install_city.sh"), "--target"],
                                 env={"PATH": os.environ["PATH"], "HOME": home},
                                 capture_output=True, text=True, check=False)
            self.assertEqual(run.returncode, 0, run.stderr)
            release = re.search(r'folder_in_data: "([^"/]+)/city"', CITY_SOURCE.read_text())[1]
            self.assertEqual(run.stdout.strip(), f"{home}/.local/share/aetherfall/{release}")
            self.assertEqual(os.listdir(home), [])


if __name__ == "__main__":
    unittest.main()
