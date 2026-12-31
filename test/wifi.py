"""Runs in the container that test/wifi makes."""

import os, shutil, signal, subprocess, sys, time

CARD = "/tmp/card"
KEEPER = [CARD + "/Yinz/arm64/yinz", "wifi", CARD]
STATE = "/tmp/state"  # what the stand-in says when asked

# Answers like wpa_supplicant, on the same kind of socket.
STAND_IN = """#!/usr/bin/python3
import os, socket
os.makedirs("/tmp/yinz/wpa")
s = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
s.bind("/tmp/yinz/wpa/wlan0")
open("/tmp/started", "a").write("x")
while True:
    question, who = s.recvfrom(4096)
    s.sendto(open("/tmp/state").read().encode() if question == b"STATUS" else b"OK\\n", who)
"""


def run(*command):
    return subprocess.run(command, capture_output=True, text=True).stdout


def fail(why):
    for log in ("/tmp/log", CARD + "/Saves/Yinz/wifi.log"):
        print(log, open(log).read() if os.path.exists(log) else "missing")
    sys.exit("FAILED: " + why)


def wait_for(what, test, seconds=12):
    end = time.time() + seconds
    while not test():
        if time.time() > end:
            fail(what)
        time.sleep(0.1)


def say(text):
    open(STATE + ".new", "w").write(text)
    os.rename(STATE + ".new", STATE)


def address():
    parts = run("ip", "-4", "-o", "addr", "show", "wlan0").split()
    return parts[3] if parts else None


shutil.copytree("/zip", CARD)
os.makedirs(CARD + "/Saves/Yinz")
os.makedirs("/tmp/yinz")
run("ip", "link", "add", "wlan0", "type", "veth", "peer", "name", "router")
run("ip", "addr", "add", "10.7.0.1/24", "dev", "router")
run("ip", "link", "set", "router", "up")
run("ip", "link", "set", "wlan0", "up")

# Our file, as in wifi.rs's test, against the real program.
names = ["Home", 'The "Best" \\ here', "Café ☕"]
passwords = ["pierogies", ' "quoted" \\#psk="}', None]
conf = "ctrl_interface=/tmp/yinz/wpa\n"
for name, password in zip(names, passwords):
    secret = f'psk="{password}"' if password else "key_mgmt=NONE"
    conf += f"\n# {name}\nnetwork={{\n\tssid={name.encode().hex()}\n\t{secret}\n\tpriority=1\n}}\n"
open(CARD + "/Saves/Yinz/wifi.conf", "w").write(conf)
real = subprocess.Popen(["wpa_supplicant", "-Dwired", "-iwlan0", "-c", CARD + "/Saves/Yinz/wifi.conf"],
                        stdout=open("/tmp/log", "w"), stderr=subprocess.STDOUT)
wait_for("the real wpa_supplicant to start", lambda: os.path.exists("/tmp/yinz/wpa/wlan0"))
listed = run("wpa_cli", "-p", "/tmp/yinz/wpa", "-i", "wlan0", "list_networks").splitlines()[1:]
if [line.split("\t")[1] for line in listed] != ["Home", 'The \\"Best\\" \\\\ here', "Caf\\xc3\\xa9 \\xe2\\x98\\x95"]:
    fail(f"networks were read as {listed}")
real.terminate()
real.wait()

# From here a stand-in answers instead.
shutil.rmtree("/tmp/yinz/wpa", ignore_errors=True)
open("/usr/local/bin/wpa_supplicant", "w").write(STAND_IN)
os.chmod("/usr/local/bin/wpa_supplicant", 0o755)
os.environ["PATH"] = "/usr/local/bin:" + os.environ["PATH"]
open("/tmp/udhcpd.conf", "w").write(
    "start 10.7.0.50\nend 10.7.0.60\ninterface router\nlease_file /tmp/leases\n"
    "option subnet 255.255.255.0\noption router 10.7.0.9\n")
open("/tmp/leases", "w")
subprocess.Popen(["udhcpd", "-f", "/tmp/udhcpd.conf"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

say("wpa_state=SCANNING\n")
keeper = subprocess.Popen(KEEPER, stdout=open("/tmp/log", "w"), stderr=subprocess.STDOUT, start_new_session=True)
wait_for("wpa_supplicant to be started", lambda: os.path.exists("/tmp/started"))
time.sleep(1.5)
if address():
    fail("an address without a network")
say("wpa_state=COMPLETED\nssid=Home\n")
wait_for("an address", lambda: (address() or "").startswith("10.7.0.5"))
wait_for("a way out", lambda: "default via 10.7.0.9" in run("ip", "route"))
say(f"wpa_state=COMPLETED\nssid=Home\nip_address={address().split('/')[0]}\n")
wait_for("the clock to be tried", lambda: "no time from the internet yet" in open("/tmp/log").read(), 20)
say("wpa_state=DISCONNECTED\n")
wait_for("the address to go", lambda: not address())
if "udhcpc" in run("ps", "-A"):
    fail("udhcpc runs without a network")
say("wpa_state=COMPLETED\nssid=Other\n")
wait_for("an address on another network", address)

# It is started again if it stops, and everything goes when Wi-Fi does.
run("pkill", "-f", "bin/wpa_supplicant")
wait_for("wpa_supplicant to be started again", lambda: open("/tmp/started").read() == "xx")
os.killpg(keeper.pid, signal.SIGTERM)
keeper.wait()


def left():
    found = []
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            line = open(f"/proc/{pid}/cmdline").read().replace("\0", " ")
        except OSError:
            continue
        if "wpa_supplicant" in line or "udhcpc " in line:
            found.append(line)
    return found


wait_for("nothing to be left running", lambda: not left())
if os.path.exists("/etc/resolv.conf") and "10.7" in open("/etc/resolv.conf").read():
    fail("the handheld's own files were changed")
print("ok: networks read, addresses, moving between networks, starting again, stopping")
