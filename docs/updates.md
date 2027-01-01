# Updates

A new version of a Cube, a restart of the server, and a new version of Qubefabric
itself follow the same idea: **whoever is connected may finish.**

## A new version of a Cube

```sh
qf role activate operation
qf cube update web --manifest web.json --images images/web
```

The image has to be [approved and signed](trust.md) like every other one. Then:

1. Nobody new is let in. Who is connected may finish.
2. Once nobody is connected any more, the program is asked to stop.
3. The new version starts with a new identity and lets everybody in.

There is a pause between 2 and 3, because a Cube runs once. Its
[volumes](volumes.md) go over to the new version.

`qf update list` always says what an update waits for:

```text
Update    cube web: waits for 2 connections from the internet
```

If the new version cannot be started, the former one starts again. If it ends within
its first seconds, that is reported, and you decide. With a
[health check](cubes.md#health), the update is done once the new version works, and you are
told if it does not.

### Back to the former version

```sh
qf cube back web
```

This takes the same path. Only the version before the present one is kept. **The data
on volumes do not go back.** Whether an older program can read them is a question for
the product inside the Cube.

Newer versions of an image can be found and installed by the server, see
[care](care.md#newer-versions).

## Not wanting to wait

Some connections never end by themselves. After ten minutes without letting anybody in,
the update is marked as urgent. Two ways out exist, and you decide:

| Command | Effect | Role |
|---|---|---|
| `qf update force web` | Cuts off who is still connected | `forced-end`, with fresh proof |
| `qf update cancel web` | Lets everybody in again. The present version stays | `operation` |

Before you force, you see who would be cut off. Your decision covers exactly them. If
somebody leaves in the meantime, it stays valid. Whoever is let in later is not cut off
without asking you again. Qubefabric never decides this by itself.

Even then, the program is asked to stop first and gets the time from its manifest. If
it still runs after that, a second `force` ends it. The preview says so.

## The maintenance window

```sh
qf window set 22:00-04:00
qf window clear
```

Updates and restarts that you order outside of the window wait for it. It only decides
when something may **begin**. What has begun continues after its end until it is
finished.

With `--ask-at-end`, everything that still waits for somebody at the end of the window
stops there and asks you. Nobody new is let in meanwhile. You choose between
`qf update continue`, `force` and `cancel`.

The times go by the clock of the server. `qf update force` also begins outside of the
window.

## Restart of the server

```sh
qf server restart
```

After system updates, the server often needs a restart. In contrast to a plain `reboot`,
this command goes through the Cubes one after the other, from outside to inside: first
those that others do not depend on. Each one lets nobody new in, waits for its
connections and stops. Then the server restarts and starts all Cubes again.

Who depends on whom is taken from the open connections. In addition, a manifest can name
it:

```json
"needs": ["db"]
```

A Cube with this line starts after `db` and stops before it. Cubes that need each other
in a circle stop together.

If the restart is broken off, Cubes that were stopped for it start again. Those whose
manifest says that they are not started by themselves stay stopped. The answer names
them.

A plain `reboot` still works. Every program is asked to stop then and ended when the time
from its manifest is up, but nobody waits for open connections.

## A new version of Qubefabric

On a server that was set up with `install.sh`, the page **Updates** does it, or these
commands:

```sh
qf role activate operation
qf server look
qf server
qf server update 1a2b3c4d5e
```

`qf server look` asks the repository. `qf server` then names the newer version, and the
preview of the update lists what is new. Then:

1. The source code of exactly this version is fetched and built on your server. That takes
   some minutes and about 1 GB of memory. The Cubes come first meanwhile.
2. The programs are exchanged.

You can go away meanwhile. Until the exchange begins, `qf server cancel` ends it. The
update asks for a fresh proof.

Without `install.sh`, build it yourself and call the **new** `qf-setup` from its folder:

```sh
sudo target/release/qf-setup update
```

| What | During the update |
|---|---|
| Running Cubes | continue, with all their connections |
| The services | restart, which takes a few seconds |
| New connections | may fail during these seconds |
| People who are signed in | sign in again |

The new version lies next to the old one. If a service does not work with it within 30
seconds, everything returns to the old version by itself, and the reason is shown.

Later, `qf server back` or `sudo qf-setup back` returns to the version before. This is refused if that
version could not read the stored data any more.

Cubes that keep running are still surrounded by parts of the version that started them.
`qf server` names them. They change with their next start.

## Packages of the system

`qf server look` also asks the package sources of Debian. `qf server` counts what is
newer, and the page **Updates** lists it. Then:

```sh
qf server packages
```

| What | Meanwhile |
|---|---|
| Running Cubes | continue |
| Services of the system | restart if they use something that was exchanged |
| Settings that you have changed | stay as they are |
| A new kernel | only works after a restart. `qf server` says when one is needed |

There is no way back to the earlier packages.

## Every day

At the time of the [daily check](care.md), the server also looks for both. You decide
what happens then:

```sh
qf server daily --qubefabric tell --packages install
```

| Choice | What happens with newer versions |
|---|---|
| `off` | Nobody asks for them |
| `show` | They are shown. This is the choice at the beginning |
| `tell` | There is also an [alert](alerts.md) |
| `install` | They are installed. Only for packages of the system |

Qubefabric itself is never updated without a person, and the server never restarts
without one.

## Images that nobody needs any more

The server keeps a copy of every image that a Cube uses or could return to. Everything
else is removed after a few minutes. Your own folders with images stay untouched.

## Limits

| Limit | Planned with |
|---|---|
| New versions of Qubefabric are built by yourself. There are no signed packages yet | before the 30-day test |
| If the power fails while a new version of Qubefabric is being tried, nobody returns by itself. `qf-setup back` does | several servers |
| A new version replaces the former one with a short pause. Several Cubes that take turns come with groups | several servers |
