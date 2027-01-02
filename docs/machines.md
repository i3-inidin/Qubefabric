# Virtual machines

A Cube can contain a complete operating system, such as Linux or Windows. Its program is
then [QEMU](https://www.qemu.org/), from an ordinary image. Everything else is as with
every other Cube: who reaches it, encrypted volumes, limits, backups, moving it.

| | Cube with a program | Cube with a virtual machine |
|---|---|---|
| Good for | Nearly everything that exists as an image | Software that needs Windows, a kernel of its own, or an installer |
| Starts in | Seconds | A minute or two |
| Needs in addition | Nothing | 384 MiB of memory, and processor time |
| Who keeps the system up to date | Qubefabric, with a newer image | You, inside of the machine |

## Before you begin

**Help by the processor.** Without it, a machine runs, but very slowly. The server needs
the device `/dev/kvm`. Rented virtual servers often lack it, rented complete computers
have it. The web interface says so when you describe a machine.

**A KMS.** It is needed for volumes. Without one, the disk of the machine lies in memory and
is lost at every stop.

## A new machine

1. Choose **New Cube**, then **Virtual machine**. Fetch and accept the image with QEMU.
2. Choose an operating system, a user, and your public SSH key or a first password.
3. Press **Look at what will happen**. The machine fetches its disk itself, so you are first
   asked to allow it to reach the address of the system. Then confirm the start.
4. Its output shows when the disk is ready.
5. Press **Screen and keyboard**, or allow a connection to port 22.

**"Could not resolve host" in the output?** The Cube may not reach the address of its disk. Open
**Egress**, choose the Cube and allow the address named there, such as
`repo.almalinux.org:443`. The machine tries again by itself. Names that a Cube may not reach
do not exist for it.

**SSH says that the server does not offer password authentication?** The way to the machine
works, but its system only accepts keys over SSH. Your user and the key are set at the first
start of a machine, so for one that is there already, change it inside:

1. On the page of the Cube, press **Screen and keyboard** and sign in with your user and the
   first password. Choose a new one when you are asked.
2. Add your public key, which is the better way. **Type a text** below the screen saves typing:

   ```
   mkdir -p -m 700 ~/.ssh; echo 'ssh-ed25519 AAAA…' >>~/.ssh/authorized_keys; chmod 600 ~/.ssh/authorized_keys
   ```

   Or let SSH accept passwords. On Ubuntu and Debian, the service is called `ssh`:

   ```
   echo 'PasswordAuthentication yes' | sudo tee /etc/ssh/sshd_config.d/00-password.conf; sudo systemctl restart sshd
   ```

| Setting | Meaning |
|---|---|
| Ports for others | These ports of the machine are those of the Cube. Everything else stays closed |
| First password | For signing in at the screen. It has to be changed at the first time, because everybody who can sign in here can read it |
| Accept the password over SSH as well | Otherwise SSH only accepts your key. If the port is open to the internet, everybody there can try passwords, so choose a long one |
| UEFI and a security chip | The machine gets a virtual one of its own. Windows 11 asks for it |
| Keyboard in the machine | English works with every keyboard of yours. Another one is set by cloud-init at the first start, if the system supports that |
| Common devices | For systems that do not know the faster ones, such as Windows without further drivers |
| Address of a disc | For installing a system yourself. Take it out again when the system is installed |

A machine with a volume keeps its disk on the partition that is chosen for virtual machines. The
field **Partition** chooses another one, see [disks and partitions](storage.md).

## Connections

In the machine, other Cubes have their usual names. `curl http://web:8080` works if the
Cube of the machine may reach `web`. The internet is closed until you allow it, as
always. The machine itself cannot get around that.

A health check that only looks at a port says too little: QEMU accepts the connection
before the machine does. Choose a page instead.

## Screen, keyboard and mouse

Everybody who can sign in can look at the screen, as with the output of a Cube. Whoever
uses the keyboard needs the role `commands`. The audit says who did that, but not what they
have typed.

Click on the screen and type. Your characters are translated for the keyboard that is set in
the machine, so it does not matter which one you have: on a German keyboard, `z` arrives as
`z`, and `/` as `/`.

| Below the screen | Meaning |
|---|---|
| Keyboard of the machine | The one that is **set in its system**, usually English (US). Your browser remembers it. With a wrong one, `z` and `y` or signs are mixed up |
| Another one: keys count by their place | For systems with a keyboard that is not in the list. Then use the same one as in the machine |
| Type a text | Types all of it at once, for example a password |

**Characters such as ä or é** only exist if the system has a keyboard with them. For a new
machine, choose it under **Keyboard in the machine**. In one that is there already, for example:

```
sudo localectl set-keymap de
```

On Ubuntu and Debian, `sudo dpkg-reconfigure keyboard-configuration` does that. Choose the
same one below the screen afterwards.

Every key is sent as a complete press. So it never hangs, however slow the way to the server is,
but games that want a key to be held down do not work. Ctrl, Alt and Shift work together with
other keys and with the mouse. Keys that your own system keeps for itself, such as Alt + Tab, have
buttons above the screen.

Only the parts of the picture that have changed are sent, as soon as they change. If nobody does
anything for a minute, the page looks once per second.

## Stopping

A stop presses the power button of the machine, and it shuts down by itself. If it does not do
that in time, it keeps running, and you decide.

**Run a command** on the page of the Cube runs next to the machine, not in it. Use SSH or the
screen for that.

## The manifest

```json
{
  "version": 1,
  "image": "sha256:…",
  "label": "L1",
  "memoryMib": 2432,
  "cpuPercent": 250,
  "processes": 256,
  "stopTimeoutSeconds": 120,
  "volumes": [{ "name": "disk", "path": "/machine", "sizeMib": 22400 }],
  "machine": {
    "processors": 2,
    "memoryMib": 2048,
    "folder": "/machine",
    "diskGib": 20,
    "from": "https://cloud-images.ubuntu.com/resolute/current/resolute-server-cloudimg-amd64.img",
    "ports": ["22", "80"],
    "userData": "#cloud-config\n…"
  }
}
```

`media` is the address of a disc, `uefi` and `commonDevices` are `true` or `false`.
`userData` is for cloud-init. Every image with `qemu-system-x86_64`, `qemu-img` and a shell will
do, for `uefi` also with `swtpm` and OVMF. The template uses `docker.io/tianon/qemu`.

## Protection

The machine has a kernel of its own, and QEMU around it is locked into a Cube without any rights. It
gets one thing that no other Cube gets: the device for the virtualization of the
processor, for its own user only. That is why `label` is `L1`. Another boundary around it is not
possible at the moment.

## Not yet

- Windows was not tested, and keyboards other than the English one only with the translation.
- Only servers with an x86-64 processor.
- A running machine cannot move to another server.
- Pausing, and pictures of its state to return to.
- A [backup](backup.md) copies its disk while it runs. When it is restored, the machine
  starts as after a power cut. Systems and databases of today can handle that.
