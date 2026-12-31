"""Runs in the build container: a pretend Flip gamepad and a tiny Game Boy game,
to try the real program, RetroArch and settings together. No screen or sound."""

import fcntl, os, shutil, struct, subprocess, sys, time

CARD = "/tmp/card"


def rom():
    """Writes to its save memory which buttons it has seen, over and over."""
    code = bytes([
        0x3E, 0x0A, 0xEA, 0x00, 0x00,  # switch the save memory on
        0xAF, 0xEA, 0x00, 0xA0, 0xEA, 0x01, 0xA0,  # nothing seen yet
        # 015C: buttons
        0x3E, 0x10, 0xE0, 0x00, 0xF0, 0x00, 0xF0, 0x00, 0x2F, 0xE6, 0x0F, 0x21, 0x00, 0xA0, 0xB6, 0x77,
        # directions
        0x3E, 0x20, 0xE0, 0x00, 0xF0, 0x00, 0xF0, 0x00, 0x2F, 0xE6, 0x0F, 0x21, 0x01, 0xA0, 0xB6, 0x77,
        0xC3, 0x5C, 0x01,
    ])
    rom = bytearray(0x8000)
    rom[0x100:0x104] = bytes([0x00, 0xC3, 0x50, 0x01])
    rom[0x134:0x138] = b"TEST"
    rom[0x147], rom[0x149] = 0x03, 0x02  # a cartridge with a battery and 8 KB
    rom[0x150:0x150 + len(code)] = code
    rom[0x14D] = -sum(b + 1 for b in rom[0x134:0x14D]) & 0xFF
    return bytes(rom)


class Pad:
    def __init__(self):
        self.fd = os.open("/dev/uinput", os.O_WRONLY)
        for kind in (1, 3):
            fcntl.ioctl(self.fd, 0x40045564, kind)
        for key in (304, 305, 307, 308, 310, 311, 314, 315, 316, 317, 318, 114, 115, 116):
            fcntl.ioctl(self.fd, 0x40045565, key)
        low, high = [0] * 64, [0] * 64
        for axis in (0, 1, 2, 3, 4, 5, 16, 17):
            fcntl.ioctl(self.fd, 0x40045567, axis)
            high[axis] = 255 if axis in (2, 5) else 1 if axis > 5 else 32767
            low[axis] = 0 if axis in (2, 5) else -high[axis]
        ids = struct.pack("80sHHHHI", b"MIYOO Player1", 3, 0x045E, 0x028E, 0x0110, 0)
        os.write(self.fd, ids + struct.pack("256i", *high, *low, *([0] * 128)))
        fcntl.ioctl(self.fd, 0x5501)
        # Nothing in a container makes the device file, so make it here.
        name = fcntl.ioctl(self.fd, 0x8040552C, bytes(64)).rstrip(b"\0").decode()
        event = next(f for f in os.listdir(f"/sys/class/input/{name}") if f.startswith("event"))
        numbers = open(f"/sys/class/input/{event}/dev").read().split(":")
        os.makedirs("/dev/input", exist_ok=True)
        if not os.path.exists(f"/dev/input/{event}"):
            os.mknod(f"/dev/input/{event}", 0o20666, os.makedev(*map(int, numbers)))

    def send(self, kind, code, value):
        os.write(self.fd, struct.pack("qqHHi", 0, 0, kind, code, value) + struct.pack("qqHHi", 0, 0, 0, 0, 0))

    def press(self, kind, code, value=1, seconds=0.15):
        self.send(kind, code, value)
        time.sleep(seconds)
        self.send(kind, code, 0)
        time.sleep(0.15)


def fail(why):
    log = CARD + "/Saves/Yinz/retroarch.log"
    print(open(log, errors="replace").read()[-6000:] if os.path.exists(log) else "no log")
    sys.exit("FAILED: " + why)


def bind(what, over):
    subprocess.run(["mount", "--rbind", what, over], check=True)


def stand_in(path):
    """Put a harmless file where the program would reach the real machine."""
    fake = "/tmp/fake" + path
    os.makedirs(os.path.dirname(fake), exist_ok=True)
    open(fake, "w").write("fake")
    bind(fake, path)
    return fake


def stand_in_sys():
    """The same /sys, but sleeping only writes to an ordinary folder."""
    os.makedirs("/tmp/sys/power")
    for name in os.listdir("/sys"):
        if name != "power" and os.path.isdir("/sys/" + name):
            os.mkdir("/tmp/sys/" + name)
            bind("/sys/" + name, "/tmp/sys/" + name)
    bind("/tmp/sys", "/sys")
    return "/tmp/sys/power"


def wait_for(what, test, seconds=8):
    end = time.time() + seconds
    while not test():
        if time.time() > end:
            fail(what)
        time.sleep(0.1)


def read(path):
    return open(path).read() if os.path.exists(path) else ""


