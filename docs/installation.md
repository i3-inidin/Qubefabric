# Installation

Qubefabric is installed on an existing Debian 13. There are two ways.

**Before you install Debian:** Qubefabric can divide the room of your disks into partitions, for
example for backups and volumes. It only takes room that is free. So do not let the system fill
the whole disk, see [disks and partitions](storage.md#leave-room-during-the-installation-of-the-server).

## The easy way

Sign in to a new server with SSH, as root or as a user who may use `sudo`:

```sh
curl -fsSLO https://raw.githubusercontent.com/i3-inidin/Qubefabric/area-6/install.sh
sh install.sh
```

If `curl` is missing: `apt install curl`. The script asks everything at the beginning and
shows what will happen before it changes anything. Then it

1. installs the packages listed below,
2. fetches the source code and builds it,
3. creates your personal key and installs Qubefabric,
4. takes the free room of your disks that you have chosen, and divides it into
   [partitions](#disks),
5. adds [gVisor](labels.md#install-gvisor), if you want Cubes with the label L2,
6. opens the web interface to the internet, if you want that,
7. starts two example Cubes, if you want them,
8. shows the address for your browser, and waits until your passkey works.

Source code, tools for building, your personal key and a log go into one folder of your
choice, `/srv/qubefabric` if you do not say otherwise. Only you can look into it. The
installed programs and the data have [fixed places](#what-it-adds).

### Disks

The script looks for room that nobody uses, and asks about each place:

| It finds | It asks |
|---|---|
| A free part of a disk, next to the system | Whether Qubefabric may use it |
| A disk without anything on it | The same |
| A disk or a partition that is not open, but with something on it | Whether **everything on it may be deleted**. The usual answer is no |

What the system uses is not offered. With room on two disks, you can have everything written to
both, so that nothing is lost if one of them fails. Then you choose how much is for volumes of
Cubes, disks of virtual machines, backups, logs and S3 storage. The proposed sizes leave some
room, because partitions can grow later, but never shrink. With 0, something stays on the disk of
the system.

If everything is in use, the script says so and goes on. You can always do all of this later on
the page **Storage**, see [disks and partitions](storage.md). After Qubefabric was removed, a new
installation finds its earlier partitions and uses them again.

### The web interface on the internet

A server at a provider is reached through the internet. So the script asks for a name and
suggests one that works at once, such as `203-0-113-7.sslip.io`. A name of your own is
better, see [web interface](web.md#from-the-internet). Then it

- adds rules for the TCP ports 7443, 80 and 443 to the firewall of the server, if one is
  active: `ufw`, `firewalld`, `nftables` or `iptables`. Without a firewall it installs none,
- waits until the server has fetched its certificate, and tells you the reason if that
  does not work.

**A firewall of the provider in front of the server is up to you.** Let the same three ports
through in the customer area there.

With the answer `none`, nothing is opened and no firewall is changed. You then reach the web
interface through a tunnel.

### Later

If the script is interrupted, start it again. What it did is written to `install.log` in the
folder. Called later, it offers to update Qubefabric, to connect another browser, to open the
web interface to the internet or change its name, or to remove everything. The rules it added
to the firewall are removed as well. The packages and the folder stay.

Everything below explains the way by hand, and what an installation consists of.

## What you need

| Needed | Why |
|---|---|
| Debian 13 with systemd | The only system this is tested on |
| The package `runc` | Creates the isolated processes |
| The program `runsc` (gVisor) | Only for Cubes with the [label L2](labels.md#install-gvisor) |
| The packages `iproute2` and `nftables` | Lead the connections of a Cube to its endpoint |
| The program `setpriv`, part of every Debian | Starts the gateway to the internet with a single right |
| The packages `cryptsetup-bin` and `e2fsprogs` | Create and open encrypted [volumes](volumes.md) |
| The packages `lvm2` and `fdisk` | Divide free room of the disks into [partitions](storage.md). If you never do that, they are not needed |
| The packages `curl` and `ca-certificates` | Fetch images and certificates and send [alerts](alerts.md), always over connections that prove who answers |
| The packages `rustup`, `gcc`, `libssl-dev`, `pkg-config` | Only for building. There are no finished packages yet. The first `cargo build` fetches the right version of Rust by itself |
| A security chip (TPM 2.0) | Notices when the server is reset to an older state. Without one you have to say so, see below |

## Install by hand

One command installs it, one removes it again. Both show first what they would do and wait
for your `yes`.

You create your personal key first, as an ordinary user. The server only gets its
public part.

```sh
cargo build --workspace --release
target/release/qf account key admin.key
sudo target/release/qf-setup install admin admin.pub.pem
```

If something goes wrong on the way, everything is removed again. This includes the
case that the services cannot use the security chip as announced.

If something foreign is in the way, such as a service or a folder of the same name,
nothing is changed. Every folder of Qubefabric carries a mark:
`installed-by-qf-setup` in `/opt`, `belongs-to-qubefabric` elsewhere. Without it, a
folder is neither used nor removed.

Then sign in and continue with [try a Cube](try-a-cube.md):

```sh
qf login admin --key admin.key
qf server
```

## What it adds

| Place | Content |
|---|---|
| `/opt/qubefabric-prototype` | The programs, the present version and the one before |
| `/usr/local/bin/qf`, `/usr/local/sbin/qf-setup` | Links to two of them |
| `/etc/systemd/system/qubefabric-prototype.service` | The only entry in systemd |
| `/var/lib/qubefabric-prototype` | Accounts, trusted keys, permitted connections, audit, images, volumes and Cubes |
| `/run/qubefabric-prototype` | Connections between the services, gone after a restart |
| `/sys/fs/cgroup/qubefabric-prototype` | Limits of the running Cubes, gone after a restart |
| One counter in the security chip | See below |

No package, user or setting is changed. Port 7480 is used for the
[web interface](web.md), but only programs on the server itself reach it. If you have
opened it to the internet, port 7443 is used as well.

## The services

systemd starts `qf-host` together with the server, without anybody signing in.
`qf-host` starts the others and starts them again if they end.

| Service | Task | Rights |
|---|---|---|
| `qf-host` | Starts the others, runs the helper that handles Cubes | root |
| `qf-api` | Talks to administrators and checks their orders | none of its own |
| `qf-audit` | Writes the audit | its own files only |
| `qf-issuer` | Gives every run of a Cube its identity | its own key, and the question which state is in force |
| `qf-local` | Confirms accounts, trusted keys and permitted connections | its own file and the counter |
| `qf-keys` | Talks to the [key management service](volumes.md) | none, and it stores nothing |
| `qf-web` | Hands out the [web interface](web.md) and passes messages on to `qf-api` | none, and it stores nothing |

While an image or a certificate is fetched, `qf-images` or `qf-certificates` runs without
any rights and can only write to one folder.

In addition, every running Cube has a `qf-endpoint` for its
[connections](connections.md).

All except `qf-host` have a user number of their own that nobody can sign in
with. Each one only answers those it is meant for.

Running Cubes do not depend on the services. They continue if all of them fail. Only
their connections end after five minutes if nobody can confirm them any more.

## Restart of the server

Before a shutdown, every Cube is asked to finish and gets the time from its manifest.
Whoever is still running then is ended, and unsaved work is lost.
After the start, all Cubes that were running before start again by themselves, without
anybody signing in. A Cube you have stopped stays stopped.

**Limit:** `qf-host` believes what `qf-api` tells it. Whoever takes over `qf-api`
cannot change accounts or the audit, but can start and stop Cubes and accept
image keys.

## Protection against an older state

You remove a trusted key because it was stolen. Later somebody restores a backup.
Without protection, the stolen key would be valid again.

Therefore every change of accounts, trusted keys and permitted connections also raises a counter in the
security chip, which can never go down. If the file does not match the counter,
nobody can sign in any more, and the reason is shown. The same happens if the chip
or its counter is gone. Running Cubes continue.
The way out is a decision by root: `qf-setup start-over`.

`qf server` always shows whether this protection exists.

Without a chip, the installation is refused unless you add `--without-chip`. A chip
that exists nevertheless is left alone. Nobody notices a reset then. **After restoring a backup, you must start over yourself.**

**Limits:**

- Only accounts, trusted keys and permitted connections are covered, not the audit and not Cubes.
- The chip of a virtual machine only helps if it is not reset together with the
  disk.
- Whoever is root can start over at any time.

## Which state is in force

Before every start of a Cube, `qf-local` compares its file with the counter again
and signs the result: server, epoch, revision and checksum of the state. It is
valid for five minutes, counted from the start of the server and not by the clock.

| Name | Changes when |
|---|---|
| Server | a state was lost or could no longer be confirmed |
| Epoch | the authority starts over |
| Revision | an account, a trusted key or a permitted connection changes |

## A newer version

`qf-setup update` replaces the programs while all Cubes keep running, and
`qf-setup back` returns, see [updates](updates.md#a-new-version-of-qubefabric).

## Remove

```sh
sudo qf-setup remove
```

Exactly the runs you have confirmed are asked to stop. Whoever takes too long is
ended. If another Cube has started in the meantime, or if one does not end, nothing
is deleted and the services start again.

Only after the certain end of all Cubes, all
programs, services, data and the counter are deleted for good. **This includes
all volumes and the audit.** Before you confirm, the command names the folder with the
audit. Copy it first if you need it.

[Partitions](storage.md) stay with the backups and logs on them. Your images and your keys remain. Messages in the system journal remain until the
system deletes them.

Anything foreign that lies between the files of Qubefabric in `/opt` stays and is
named.

If the chip does not let go of its counter, for example because its owner has set a
password, everything else is removed and the counter is named. It does no harm, and a
new installation takes it over.

If the power fails during an installation or a removal, run the command once more. It
recognizes what is left and removes it. The link may be gone already, so use the full
path:

```sh
sudo /opt/qubefabric-prototype/current/qf-setup remove
```

If this file is gone as well, use the `qf-setup` you have built.

## Not covered yet

| Missing | Planned with |
|---|---|
| Finished, signed packages for download | before the 30-day test |
| The sign-in as a service of its own (`qf-login`) | several servers |
