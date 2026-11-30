#!/usr/bin/env python3
"""Drive the real binary through a pseudo-terminal.

A small terminal emulator keeps the screen the user would see, so each key is
judged by its effect on that screen rather than by the program not crashing.
Usage: pty_smoke.py BINARY [WORKDIR]
"""

import fcntl
import json
import os
import pty
import re
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
import xml.etree.ElementTree as ET

BINARY = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "target/release/tidepool")
WORKDIR = os.path.abspath(sys.argv[2]) if len(sys.argv) > 2 else tempfile.mkdtemp()
SLOW = float(os.environ.get("PTY_SLOW", "1"))

SEQUENCE = re.compile(r"\x1b\[([?\d;]*)([A-Za-z])")


class Terminal:
    """Enough of a terminal for what the program emits."""

    def __init__(self, args, cols=160, rows=48, env=None):
        self.cols, self.rows = cols, rows
        self.grid = [[" "] * cols for _ in range(rows)]
        self.x = self.y = 0
        self.raw = b""
        self.pending = b""
        self.alt = self.cursor_hidden = False
        self.master, slave = pty.openpty()
        self.before = termios.tcgetattr(slave)
        self.slave = slave
        self.set_size(cols, rows)
        full_env = dict(os.environ)
        for name in ("NO_COLOR", "COLORTERM"):
            full_env.pop(name, None)
        full_env.update({"TERM": "xterm-256color", "COLORTERM": "truecolor"})
        full_env.update(env or {})
        self.process = subprocess.Popen(
            [BINARY] + args,
            stdin=slave,
            stdout=slave,
            stderr=slave,
            cwd=WORKDIR,
            env=full_env,
            start_new_session=True,
        )

    def set_size(self, cols, rows):
        self.cols, self.rows = cols, rows
        self.grid = [[" "] * cols for _ in range(rows)]
        fcntl.ioctl(self.master, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

    def pump(self, seconds):
        end = time.time() + seconds
        while time.time() < end:
            ready, _, _ = select.select([self.master], [], [], 0.03)
            if not ready:
                continue
            try:
                chunk = os.read(self.master, 1 << 16)
            except OSError:
                return
            if not chunk:
                return
            self.raw += chunk
            self.feed(chunk)

    def feed(self, chunk):
        data = self.pending + chunk
        # Keep an incomplete escape sequence or UTF-8 character for later.
        cut = len(data)
        escape = data.rfind(b"\x1b")
        if escape >= 0 and not SEQUENCE.match(data[escape:].decode("utf-8", "replace")):
            cut = escape
        while True:
            try:
                text = data[:cut].decode("utf-8")
                break
            except UnicodeDecodeError as error:
                if cut - error.start > 4:
                    raise
                cut = error.start
        self.pending = data[cut:]
        i = 0
        while i < len(text):
            match = SEQUENCE.match(text, i)
            if match:
                self.sequence(match.group(1), match.group(2))
                i = match.end()
                continue
            ch = text[i]
            i += 1
            if ch == "\r":
                self.x = 0
            elif ch == "\n":
                self.y = min(self.y + 1, self.rows - 1)
            elif ch >= " ":
                if self.x < self.cols and self.y < self.rows:
                    self.grid[self.y][self.x] = ch
                self.x += 1

    def sequence(self, args, final):
        if final == "H":
            parts = [int(p or 1) for p in (args or "1;1").split(";")]
            self.y, self.x = parts[0] - 1, parts[1] - 1
        elif final == "J":
            self.grid = [[" "] * self.cols for _ in range(self.rows)]
        elif args == "?1049":
            self.alt = final == "h"
        elif args == "?25":
            self.cursor_hidden = final == "l"

    def text(self):
        return "\n".join("".join(row) for row in self.grid)

    def status(self):
        return "".join(self.grid[-1])

    def until(self, check, seconds=12):
        end = time.time() + seconds * SLOW
        while time.time() < end:
            self.pump(0.1)
            if check():
                return True
        return check()

    def press(self, key):
        os.write(self.master, key)

    def finish(self):
        """Wait for exit; returns (exit code, echo and line mode restored)."""
        end = time.time() + 15 * SLOW
        while self.process.poll() is None and time.time() < end:
            self.pump(0.1)
        self.pump(0.3)
        if self.process.poll() is None:
            self.process.kill()
        code = self.process.wait()
        restored = termios.tcgetattr(self.slave)[3] == self.before[3]
        # The master goes first: closing the slave waits for unread output.
        os.close(self.master)
        os.close(self.slave)
        return code, restored


failures = []


def check(ok, what):
    print(("ok    " if ok else "FAIL  ") + what, flush=True)
    if not ok:
        failures.append(what)


def files(suffix):
    return [n for n in os.listdir(WORKDIR) if n.endswith(suffix)]


def day_of(t):
    match = re.search(r"day (\d+) (\d\d:\d\d)", t.status())
    return match.group(0) if match else None


def minutes(text):
    match = re.match(r"day (\d+) (\d\d):(\d\d)", text or "")
    return match and (int(match[1]) * 24 + int(match[2])) * 60 + int(match[3])


def left_cleanly(t, label, expect_zero=True):
    code, restored = t.finish()
    check((code == 0) == expect_zero, f"{label}: exit code {code}")
    check(not t.alt and not t.cursor_hidden, f"{label}: main screen and cursor restored")
    check(restored, f"{label}: terminal modes restored")


def test_keys():
    t = Terminal(["--seed", "2", "--fps"])
    titles = ["populations", "phylogeny", "inspector", "events"]
    has = lambda s: s in t.text()
    check(t.until(lambda: all(has(s) for s in titles)), "start: all four panels shown")
    check(t.alt and t.cursor_hidden, "start: alternate screen, cursor hidden")
    check(t.until(lambda: "fps" in t.status()), "--fps: readout shown")
    braille = sum("\u2801" <= c <= "\u28ff" for c in t.text())
    check(braille > 300, f"picture: {braille} braille cells")

    t.press(b" ")
    check(t.until(lambda: "paused" in t.status()), "space: paused")
    t.pump(0.4)
    frozen = day_of(t)
    t.pump(1.5)
    check(day_of(t) == frozen, "space: time stands still")
    t.press(b" ")
    check(t.until(lambda: "paused" not in t.status()), "space: resumed")
    check(t.until(lambda: day_of(t) != frozen), "space: time moves on")

    t.press(b"+")
    check(t.until(lambda: "×2" in t.status()), "+: faster")
    t.press(b"-")
    check(t.until(lambda: "×1" in t.status()), "-: slower")

    followed = lambda: (re.search(r"#(\d+) (grazer|scavenger|omnivore|predator)", t.text()) or [None] * 2)[1]
    first = followed()
    t.press(b"n")
    check(t.until(lambda: followed() not in (None, first)), "n: follows another animal")
    t.press(b"N")
    check(t.until(lambda: followed() == first), "N: back to the first")

    for key, title in zip(b"1234", titles):
        t.press(bytes([key]))
        check(t.until(lambda: not has(title)), f"{chr(key)}: {title} hidden")
        t.press(bytes([key]))
        check(t.until(lambda: has(title)), f"{chr(key)}: {title} shown")
    focus = lambda: (re.search(r"● (\w+)", "\n".join("".join(r[-60:]) for r in t.grid)) or [None] * 2)[1]
    before = focus()
    t.press(b"\t")
    check(t.until(lambda: focus() != before), "tab: focus moved")
    t.press(b"p")
    check(t.until(lambda: not any(has(s) for s in titles)), "p: panels hidden")
    t.press(b"p")
    check(t.until(lambda: all(has(s) for s in titles)), "p: panels shown")
    t.press(b"t")
    check(t.until(lambda: has("tide and season")), "t: tide readout shown")
    t.press(b"t")
    check(t.until(lambda: not has("tide and season")), "t: tide readout hidden")
    t.press(b"f")
    check(t.until(lambda: has("nutrient were")), "f: nutrients logged")
    t.press(b"d")
    check(t.until(lambda: has("was dropped in")), "d: predator logged")
    t.press(b"r")
    t.pump(0.6)
    check(has("TIDEPOOL"), "r: repainted")

    t.press(b"l")
    check(t.until(lambda: "cannot read" in t.status()), "l: missing file reported")
    t.press(b" ")
    t.until(lambda: "paused" in t.status())
    t.press(b"s")
    check(t.until(lambda: "saved to" in t.status()), "s: saved")
    check(files(".tpool") == ["tidepool.tpool"], "s: file exists")
    saved = day_of(t)
    t.press(b" ")
    t.until(lambda: minutes(day_of(t)) > minutes(saved) + 60)
    t.press(b" ")
    t.until(lambda: "paused" in t.status())
    t.press(b"l")
    # One tick is 14.4 minutes, and the picture may be anywhere within it.
    near = lambda: abs(minutes(day_of(t)) - minutes(saved)) <= 15
    check(t.until(lambda: "loaded" in t.status() and near()), "l: time restored")
    t.press(b"x")
    check(t.until(lambda: "wrote" in t.status()), "x: reported")
    svg = files(".svg")
    ok = len(svg) == 1 and ET.parse(os.path.join(WORKDIR, svg[0])).getroot().tag.endswith("svg")
    check(ok and len(files(".ansi")) == 1, "x: valid SVG and ANSI written")

    t.press(b"?")
    check(t.until(lambda: has("sprinkle nutrients")), "?: help shown")
    t.press(b"\x1b")
    check(t.until(lambda: not has("sprinkle nutrients")), "esc: closes help first")
    t.press(b"h")
    check(t.until(lambda: has("sprinkle nutrients")), "h: help shown")
    t.press(b"h")
    t.until(lambda: not has("sprinkle nutrients"))
    t.press(b"q")
    left_cleanly(t, "q")


def test_quits():
    for key, label in ((b"\x1b", "esc"), (b"\x03", "ctrl-c")):
        t = Terminal(["--seed", "3"], 80, 24)
        t.until(lambda: "TIDEPOOL" in t.status())
        t.press(key)
        left_cleanly(t, label)
    t = Terminal(["--screensaver"], 100, 30)
    t.until(lambda: "TIDEPOOL" in t.status())
    check("populations" not in t.text(), "screensaver: no panels")
    t.press(b"z")
    left_cleanly(t, "screensaver, any key")


def test_panic():
    t = Terminal(["--panic-test"])
    left_cleanly(t, "panic", expect_zero=False)
    raw = t.raw.decode("utf-8", "replace")
    check("panic recovery test" in raw, "panic: message printed")
    check(
        raw.find("\x1b[?1049l") < raw.find("panic recovery test"),
        "panic: message printed after the screen was restored",
    )


def test_sizes():
    for cols, rows in ((80, 24), (120, 30), (220, 60)):
        t = Terminal(["--seed", "4"], cols, rows)
        check(t.until(lambda: "TIDEPOOL" in t.status()), f"{cols}x{rows}: drawn")
        t.pump(2.0 * SLOW)
        start = len(t.raw)
        t.pump(2.0)
        rate = (len(t.raw) - start) / 2.0 / 1024
        print(f"      {cols}x{rows}: {rate:.0f} KiB/s of terminal output")
        t.press(b"q")
        left_cleanly(t, f"{cols}x{rows}")
    t = Terminal(["--seed", "4"], 80, 24)
    t.until(lambda: "TIDEPOOL" in t.status())
    for cols, rows in ((160, 48), (40, 12), (10, 4), (220, 60), (80, 24)):
        t.set_size(cols, rows)
        os.kill(t.process.pid, signal.SIGWINCH)
        wanted = "TIDEPOOL" if cols >= 24 else None
        ok = t.until(lambda: (wanted or "Tidepool") in (t.status() if wanted else t.text()))
        check(ok, f"resize to {cols}x{rows}: repainted")
    t.press(b"q")
    left_cleanly(t, "after resizing")


def test_colours():
    cases = (
        ({"COLORTERM": "truecolor"}, [], "truecolor", r"\x1b\[[34]8;2;"),
        ({"COLORTERM": "", "TERM": "xterm-256color"}, [], "256 colours", r"\x1b\[[34]8;5;"),
        ({"COLORTERM": "", "TERM": "xterm"}, [], "16 colours", r"\x1b\[(3[0-7]|9[0-7])m"),
        ({"NO_COLOR": "1"}, [], "NO_COLOR", None),
        ({}, ["--colour", "16"], "--colour 16", r"\x1b\[(3[0-7]|9[0-7])m"),
    )
    patterns = [r"\x1b\[[34]8;2;", r"\x1b\[[34]8;5;", r"\x1b\[(3[0-7]|9[0-7])m"]
    for env, args, label, wanted in cases:
        t = Terminal(["--seed", "3"] + args, 100, 30, env)
        t.until(lambda: "TIDEPOOL" in t.status())
        t.pump(0.5)
        raw = t.raw.decode("utf-8", "replace")
        found = [p for p in patterns if re.search(p, raw)]
        check(found == ([wanted] if wanted else []), f"{label}: only its own escapes")
        t.press(b"q")
        left_cleanly(t, label)


def test_batch():
    run = lambda *a: subprocess.run([BINARY, *a], cwd=WORKDIR, capture_output=True, text=True, timeout=300)
    a = run("--headless", "--days", "2", "--json", "--seed", "9")
    b = run("--headless", "--days", "2", "--json", "--seed", "9")
    data = json.loads(a.stdout)
    check(a.stdout == b.stdout, "headless: identical for equal seeds")
    check(data["days"] == 2 and len(data["predators"]) == 2, "headless: JSON is complete")
    check(data["matter_error"] < 1e-9 and data["energy_error"] < 1e-9, "headless: ledgers close")
    check(run("--nonsense").returncode == 1, "unknown option is refused")
    check(run("missing.tpool", "--headless").returncode == 1, "missing save is refused")
    with open(os.path.join(WORKDIR, "bad.tpool"), "wb") as f:
        f.write(b"TPOOL garbage")
    check("cannot load" in run("bad.tpool", "--headless").stderr, "corrupt save is refused")
    check("interactive mode needs a terminal" in run().stderr, "pipe is refused")
    out = os.path.join(WORKDIR, "frame.svg")
    run("--render-svg", "360", "360", "1", "--out", out)
    root = ET.parse(out).getroot()
    check(root.get("width") == "360", "SVG export: valid and to size")
    for name in ("bad.tpool", "frame.svg"):
        os.remove(os.path.join(WORKDIR, name))


def main():
    shutil.rmtree(WORKDIR, ignore_errors=True)
    os.makedirs(WORKDIR)
    for test in (test_batch, test_keys, test_quits, test_panic, test_colours, test_sizes):
        test()
    print(f"{len(failures)} failures")
    for what in failures:
        print("  -", what)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
