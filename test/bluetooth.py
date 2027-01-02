"""Runs in the container that test/bluetooth makes."""

import glob, os, shutil, signal, socket, subprocess, sys, threading, time

from gamepad import Pad
from rom import rom

CARD = "/tmp/card"
YINZ = CARD + "/Yinz/arm64/yinz"
LOGS = CARD + "/Saves/Yinz"
KEPT = LOGS + "/bluetooth.conf"
POWER = "/sys/class/rkwifi/wifi_power"
REPORT = "/tmp/yinz/bluetooth.txt"
BUDS, GAMEPAD, STUBBORN = (f"AA:00:00:00:00:0{n}" for n in (1, 2, 5))


def read(path):
    return open(path, errors="replace").read() if os.path.exists(path) else ""


def fail(why):
    for log in ("/tmp/log", "/tmp/bluez.log", "/tmp/bluez.err", "/tmp/calls", REPORT, LOGS + "/retroarch.log"):
        print("==", log, read(log)[-3000:] or "missing")
    sys.exit("FAILED: " + why)


def wait_for(what, test, seconds=20):
    end = time.time() + seconds
    while not test():
        if time.time() > end:
            fail(what)
        time.sleep(0.05)


def bind(what, over):
    subprocess.run(["mount", "--rbind", what, over], check=True)


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "w").write(text)


def program(path, text):
    write(path, "#!/bin/sh\n" + text + "\n")
    os.chmod(path, 0o755)


def stand_in_sys():
    """The same /sys, but sleeping, modules and the radio are ordinary files."""
    for top in ("/sys", "/sys/class"):
        for name in os.listdir(top):
            made = f"/tmp{top}/{name}"
            if f"{top}/{name}" in ("/sys/class", "/sys/power", "/sys/module", "/sys/class/rfkill", "/sys/class/bluetooth"):
                os.makedirs(made, exist_ok=True)
            elif os.path.isdir(f"{top}/{name}"):
                os.makedirs(made)
                bind(f"{top}/{name}", made)
    write("/tmp" + POWER, "1")
    for name in ("power", "module", "class/bluetooth"):
        os.makedirs("/tmp/sys/" + name, exist_ok=True)
    write("/tmp/sys/class/rfkill/rfkill0/type", "bluetooth\n")
    write("/tmp/sys/class/rfkill/rfkill0/soft", "1")
    bind("/tmp/sys", "/sys")


powers = []


def chip():
    """The radio is there while the chip has power and a driver."""
    while True:
        now = read(POWER)
        if now and now != (powers or [""])[-1]:
            powers.append(now)
        there = os.path.isdir("/sys/class/bluetooth/hci0")
        should = now == "1" and os.path.isdir("/sys/module/rtk_btusb")
        if should and not there:
            os.mkdir("/sys/class/bluetooth/hci0")
        elif there and not should:
            os.rmdir("/sys/class/bluetooth/hci0")
        time.sleep(0.005)


def session(**settings):
    write(LOGS + "/settings.json", str(settings).replace("'", '"').replace("True", "true").replace("False", "false"))
    return subprocess.Popen([YINZ, "session", CARD], stdout=open("/tmp/log", "a"), stderr=subprocess.STDOUT,
                            start_new_session=True)


def tell(text):
    socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM).sendto(text.encode(), "/tmp/yinz/bluetooth.socket")


def standing(address):
    return next((line.split("\t")[2] for line in read(REPORT).splitlines()[1:] if line.startswith(address)), None)


def look_around():
    """As the open screen does, until what this returns is cleared."""
    on = threading.Event()
    on.set()

    def keep_on():
        while on.is_set():
            tell("look")
            time.sleep(1)
    threading.Thread(target=keep_on, daemon=True).start()
    return on


def stored():
    return [f for _, _, files in os.walk("/userdata") for f in files]


# Before anything else: never put the computer running this to sleep.
stand_in_sys()
if os.listdir("/sys/power") or read(POWER) != "1":
    sys.exit("FAILED: the stand-ins are not in place")
write("/tmp/cpuinfo", "CPU part : 0xd05")
bind("/tmp/cpuinfo", "/proc/cpuinfo")
threading.Thread(target=chip, daemon=True).start()

