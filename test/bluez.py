"""Answers on D-Bus as BlueZ does, for the real bluetoothctl. Devices are made up.
It keeps pairings where BlueZ does, and writes what happens to /tmp/bluez.log."""

import glob, os

import dbus, dbus.mainloop.glib, dbus.service
from gi.repository import GLib

HOME = "/var/lib/bluetooth/00:11:22:33:44:55"
PROPERTIES = "org.freedesktop.DBus.Properties"
OBJECTS = "org.freedesktop.DBus.ObjectManager"
SINK = "0000110b-0000-1000-8000-00805f9b34fb"
NEARBY = {  # name, icon
    "AA:00:00:00:00:01": ("Steel City Buds", "audio-headset"),
    "AA:00:00:00:00:02": ("Game Pad Pro", "input-gaming"),
    "AA:00:00:00:00:03": ("Somebody's Phone", "phone"),
    "AA:00:00:00:00:04": ("AA-00-00-00-00-04", None),
    "AA:00:00:00:00:05": ("Stubborn", "audio-card"),
}


def log(text):
    with open("/tmp/bluez.log", "a") as f:
        f.write(text + "\n")


class Thing(dbus.service.Object):
    def __init__(self, path, interface, values):
        super().__init__(bus, path)
        self.path, self.interface, self.values = path, interface, values

    @dbus.service.method(PROPERTIES, in_signature="ss", out_signature="v")
    def Get(self, interface, name):
        return self.values[name]

    @dbus.service.method(PROPERTIES, in_signature="s", out_signature="a{sv}")
    def GetAll(self, interface):
        return self.values

    @dbus.service.method(PROPERTIES, in_signature="ssv")
    def Set(self, interface, name, value):
        self.change(name, value)

    @dbus.service.signal(PROPERTIES, signature="sa{sv}as")
    def PropertiesChanged(self, interface, changed, gone):
        pass

    def change(self, name, value):
        if self.values[name] != value:
            log(f"{self.values.get('Alias')}: {name} {bool(value) if isinstance(value, int) else value}")
            self.values[name] = value
            self.PropertiesChanged(self.interface, {name: value}, [])


class Device(Thing):
    def __init__(self, address, paired=False):
        name, icon = NEARBY[address]
        values = {"Address": address, "AddressType": "public", "Name": name, "Alias": name, "Adapter": adapter.path,
                  "Paired": paired, "Trusted": paired, "Blocked": False, "Connected": False, "LegacyPairing": False,
                  "UUIDs": dbus.Array([SINK] if icon and "audio" in icon else [], signature="s")}
        if icon:
            values["Icon"] = icon
        values = {k: dbus.Boolean(v) if isinstance(v, bool) else v for k, v in values.items()}
        super().__init__(f"{adapter.path}/dev_{address.replace(':', '_')}", "org.bluez.Device1", values)
        self.address = address
        self.folder = f"{HOME}/{address}"

    @dbus.service.method("org.bluez.Device1", async_callbacks=("done", "failed"))
    def Pair(self, done, failed):
        def answer():
            if self.values["Name"] == "Stubborn":
                failed(dbus.DBusException("Nope", name="org.bluez.Error.AuthenticationFailed"))
                return
            os.makedirs(self.folder)
            open(self.folder + "/info", "w").write(f"[General]\nName={self.values['Name']}\n\n[LinkKey]\nKey=00\n")
            self.change("Connected", dbus.Boolean(True))
            self.change("Paired", dbus.Boolean(True))
            done()
        GLib.timeout_add(1000, answer)

    @dbus.service.method("org.bluez.Device1", async_callbacks=("done", "failed"))
    def Connect(self, done, failed):
        def answer():
            if not self.values["Paired"]:
                failed(dbus.DBusException("Nope", name="org.bluez.Error.Failed"))
                return
            log("connect " + self.values["Name"])
            self.change("Connected", dbus.Boolean(True))
            if self.values["Icon"] != "input-gaming":
                # The way for sound comes a moment later.
                GLib.timeout_add(2000, lambda: open("/tmp/a2dp", "w").close())
            done()
        GLib.timeout_add(500, answer)

    @dbus.service.method("org.bluez.Device1")
    def Disconnect(self):
        self.change("Connected", dbus.Boolean(False))
        if os.path.exists("/tmp/a2dp"):
            os.remove("/tmp/a2dp")


