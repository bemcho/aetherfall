"""Capture a plain Aetherfall launch on a private KWin virtual output."""

import os
import re
import signal
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path


SETTINGS = """version = 1
display.mode = windowed
display.size = 1920x1080
display.vsync = on
"""
SOCKET = "wayland-aetherfall"
HOME_VIEW = "Home view: live Home at tick "
HOME_SHOWN = "Home shown after"
BUFFER_REQUEST = re.compile(
    r"\b(?:wl_shm_pool[#@]\d+\.create_buffer|"
    r"zwp_linux_buffer_params_v1[#@]\d+\.create(?:_immed)?|"
    r"wl_drm[#@]\d+\.create_(?:prime_|planar_)?buffer)\("
)
WINDOW_EVENT = re.compile(
    r"\b(?:wl_output[#@]\d+\.mode|xdg_toplevel[#@]\d+\.configure|"
    r"xdg_surface[#@]\d+\.set_window_geometry|wl_surface[#@]\d+\.set_buffer_scale)\("
)


@contextmanager
def logged_child(command, log, *, cwd, env):
    with log.open("wb") as stream:
        child = subprocess.Popen(
            command,
            cwd=cwd,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=stream,
            stderr=subprocess.STDOUT,
            close_fds=False,
        )
        try:
            yield child
        finally:
            child.terminate()
            try:
                child.wait(timeout=2)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()


def wait_for_socket(kwin, socket):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        if kwin.poll() is not None:
            raise RuntimeError(f"KWin exited ({kwin.returncode}). See kwin.log.")
        if socket.is_socket():
            return
        time.sleep(0.1)
    raise RuntimeError("KWin did not create its private Wayland socket. See kwin.log.")


def wait_for_home(game, log):
    deadline = time.monotonic() + 30
    with log.open("rb") as trace:
        pending = b""
        while time.monotonic() < deadline:
            data = pending + trace.read()
            if HOME_SHOWN.encode() in data:
                return
            pending = data[-len(HOME_SHOWN):]
            try:
                status = game.wait(timeout=0.1)
            except subprocess.TimeoutExpired:
                continue
            raise RuntimeError(f"Aetherfall exited before Home with status {status}.")
    raise RuntimeError("Home did not appear within 30 seconds. See game.log.")


def capture(tree, out, env):
    game_log = out / "game.log"
    compositor = [
        "kwin_wayland",
        "--virtual", "--width", "2560", "--height", "1440",
        "--no-lockscreen", "--no-kactivities", "--no-global-shortcuts",
        "--socket", SOCKET,
    ]
    with logged_child(compositor, out / "kwin.log", cwd=tree, env=env) as kwin:
        wait_for_socket(kwin, Path(env["XDG_RUNTIME_DIR"]) / SOCKET)
        game_env = dict(env, WAYLAND_DISPLAY=SOCKET, WAYLAND_DEBUG="client")
        game_env["BEVY_ASSET_ROOT"] = str(tree)
        game_binary = tree / "target/playtest/aetherfall"
        flags = subprocess.check_output(["bash", Path(__file__).with_name("walk_flags.sh"), "--live-home"], text=True).splitlines()
        with logged_child([game_binary, *flags], game_log, cwd=tree, env=game_env) as game:
            wait_for_home(game, game_log)

    ready = False
    buffers = 0
    with (
        game_log.open(encoding="utf-8", errors="replace") as trace,
        (out / "startup.log").open("w", encoding="utf-8") as summary,
    ):
        for line in trace:
            ready_line = HOME_VIEW in line
            buffer_line = bool(BUFFER_REQUEST.search(line))
            ready |= ready_line
            buffers += buffer_line
            if ready_line or HOME_SHOWN in line or buffer_line or WINDOW_EVENT.search(line):
                summary.write(line)
        receipt = (
            f"Home shown. Live Home seen: {ready}. Buffer creation requests: {buffers}."
        )
        print(receipt, file=summary)
    print(receipt, flush=True)
    return 0 if ready and buffers else 1


def isolated_environment(root):
    # Allowlist the environment so display, audio and desktop sockets stay private.
    return {
        "PATH": os.environ.get("PATH", os.defpath),
        "LANG": "C.UTF-8",
        "HOME": str(root / "home"),
        "XDG_RUNTIME_DIR": str(root / "runtime"),
        "XDG_CONFIG_HOME": str(root / "config"),
        "XDG_DATA_HOME": str(root / "data"),
        "XDG_CACHE_HOME": str(root / "cache"),
        "XDG_STATE_HOME": str(root / "state"),
        "ALSA_CONFIG_PATH": str(root / "alsa.conf"),
    }


def prepare_sandbox(env):
    for key, value in env.items():
        if key == "HOME" or key.startswith("XDG_"):
            Path(value).mkdir(mode=0o700)
    settings = Path(env["XDG_DATA_HOME"]) / "aetherfall/settings.txt"
    settings.parent.mkdir()
    settings.write_text(SETTINGS, encoding="utf-8")
    alsa = Path(env["ALSA_CONFIG_PATH"])
    alsa.write_text("pcm.!default { type null }\n", encoding="utf-8")


def stop_session(signum, _frame):
    raise SystemExit(128 + signum)


def main():
    if len(sys.argv) == 4 and sys.argv[1] == "--session":
        signal.signal(signal.SIGTERM, stop_session)
        env = isolated_environment(Path(os.environ["AETHERFALL_WAYLAND_SANDBOX"]))
        env["DBUS_SESSION_BUS_ADDRESS"] = os.environ["DBUS_SESSION_BUS_ADDRESS"]
        return capture(Path(sys.argv[2]), Path(sys.argv[3]), env)

    tree = Path(os.environ["PWQ_TREE"])
    out = tree / "target/playtest/walk-wayland"
    out.mkdir(parents=True, exist_ok=True)
    for name in ("game.log", "kwin.log", "startup.log"):
        (out / name).write_text("", encoding="utf-8")
    (out / "settings.txt").write_text(SETTINGS, encoding="utf-8")

    # Keep the Unix socket path short even in a deeply nested queue snapshot.
    with tempfile.TemporaryDirectory(prefix="af-wayland-", dir="/tmp") as sandbox:
        env = isolated_environment(Path(sandbox))
        prepare_sandbox(env)
        env["AETHERFALL_WAYLAND_SANDBOX"] = sandbox
        command = [
            "dbus-run-session", "--", sys.executable, Path(__file__).resolve(),
            "--session", tree, out,
        ]
        return subprocess.run(command, env=env, close_fds=False, check=False).returncode


if __name__ == "__main__":
    sys.exit(main())