def play(pad, presses):
    game = subprocess.Popen([CARD + "/Yinz/arm64/yinz", "play", CARD, "GB/Test.gb"])
    time.sleep(3)
    if game.poll() is not None:
        fail("the game did not stay open")
    for press in presses:
        pad.press(*press)
    pad.press(1, 316, seconds=0.9)  # hold Menu: the emulator's menu
    if game.poll() is not None:
        fail("holding Menu ended the game")
    pad.press(1, 316, seconds=0.9)
    pad.press(1, 316)  # tap Menu: leave
    try:
        if game.wait(8):
            fail("the game ended with an error")
    except subprocess.TimeoutExpired:
        fail("tapping Menu did not end the game")


# Before anything else: never put the computer running this to sleep or off.
power = stand_in_sys()
sysrq = stand_in("/proc/sysrq-trigger")
if os.listdir("/sys/power") or read("/proc/sysrq-trigger") != "fake":
    sys.exit("FAILED: the stand-ins are not in place")
stand_in("/proc/cpuinfo")
open("/proc/cpuinfo", "w").write("CPU part : 0xd05")
open("/bin/poweroff", "w").write("#!/bin/sh\necho off > /tmp/off\n")
os.chmod("/bin/poweroff", 0o755)

shutil.copytree("/zip", CARD)
os.makedirs(CARD + "/Roms/GB", exist_ok=True)
open(CARD + "/Roms/GB/Test.gb", "wb").write(rom())
config = CARD + "/Yinz/retroarch.cfg"
text = open(config).read().replace('video_driver = "gl"', 'video_driver = "null"')
open(config, "w").write(text.replace('audio_driver = "alsa"', 'audio_driver = "null"'))
before = set(os.listdir(CARD))
pad = Pad()
time.sleep(0.5)

play(pad, [(1, 305), (1, 315), (3, 17, -1)])  # A, Start, Up
save = CARD + "/Saves/Games/GB/Test.srm"
state = CARD + "/Saves/States/GB/Test.state.auto"
for file in (save, state, state + ".png"):
    if not os.path.exists(file):
        print(subprocess.run(["find", CARD + "/Saves"], capture_output=True, text=True).stdout)
        fail("missing " + file)
seen = open(save, "rb").read()[:2]
# Game Boy bits: A 1, B 2, Select 4, Start 8; Right 1, Left 2, Up 4, Down 8.
if seen != bytes([0b1001, 0b0100]):
    fail(f"pressed A, Start and Up but the game saw {seen.hex()}")

play(pad, [(1, 304), (1, 314), (3, 17, 1), (3, 16, -1), (3, 16, 1)])  # the rest
seen = open(save, "rb").read()[:2]
if seen != bytes([0b1111, 0b1111]):
    fail(f"the second game should have carried on from the first, but saw {seen.hex()}")
if extra := set(os.listdir(CARD)) - before - {"Saves"}:
    fail(f"left on the card: {extra}")

# Volume and brightness, sleeping, then switching off in the middle of a game.
settings = CARD + "/Saves/Yinz/settings.json"
playing = CARD + "/Saves/Yinz/playing"
os.remove(state)
game = subprocess.Popen([CARD + "/Yinz/arm64/yinz", "session", CARD], start_new_session=True)
wait_for("without a note the menu should be tried", lambda: game.poll() is not None)
open(playing, "w").write("GB/Test.gb")
game = subprocess.Popen([CARD + "/Yinz/arm64/yinz", "session", CARD], start_new_session=True)
time.sleep(3)
if os.path.exists(playing):
    fail("the note should be gone until the game has run for a while")
pad.press(1, 115)
pad.send(1, 316, 1)
pad.press(1, 114)
pad.send(1, 316, 0)
wait_for("the volume keys", lambda: '"volume": 11' in read(settings) and '"brightness": 6' in read(settings))
pad.press(1, 116)
wait_for("sleep", lambda: read(power + "/state") == "mem" and read(power + "/mem_sleep") == "deep")
time.sleep(1.2)
wait_for("a note after ten seconds", lambda: read(playing) == "GB/Test.gb", 12)
if game.poll() is not None or os.path.exists(state):
    fail("Menu with a volume key, or sleeping, ended the game")
pad.press(1, 116, seconds=2.2)
wait_for("switching off", lambda: os.path.exists("/tmp/off"))
if read(sysrq) != "u":
    fail("the card was not made read-only")
if read(playing) != "GB/Test.gb" or not os.path.exists(state):
    fail("switching off should save the game and note it")
os.killpg(game.pid, 9)

# A save newer than the last spot, as after losing power, must win.
os.utime(state, (time.time() - 100, time.time() - 100))
open(save, "r+b").write(bytes([0x55, 0x55]))
play(pad, [])
if not os.path.exists(CARD + "/Saves/States/GB/Test.state.before"):
    fail("the older spot should have been set aside")
if os.path.exists(playing):
    fail("leaving with Menu should not leave a note")
print("ok: buttons, saving, carrying on, volume, sleep, switching off, losing power")
