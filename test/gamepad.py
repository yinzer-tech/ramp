"""A pretend Flip gamepad, for a privileged container."""

import fcntl, os, struct, time


class Pad:
    def __init__(self, name=b"MIYOO Player1"):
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
        ids = struct.pack("80sHHHHI", name, 3, 0x045E, 0x028E, 0x0110, 0)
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
