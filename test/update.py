"""Updates on FAT32 cards. See test/update.

Losing power: the program is killed at one step, and the card's image is copied
at once. What was not written to the card yet is missing from the copy, as it
would be from a real card."""

import atexit, filecmp, os, shutil, subprocess, sys, zipfile

# A disk of its own for each part: picking any free one goes wrong side by side.
part = sys.argv[1]
number = int(os.environ.get("DISK", 40)) + ["tests", "cuts", "back"].index(part)
DISK = f"/dev/loop{number}"
if not os.path.exists(DISK):
    subprocess.run(["mknod", DISK, "b", "7", str(number)], check=True)
OLD, NEW = "0.1.0-5", "0.1.0-6"
CARD, IMAGE, COPY = "/card", "/card.img", "/cut.img"
ENTRIES = (".tmp_update/updater", "miyoo355/app/MainUI")
KEPT = {"Roms/GB/a.gb": "game", "Saves/Games/GB/a.srm": "save", "Bios/b.bin": "bios", "Apps/X/launch.sh": "app"}


def sh(*command, **more):
    return subprocess.run(command, check=True, **more)


def mount(image):
    os.makedirs(CARD, exist_ok=True)
    sh("losetup", DISK, image)
    sh("mount", "-o", "utf8=1", DISK, CARD)


def unmount():
    sh("umount", CARD)
    sh("losetup", "-d", DISK)


@atexit.register
def let_go():
    subprocess.run(["umount", CARD], stderr=subprocess.DEVNULL)
    subprocess.run(["losetup", "-d", DISK], stderr=subprocess.DEVNULL)


def cut():
    """Keep what is on the card at this moment, and take it out."""
    shutil.copyfile(IMAGE, COPY)
    # Anything else on this computer may have it written to just now. Half of an
    # old copy and half of a new one is nothing a card could ever hold.
    while not filecmp.cmp(IMAGE, COPY, shallow=False):
        shutil.copyfile(IMAGE, COPY)
    unmount()
    mount(COPY)


def blank(size):
    if os.path.exists(IMAGE):
        os.remove(IMAGE)
    sh("truncate", "-s", size, IMAGE)
    sh("mkfs.vfat", "-F", "32", IMAGE, stdout=subprocess.DEVNULL)
    mount(IMAGE)


def program(version):
    """Stands in for Yinz: notes that it ran, and works unless told otherwise."""
    return f"""#!/bin/sh
echo {version} >> /tmp/ran
if [ -f /tmp/update-now ]; then
	rm /tmp/update-now
	YINZ_CARD="$2" YINZ_ZIP=/new.zip /arm64 --ignored install_on_this_card > /dev/null || exit 1
	exit 10 # Start again, please: RESTART in crates/session/src/supervisor.rs
fi
[ -f /tmp/broken-{version} ] || rm -f "$2/Yinz/trying"
exit 1
"""


def files(version):
    """A version with the real start files."""
    out = {name: open("/zip/" + name).read() for name in (*ENTRIES, "Yinz/start.sh")}
    # Older and newer ones differ.
    out["miyoo355/app/MainUI"] += f"# {version}\n"
    out |= {"Yinz/version": version, "Yinz/arm64/yinz": program(version)}
    return out | {f"Yinz/cores/{n}": f"{version} {n} " * 9000 for n in range(4)}


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "w").write(text)


def old_card():
    for name, text in {**files(OLD), **KEPT}.items():
        write(f"{CARD}/{name}", text)
    sh("sync")


retried = []


def steady(where, attempt):
    """Do one power cut, again if it fails. Writing everything out is for the whole
    computer, so another container can do it in the middle of a rename, which on
    FAT is several writes. On a handheld nobody else does. What is wrong with the
    update itself fails each time."""
    for left in (2, 1, 0):
        try:
            return attempt()
        except SystemExit as e:
            if not left:
                raise
            retried.append(where)
            print(f"again: {e}")
            let_go()


def check(where, want=(OLD, NEW), entry=ENTRIES[0]):
    """Start the card, and look at everything on it. Returns the version."""
    if os.path.exists("/tmp/ran"):
        os.remove("/tmp/ran")
    start = subprocess.run(["sh", f"{CARD}/{entry}"], env=dict(os.environ, CUT="0"), capture_output=True, text=True)
    ran = open("/tmp/ran").read().split() if os.path.exists("/tmp/ran") else []
    if start.returncode or not ran or ran[-1] not in want:
        print(start)
        subprocess.run(["ls", "-la", CARD, CARD + "/Yinz"])
        sys.exit(f"FAILED: {where}: started {ran}, not one of {want}")
    version = ran[-1]
    for name, text in {**files(version), **KEPT}.items():
        if name in ENTRIES:
            continue  # Either version's will do.
        if not os.path.exists(f"{CARD}/{name}") or open(f"{CARD}/{name}").read() != text:
            sys.exit(f"FAILED: {where}: {name} is not right for {version}")
    return version