shutil.copytree("/zip", CARD)
write(CARD + "/Roms/GB/Test.gb", "")
open(CARD + "/Roms/GB/Test.gb", "wb").write(rom())
config = CARD + "/Yinz/flip.cfg"
text = read(config).replace('video_driver = "gl"', 'video_driver = "null"')
write(config, text.replace('audio_driver = "alsa"', 'audio_driver = "null"'))

# As on stock: a link to the handheld's own storage, which may be without the folder.
shutil.rmtree("/var/lib/bluetooth", ignore_errors=True)
os.makedirs("/userdata/cfg")
os.symlink("/userdata/bluetooth", "/var/lib/bluetooth")
program("/etc/init.d/S40bluetooth", """case $1 in
start) setsid python3 /test/bluez.py < /dev/null 2>> /tmp/bluez.err & ;;
stop) pkill -f '^python3 /test/bluez.py'; echo stopped >> /tmp/bluez.log ;;
esac""")
program("/usr/local/bin/insmod", 'echo "insmod $*" >> /tmp/calls; mkdir /sys/module/rtk_btusb')
program("/usr/local/bin/hciconfig", 'echo "hciconfig $*" >> /tmp/calls')
program("/usr/local/bin/bluealsa", 'echo "bluealsa $*" >> /tmp/calls; exec sleep 100000')
program("/usr/local/bin/amixer", """[ "$1" = -D ] || { cat > /dev/null; exit; }
[ "$ALSA_CONFIG_PATH" = /usr/share/alsa/alsa.conf:/tmp/yinz/asound.conf ] || exit 1
[ -f /tmp/a2dp ] || exit 0
case $3 in
controls) echo "numid=2,iface=MIXER,name='Steel City Buds - A2DP Playback Switch'"
	echo "numid=1,iface=MIXER,name='Steel City Buds - A2DP Playback Volume'" ;;
*) echo "amixer $*" >> /tmp/calls ;;
esac""")
os.environ["PATH"] = "/usr/local/bin:" + os.environ["PATH"]
os.makedirs("/run/dbus", exist_ok=True)
subprocess.run(["dbus-daemon", "--system", "--fork"], check=True)
pad = Pad()
time.sleep(0.5)

# The power of the chip that both share, whichever of them is on.
for wifi, bluetooth in ((False, False), (True, False), (True, True), (False, True)):
    started = session(wifi=wifi, bluetooth=bluetooth)
    started.wait(30)  # without a screen it gives up, but leaves these on
    if (read(POWER) == "1") != (wifi or bluetooth):
        fail(f"power {read(POWER)} with wifi {wifi} and bluetooth {bluetooth}")
    if os.path.exists("/tmp/yinz/bluetooth.pid") != bluetooth:
        fail(f"bluetooth is on or off against its setting, {bluetooth}")
    for pid in glob.glob("/tmp/yinz/*.pid"):
        os.killpg(int(read(pid)), signal.SIGKILL)
subprocess.run(["/etc/init.d/S40bluetooth", "stop"])

# During a game: look around, pair, refuse, connect.
write(LOGS + "/playing", "GB/Test.gb")
playing = session(wifi=False, bluetooth=True)
wait_for("the radio to go on", lambda: read(REPORT).startswith("on"))
if read("/sys/class/rfkill/rfkill0/soft") != "0":
    fail("the radio is still blocked")
looking = look_around()
wait_for("devices nearby", lambda: standing(BUDS) == standing(GAMEPAD) == standing(STUBBORN) == "new")
if len(read(REPORT).splitlines()) != 4:
    fail("a phone or something without a name is listed")
tell("connect " + STUBBORN)
wait_for("a refusal", lambda: standing(STUBBORN) == "failed")
tell("connect " + BUDS)
wait_for("connecting to show", lambda: standing(BUDS) == "connecting")
wait_for("headphones", lambda: standing(BUDS) == "connected")
if BUDS not in read("/tmp/yinz/asound.conf"):
    fail("sound does not go to the headphones")
