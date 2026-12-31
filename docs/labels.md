# Protection labels

A label says how much protection the data of a Cube needs, and nothing else. You choose
it on the page of a Cube, or in the field `label` of its manifest.

| Label | Meant for | What separates the Cube from the server |
|---|---|---|
| L1 | Public or uncritical data | Own user numbers, processes, network, file system and limits. It shares the kernel of the server |
| L2 | Internal data | The same, and a kernel of its own in user space: [gVisor](https://gvisor.dev) |
| L3, L4 | Confidential data | Not available yet. A Cube with one of these labels is refused |

## What L2 changes

With L1, a program asks the kernel of the server for everything it needs. A mistake in that
kernel could let it out. With L2, it only ever talks to the kernel of its own Cube. That one
is an ordinary program without rights, and it needs far fewer functions of the server.

Connections, volumes, secrets, websites and backups work as before.

| It costs | How much |
|---|---|
| Memory | 64 MiB more for each Cube, in addition to its limit |
| Speed | Programs that open many files or connections become slower |
| Compatibility | Most programs run without changes. Some that need rare functions of Linux do not |

The limit for processes is less exact, because the server also sees threads of gVisor.

## Install gVisor

The [installation script](installation.md#the-easy-way) offers to do this. By hand: Debian has
no package of it, but its makers offer one.

```sh
curl -fsSL https://gvisor.dev/archive.key | sudo gpg --dearmor -o /usr/share/keyrings/gvisor.gpg
echo "deb [arch=amd64 signed-by=/usr/share/keyrings/gvisor.gpg] https://storage.googleapis.com/gvisor/releases release main" |
    sudo tee /etc/apt/sources.list.d/gvisor.list
sudo apt update && sudo apt install runsc
```

Without it, everything else works, and a Cube with L2 is refused with the reason.

## Change the label of a Cube

Choose another one on the page of the Cube under **Change**. It then starts anew, once
nobody is connected to it any more. Its volumes stay.
