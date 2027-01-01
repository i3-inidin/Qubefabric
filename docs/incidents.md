# When something is wrong with a Cube

Perhaps an alert, its output or a customer tells you that somebody has broken into a Cube.
Then you can cut it off, without losing what helps to find out what has happened.

## Three grades

| Command | Connections | Its program |
|---|---|---|
| `qf cube limit web "odd requests"` | No new ones, in both directions. Who is connected may finish | Runs on |
| `qf cube separate web "sends much data"` | All of them end | Runs on |
| `qf cube isolate web "a foreign program runs"` | All of them end | Is frozen, with everything in its memory |

The server can do the same by itself, if you have [decided that](care.md) for the Cube.

This needs the role `incidents`. There is no fresh proof, because every second counts. In the
browser, it is under **Cut off** on the page of the Cube.

The words at the end are the reason. They are shown with the Cube and recorded in the audit.

A Cube that is cut off

- stays so until somebody takes it back, also after a restart of the server and with a new
  version,
- is shown as such on the first page, and there is an [alert](alerts.md),
- keeps everything that is permitted to it. It just cannot use it.

An **isolated** Cube is kept as evidence. It is neither started nor updated nor deleted, no
command runs in it, and its health is not checked. An update that was under way is broken
off. It can be ended by force, and a restart of the server ends it as well. Its volumes and its
output are still there then, but what was in its memory is lost.

Other Cubes notice that it does not answer. If they cannot work without it, they are
affected as well. The preview names who is connected.

## Take it back

```sh
qf cube release web
```

This needs a fresh proof. The program goes on where it was frozen. If it is not trusted any
more, stop it by force first, then release it and start a version that you trust.

## Look into an isolated Cube

Its output and its connections can be looked at as always. Whoever is root on the server finds
more:

| What | Where |
|---|---|
| Its processes, with their open files | `/proc/<process>`, the number is in `qf cube status web` |
| Its memory | `sudo gcore <process>`, from the package `gdb` |
| Its temporary folders | `/proc/<process>/root/…` |

## Not covered yet

| Missing | Planned with |
|---|---|
| A copy of the memory that is taken by itself before a restart | not decided |
| Refusing what it writes to its volumes while it is separated | several servers |