# The real ALSA reads those settings, as far as the plugins that stock has and this doesn't.
both = dict(os.environ, ALSA_CONFIG_PATH="/usr/share/alsa/alsa.conf:/tmp/yinz/asound.conf")
for command, plugin in ((["/usr/bin/amixer", "-D", "yinz", "controls"], "ctl"), (["/usr/bin/aplay", "/dev/zero"], "pcm")):
    said = subprocess.run(command, env=both, capture_output=True, text=True).stderr
    if f"libasound_module_{plugin}_bluealsa.so" not in said:
        fail(f"ALSA did not look for the {plugin} plugin: {said}")
wait_for("their volume", lambda: "cset numid=1 50%" in read("/tmp/calls"))
pad.press(1, 115)
wait_for("the volume keys", lambda: "cset numid=1 55%" in read("/tmp/calls"))
wait_for("the pairing on the card", lambda: f"/{BUDS}/info" in read(KEPT))
looking.clear()
wait_for("looking around to end", lambda: read("/tmp/bluez.log").rstrip().endswith("flip: Discovering False"))

# Sleep cuts the power, and the headphones are called again after it.
powers.clear()
before = len(read("/tmp/bluez.log"))
pad.press(1, 116)
wait_for("the power to go and come back", lambda: powers[-2:] == ["0", "1"])
since = lambda: read("/tmp/bluez.log")[before:]
wait_for("headphones after sleep", lambda: "connect Steel City Buds" in since() and standing(BUDS) == "connected", 30)
if since().find("flip: Powered False") > since().find("stopped") or "flip: Powered False" not in since():
    fail("they were not told goodbye")
if playing.poll() is not None:
    fail("the game did not survive")
if stored() or os.path.exists("/userdata/bluetooth"):
    fail(f"written to the handheld's own storage: {os.listdir('/userdata')}")
pad.press(1, 316)
playing.wait(40)

# A game started now plays in the headphones, with the controller.
looking = look_around()
wait_for("the controller nearby", lambda: standing(GAMEPAD) == "new")
tell("connect " + GAMEPAD)
wait_for("the controller", lambda: standing(GAMEPAD) == "connected")
looking.clear()
if standing(BUDS) != "connected":
    fail("the controller sent the headphones away")
for file in glob.glob(CARD + "/Saves/*/GB/Test.*"):
    os.remove(file)
game = subprocess.Popen([YINZ, "play", CARD, "GB/Test.gb"], stdout=open("/tmp/log", "a"), stderr=subprocess.STDOUT)
time.sleep(3)
running = [p for p in glob.glob("/proc/[0-9]*") if "arm64/retroarch" in read(p + "/cmdline")]
if not running or "ALSA_CONFIG_PATH=/usr/share/alsa/alsa.conf:/tmp/yinz/asound.conf" not in read(running[0] + "/environ"):
    fail("RetroArch was not told about the headphones")
if "controller.cfg" in read(running[0] + "/cmdline"):
    fail("a controller that isn't there")
second = Pad(b"Game Pad Pro")  # comes during the game: its Menu button works
time.sleep(2)
second.press(1, 316)
if game.wait(10):
    fail("the controller's Menu button did not end the game")
game = subprocess.Popen([YINZ, "play", CARD, "GB/Test.gb"], stdout=open("/tmp/log", "a"), stderr=subprocess.STDOUT)
time.sleep(3)
for press in ((1, 305), (1, 315), (3, 17, -1)):  # A, Start, Up
    second.press(*press)
pad.press(1, 304)  # B on the handheld, which should do nothing now
os.close(second.fd)  # switched off
time.sleep(1)
pad.press(1, 316)
if game.wait(10):
    fail("the handheld's own Menu button did not end the game")
seen = open(CARD + "/Saves/Games/GB/Test.srm", "rb").read()[:2]
if seen != bytes([0b1001, 0b0100]):
    fail(f"pressed A, Start and Up on the controller but the game saw {seen.hex()}")

# Other ways to let go.
tell("disconnect " + BUDS)
wait_for("disconnecting", lambda: standing(BUDS) == "saved" and BUDS not in read("/tmp/yinz/asound.conf"))
tell("forget " + BUDS)
wait_for("forgetting", lambda: BUDS not in read(KEPT) and GAMEPAD in read(KEPT))
os.rmdir("/sys/module/rtk_btusb")
wait_for("a radio that went away", lambda: read(REPORT).startswith("failed"))

print("ok: power, pairing, refusing, sound, volume, sleep, a controller, forgetting")
