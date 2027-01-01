"""A pretend Miyoo Mini, and for a moment a Mini Plus. See handheld.py."""

import fcntl, os, shutil, socket, subprocess, time

from handheld import *

os.makedirs("/customer/app")
shutil.copytree("/usr/arm-linux-gnueabihf/lib", "/config/lib", symlinks=True)
os.symlink("/config/lib/ld-linux-armhf.so.3", "/lib/ld-linux-armhf.so.3")
for name in ("common", "sys", "gfx", "ao"):
    library(f"/config/lib/libmi_{name}.so", f"-DLIB_{name}")
os.makedirs("/dev/input", exist_ok=True)
open("/dev/fb0", "wb").write(bytes(SIZE * 3))
open(BUTTONS, "w").close()
for name in ("reboot", "poweroff"):
    open("/usr/local/sbin/" + name, "w").write(f"#!/bin/sh\necho {name} > /tmp/off\n")
    os.chmod("/usr/local/sbin/" + name, 0o755)
make_card()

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
send(1, 1)  # Menu with right, for a Mini without volume keys
press(106, 0.1)
send(1, 0)
wait_for("the volume with Menu", lambda: '"volume": 12' in read(CARD + "/Saves/Yinz/settings.json"))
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
check_saved(game)

# Go on with a game after switching off, and switch off again.
open(CARD + "/Saves/Yinz/playing", "w").write("GB/Test.gb")
game = start("session", CARD)
if read("/tmp/loudness") != "-9":
    fail(f"the game started at {read('/tmp/loudness')} dB")
press(116, 2.6)
wait_for("switching off", lambda: read("/tmp/off") == "reboot\n", 25)
if read(CARD + "/Saves/Yinz/playing") != "GB/Test.gb":
    fail("switching off should note the game")
os.killpg(game.pid, 9)

# Left asleep for too long: it saves, notes the game and switches off by itself.
for file in ("/tmp/off", CARD + "/Saves/States/GB/Test.state.auto"):
    os.remove(file)
open(CARD + "/Saves/Yinz/playing", "w").write("GB/Test.gb")
os.environ["YINZ_NAP_SECONDS"] = "3"
game = start("session", CARD)
press(116)
wait_for("the nap", lambda: retroarch() == "T")
wait_for("switching off after a long nap", lambda: read("/tmp/off") == "reboot\n", 25)
if read(CARD + "/Saves/Yinz/playing") != "GB/Test.gb" or not os.path.exists(CARD + "/Saves/States/GB/Test.state.auto"):
    fail("a long nap should save and note the game")
if read("/tmp/yinz/volume") != "-60":
    fail("it should be silent while it saves")
os.killpg(game.pid, 9)

# The same, but a Mini Plus: its own programs for the Wi-Fi chip are used. What
# follows after that is the same as on the Flip, see test/wifi.
for name in ("axp_test", "wpa_supplicant"):
    open("/customer/app/" + name, "w").write(
        f'#!/bin/sh\necho "{name} $1 $LD_LIBRARY_PATH" >> /tmp/wifi\n[ "$1" = wifion ] || [ "$1" = wifioff ] || exec sleep 60\n')
    os.chmod("/customer/app/" + name, 0o755)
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
if used != [["insmod", CARD + "/Yinz/mini/8188fu.ko"], ["axp_test", "wifion"], ["wpa_supplicant", "-Dnl80211,wext"]]:
    fail(f"Wi-Fi was started with {used}")
if read("/tmp/wifi").count("/config/lib:/customer/lib:/lib") != 2:
    fail("the handheld's programs need its libraries")
print("ok: starting, buttons, picture, sound, volume, naps, emulator menu, saving, switching off, Wi-Fi")
