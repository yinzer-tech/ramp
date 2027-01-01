"""Runs in the 32-bit build container, made to look like a Miyoo Mini: the real
program, RetroArch and our drivers for it. The Mini's own libraries, its screen
and its buttons are stand-ins (mini-chip.c and two ordinary files)."""

import fcntl, glob, os, shutil, socket, struct, subprocess, sys, time

from rom import rom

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
    rows = b"".join(bytes(b for x in range(639, -1, -1) for b in raw[(y * 640 + x) * 4:][:3][::-1])
                    for y in range(479, -1, -1))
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
    env = dict(os.environ, LD_PRELOAD="/config/lib/libmi_sys.so")
    os.makedirs("/tmp/yinz", exist_ok=True)
    game = subprocess.Popen([CARD + "/Yinz/arm32/yinz", *args], env=env, stderr=subprocess.STDOUT,
                            stdout=open(CARD + "/Saves/Yinz/log.txt", "w"), start_new_session=True)
    time.sleep(6)
    return game


os.makedirs("/customer/app")
shutil.copytree("/usr/arm-linux-gnueabihf/lib", "/config/lib", symlinks=True)
os.symlink("/config/lib/ld-linux-armhf.so.3", "/lib/ld-linux-armhf.so.3")
for name in ("common", "sys", "gfx", "ao"):
    subprocess.run(["arm-linux-gnueabihf-gcc", "-shared", "-fPIC", "-O2", "-w", f"-DLIB_{name}", "-o",
                    f"/config/lib/libmi_{name}.so", "/test/mini-chip.c", "-ldl"], check=True)
os.makedirs("/dev/input", exist_ok=True)
open("/dev/fb0", "wb").write(bytes(SIZE * 3))
open(BUTTONS, "w").close()
for name in ("reboot", "poweroff"):
    open("/usr/local/sbin/" + name, "w").write(f"#!/bin/sh\necho {name} > /tmp/off\n")
    os.chmod("/usr/local/sbin/" + name, 0o755)
shutil.copytree("/zip", CARD)
os.makedirs(CARD + "/Saves/Yinz")
open(CARD + "/Roms/GB/Test.gb", "wb").write(rom())

# Started as stock does. The stand-in screen is no use to our own menu, so this
# is also what happens when that can't open.
open("/customer/app/MainUI", "w").write("#!/bin/sh\necho stock > /tmp/ended\n")
os.chmod("/customer/app/MainUI", 0o755)
subprocess.run([CARD + "/.tmp_update/updater"], timeout=60)
log = read(CARD + "/Saves/Yinz/log.txt")
if "on a Miyoo Mini\n" not in log or log.count("The menu ended by itself") != 3 or read("/tmp/ended") != "stock\n":
    fail("starting the card")

# Play: buttons, picture and sound.
game = start("play", CARD, "GB/Test.gb")
if game.poll() is not None:
    fail("the game did not stay open")
for code in (57, 28, 103):  # A, Start, Up
    press(code)
if not any(picture("game")):
    fail("the screen is black")
if not os.path.exists("/tmp/blitted"):
    fail("the 2D engine was not used")
before = len(read("/tmp/sound").splitlines())
time.sleep(1)
if len(read("/tmp/sound").splitlines()) - before < 5:
    fail("no sound")
send(115, 1)  # volume up
time.sleep(0.1)
send(115, 0)
wait_for("the volume", lambda: '"volume": 11' in read(CARD + "/Saves/Yinz/settings.json"))
time.sleep(1)
if picture("message")[(470 * 640 + 630) * 3:][:3] != b"\x10\x10\x10":
    fail("no message at the bottom of the screen")
press(116)
wait_for("the game should stop while the Mini naps", lambda: retroarch() == "T")
time.sleep(1.5)
if retroarch() != "T":
    fail("it woke by itself")
press(116)
wait_for("the game should go on after the nap", lambda: retroarch() in ("S", "R"))
time.sleep(1.5)
press(1, 1)  # hold Menu
time.sleep(1)
menu = picture("menu")
if len(set(menu[i:i + 3] for i in range(0, len(menu), 3))) < 3:
    fail("the emulator's menu did not open")
press(1, 1)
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

# Go on with a game after switching off, and switch off again.
open(CARD + "/Saves/Yinz/playing", "w").write("GB/Test.gb")
game = start("session", CARD)
if read("/tmp/loudness") != "-11":
    fail(f"the game started at {read('/tmp/loudness')} dB")
press(116, 2.6)
wait_for("switching off", lambda: read("/tmp/off") == "reboot\n", 25)
if read(CARD + "/Saves/Yinz/playing") != "GB/Test.gb":
    fail("switching off should note the game")
os.killpg(game.pid, 9)

# The same, but a Mini Plus: its own programs for the Wi-Fi chip are used. What
# follows after that is the same as on the Flip, see test/wifi.
for name in ("axp_test", "wpa_supplicant"):
    open("/customer/app/" + name, "w").write(
        f'#!/bin/sh\necho "{name} $1 $LD_LIBRARY_PATH" >> /tmp/wifi\n[ "$1" = wifion ] || [ "$1" = wifioff ] || exec sleep 60\n')
    os.chmod("/customer/app/" + name, 0o755)
os.makedirs("/config/wifi")
open("/config/wifi/8188fu.ko", "w").close()
open("/usr/local/sbin/insmod", "w").write(
    "#!/bin/sh\necho insmod $1 >> /tmp/wifi\n")
open("/usr/local/sbin/ifconfig", "w").write("#!/bin/sh\n")
for name in ("insmod", "ifconfig"):
    os.chmod("/usr/local/sbin/" + name, 0o755)
# A network bridge with that name stands in for the radio.
fcntl.ioctl(socket.socket(), 0x89A0, b"wlan0\0")
keeper = start("wifi", CARD)
used = [line.split(" ")[:2] for line in read("/tmp/wifi").splitlines()]
os.killpg(keeper.pid, 9)
if used != [["insmod", "/config/wifi/8188fu.ko"], ["axp_test", "wifion"], ["wpa_supplicant", "-Dnl80211,wext"]]:
    fail(f"Wi-Fi was started with {used}")
if read("/tmp/wifi").count("/config/lib:/customer/lib:/lib") != 2:
    fail("the handheld's programs need its libraries")
print("ok: starting, buttons, picture, sound, volume, nap, emulator menu, saving, switching off, Wi-Fi")
