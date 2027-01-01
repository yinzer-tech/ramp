"""What test/mini.py and test/a30.py share: they run in the 32-bit build container,
made to look like a handheld, with the real program, RetroArch and our drivers.
The handheld's own libraries, screen and buttons are stand-ins (mini-chip.c and
ordinary files)."""

import glob, os, shutil, struct, subprocess, sys, time

from rom import rom

SIDEWAYS = False
CHIP = "/config/lib/libmi_sys.so"  # the stand-in for the screen's driver
CARD = "/tmp/card"
BUTTONS = "/dev/input/event0"
SIZE = 640 * 480 * 4


def fail(why):
    for log in ("log.txt", "retroarch.log"):
        print(read(f"{CARD}/Saves/Yinz/{log}")[-5000:])
    sys.exit("FAILED: " + why)


def read(path):
    return open(path, errors="replace").read() if os.path.exists(path) else ""


def wait_for(what, test, seconds=15):
    end = time.time() + seconds
    while not test():
        if time.time() > end:
            fail(what)
        time.sleep(0.1)


def send(code, down):
    with open(BUTTONS, "ab") as f:
        f.write(struct.pack("<iiHHi", 0, 0, 1, code, down) + struct.pack("<iiHHi", 0, 0, 0, 0, 0))


def press(code, seconds=0.3):
    send(code, 1)
    time.sleep(seconds)
    send(code, 0)
    time.sleep(0.3)


def picture(name):
    """What is on the screen, the right way up. Kept if there is somewhere to."""
    page = int(read("/tmp/shown") or 0)
    raw = open("/dev/fb0", "rb").read()[page * SIZE:][:SIZE]
    # Where each point that the player sees is.
    at = (lambda x, y: (639 - x) * 480 + y) if SIDEWAYS else (lambda x, y: (479 - y) * 640 + 639 - x)
    rows = b"".join(raw[at(x, y) * 4:][:3][::-1] for y in range(480) for x in range(640))
    if os.path.isdir("/pictures"):
        open(f"/pictures/{name}.ppm", "wb").write(b"P6 640 480 255\n" + rows)
    return rows


def retroarch():
    """Its process, and whether that is running (S or R) or stopped (T)."""
    for stat in glob.glob("/proc/[0-9]*/stat"):
        folder = os.path.dirname(stat)
        if "arm32/retroarch" in read(folder + "/cmdline"):
            return read(stat).rsplit(")", 1)[-1].split()[0]


def start(*args):
    open(BUTTONS, "w").close()
    shutil.rmtree("/tmp/yinz", ignore_errors=True)
    env = dict(os.environ, LD_PRELOAD=CHIP)
    os.makedirs("/tmp/yinz", exist_ok=True)
    game = subprocess.Popen([CARD + "/Yinz/arm32/yinz", *args], env=env, stderr=subprocess.STDOUT,
                            stdout=open(CARD + "/Saves/Yinz/log.txt", "w"), start_new_session=True)
    time.sleep(6)
    return game


def library(name, *how):
    subprocess.run(["arm-linux-gnueabihf-gcc", "-shared", "-fPIC", "-O2", "-w", *how, "-o", name,
                    "/test/mini-chip.c", "-ldl"], check=True)


def program(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "w").write("#!/bin/sh\n" + text + "\n")
    os.chmod(path, 0o755)


def make_card():
    program("/usr/local/sbin/uname", "echo armv7l")
    shutil.copytree("/zip", CARD)
    os.makedirs(CARD + "/Saves/Yinz")
    open(CARD + "/Roms/GB/Test.gb", "wb").write(rom())


def check_saved(game):
    """Tapping Menu ends the game, with everything saved and the buttons seen."""
    press(1)
    try:
        if game.wait(20):
            fail("the game ended with an error")
    except subprocess.TimeoutExpired:
        fail("tapping Menu did not end the game")
    save, state = CARD + "/Saves/Games/GB/Test.srm", CARD + "/Saves/States/GB/Test.state.auto"
    for file in (save, state, state + ".png"):
        if not os.path.exists(file):
            fail("missing " + file)
    seen = open(save, "rb").read()[:2]
    if seen != bytes([0b1001, 0b0100]):
        fail(f"pressed A, Start and Up but the game saw {seen.hex()}")