def install(*before):
    env = dict(os.environ, YINZ_CARD=CARD, YINZ_ZIP="/new.zip")
    return subprocess.run([*before, "/arm64", "--ignored", "install_on_this_card"], env=env,
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode


write("/usr/local/bin/poweroff", "#!/bin/sh\n")
# Cuts the power before or after the CUT'th of these that the start files run.
for name in ("mv", "sync", "rm"):
    real = shutil.which(name)
    write(f"/usr/local/bin/{name}", f"""#!/bin/sh
n=$(($(cat /tmp/count 2>/dev/null || echo 0) + 1)); echo $n > /tmp/count
[ "$n" != "$CUT" ] || [ "$AFTER" ] || {{ kill -9 $PPID; exit; }}
{real} "$@"
code=$?
[ "$n" != "$CUT" ] || kill -9 $PPID
exit $code
""")
for name in ("poweroff", "mv", "sync", "rm"):
    os.chmod("/usr/local/bin/" + name, 0o755)
os.environ["CUT"] = "0"

with zipfile.ZipFile("/new.zip", "w", zipfile.ZIP_DEFLATED) as new:
    for name, text in files(NEW).items():
        new.writestr(name, text)

# Each part runs in a container of its own, side by side.
if part == "tests":
    # The tests, as each processor runs them.
    for tests in ("/arm64", "/arm32"):
        blank("400M")
        result = subprocess.run([tests, "--quiet"], env=dict(os.environ, TMPDIR=CARD), capture_output=True, text=True)
        unmount()
        if result.returncode:
            sys.exit(f"FAILED: {tests}\n{result.stdout}{result.stderr}")
    # An update that goes well, from both ways in.
    for entry in ENTRIES:
        blank("200M")
        old_card()
        check("before", (OLD,), entry)
        if install():
            sys.exit("FAILED: the update did not install")
        check("after", (NEW,), entry)
        check("the second start", (NEW,), entry)
        unmount()

    # The same while it runs, as the menu does it.
    blank("200M")
    old_card()
    write("/tmp/update-now", "")
    check("restarting", (NEW,))
    if open("/tmp/ran").read().split() != [OLD, NEW]:
        sys.exit("FAILED: the new version did not start by itself")
    unmount()

    # A card without room is left as it was.
    blank("60M")
    old_card()
    if not install():
        sys.exit("FAILED: installed on a full card")
    check("a full card", (OLD,))
    unmount()
    print("ok: both processors, installing, a full card")

if part == "cuts":
    seen = []
    for calls in ("renameat,renameat2,unlinkat,mkdirat,fsync,sync", "write"):

        def attempt():
            blank("200M")
            old_card()
            killed = install("strace", "-f", "-o", "/dev/null", "-e", f"trace={calls}", "-e",
                             f"inject={calls}:signal=KILL:when={step}")
            cut()
            # Finished means that all of it is on the card already.
            version = check(f"cut at {calls} {step}", (OLD,) if killed else (NEW,))
            unmount()
            return version

        for step in range(1, 100):
            version = steady(f"{calls} {step}", attempt)
            if version == NEW:
                break
            seen.append(version)
        else:
            sys.exit("FAILED: it never finished")
    if len(seen) < 20:
        sys.exit(f"FAILED: only {len(seen)} cuts")
    print(f"ok: {len(seen)} power cuts while installing")

if part == "back":
    # A new version that doesn't work goes back, also if the power goes during that.
    write(f"/tmp/broken-{NEW}", "")
    # What a card may be left with when it keeps a new name but not what it names.
    for where, change in {
        "an empty Yinz": lambda y: (os.rename(y, y + ".old"), os.mkdir(y)),
        "only Yinz.old": lambda y: os.rename(y, y + ".old"),
        "only Yinz.new": lambda y: os.rename(y, y + ".new"),
        "an empty Yinz and Yinz.new": lambda y: (os.rename(y, y + ".new"), os.mkdir(y)),
    }.items():
        for entry in ENTRIES:
            blank("200M")
            old_card()
            change(CARD + "/Yinz")
            check(where, (OLD,), entry)
            unmount()
    blank("200M")
    old_card()
    install()
    os.remove(CARD + "/Yinz/untried")
    open(CARD + "/Yinz/trying", "w").close()
    check("an empty note", (OLD,))
    unmount()
    backs = 0
    for after in ("", "1"):

        def attempt():
            blank("200M")
            old_card()
            if install():
                sys.exit("FAILED: the update did not install")
            open("/tmp/count", "w").write("0")
            started = subprocess.run(["sh", f"{CARD}/{ENTRIES[0]}"], env=dict(os.environ, CUT=str(step), AFTER=after),
                                     stderr=subprocess.DEVNULL)
            cut()
            check(f"going back, cut {step} {after}", (OLD,))
            unmount()
            return started.returncode

        for step in range(1, 100):
            if steady(f"back {step} {after}", attempt) == 0:
                break
            backs += 1
        else:
            sys.exit("FAILED: it never finished")
    if backs < 10:
        sys.exit(f"FAILED: only {backs} cuts while going back")
    print(f"ok: a bad version goes back, also with {backs} power cuts")
if retried:
    print(f"(done again: {retried})")