class Adapter(Thing):
    @dbus.service.method("org.bluez.Adapter1", sender_keyword="sender")
    def StartDiscovery(self, sender):
        self.change("Discovering", dbus.Boolean(True))
        # As in BlueZ, looking ends when whoever asked goes away.
        watch = bus.watch_name_owner(sender, lambda owner: owner or self.change("Discovering", dbus.Boolean(False)))
        self.watches = getattr(self, "watches", []) + [watch]
        for address in NEARBY:
            add(address)

    @dbus.service.method("org.bluez.Adapter1", in_signature="a{sv}")
    def SetDiscoveryFilter(self, how):
        pass

    @dbus.service.method("org.bluez.Adapter1")
    def StopDiscovery(self):
        self.change("Discovering", dbus.Boolean(False))

    @dbus.service.method("org.bluez.Adapter1", in_signature="o")
    def RemoveDevice(self, path):
        device = next(d for d in devices.values() if d.path == path)
        device.Disconnect()
        del devices[device.address]
        for file in glob.glob(device.folder + "/*"):
            os.remove(file)
        if os.path.isdir(device.folder):
            os.rmdir(device.folder)
        root.InterfacesRemoved(path, [device.interface])
        device.remove_from_connection()

    def change(self, name, value):
        super().change(name, value)
        if name == "Powered" and not value:
            for device in devices.values():
                device.Disconnect()


class Agents(Thing):
    @dbus.service.method("org.bluez.AgentManager1", in_signature="os")
    def RegisterAgent(self, path, can):
        pass

    @dbus.service.method("org.bluez.AgentManager1", in_signature="o")
    def RequestDefaultAgent(self, path):
        pass

    @dbus.service.method("org.bluez.AgentManager1", in_signature="o")
    def UnregisterAgent(self, path):
        pass


class Root(dbus.service.Object):
    @dbus.service.method(OBJECTS, out_signature="a{oa{sa{sv}}}")
    def GetManagedObjects(self):
        return {t.path: {t.interface: t.values} for t in [agents, adapter, *devices.values()]}

    @dbus.service.signal(OBJECTS, signature="oa{sa{sv}}")
    def InterfacesAdded(self, path, interfaces):
        pass

    @dbus.service.signal(OBJECTS, signature="oas")
    def InterfacesRemoved(self, path, interfaces):
        pass


def add(address, paired=False):
    if address not in devices:
        devices[address] = Device(address, paired)
        root.InterfacesAdded(devices[address].path, {"org.bluez.Device1": devices[address].values})


dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SystemBus()
devices = {}
root = Root(bus, "/")
agents = Agents("/org/bluez", "org.bluez.AgentManager1", dbus.Dictionary({}, signature="sv"))
adapter = Adapter("/org/bluez/hci0", "org.bluez.Adapter1", {
    "Address": "00:11:22:33:44:55", "AddressType": "public", "Name": "flip", "Alias": "flip", "Class": dbus.UInt32(0),
    "Powered": dbus.Boolean(False), "Discoverable": dbus.Boolean(False), "Pairable": dbus.Boolean(False),
    "Discovering": dbus.Boolean(False), "UUIDs": dbus.Array([], signature="s"), "Modalias": "usb:v1D6Bp0246d0537"})
os.makedirs(HOME, exist_ok=True)
open(HOME + "/settings", "w").write("[General]\nDiscoverable=false\n")
for folder in glob.glob(HOME + "/*/info"):
    add(folder.split("/")[-2], paired=True)
name = dbus.service.BusName("org.bluez", bus)
log("started")
GLib.MainLoop().run()
