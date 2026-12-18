import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock

from verify_wayland_startup import HOME_VIEW, wait_for_home


class WaylandStartupTests(unittest.TestCase):
    def test_live_view_alone_is_still_covered(self):
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "game.log"
            log.write_text(HOME_VIEW + "0\n")
            game = Mock()

            def finish_splash(timeout):
                with log.open("a") as stream:
                    stream.write("Splash closed after 3100 ms: rock-city\n")
                raise subprocess.TimeoutExpired("game", timeout)

            game.wait.side_effect = finish_splash
            wait_for_home(game, log)
            game.wait.assert_called_once()

    def test_exit_before_close_is_a_failure_even_for_status_zero(self):
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "game.log"
            log.write_text(HOME_VIEW + "0\n")
            game = Mock()
            game.wait.return_value = 0
            with self.assertRaises(RuntimeError):
                wait_for_home(game, log)
