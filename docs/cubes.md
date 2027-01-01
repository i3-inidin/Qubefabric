# Settings of a Cube

Everything here is part of the manifest and of the form in the web interface, under
**New Cube** and **Change**. The basic fields are in
[try a Cube](try-a-cube.md#4-write-a-manifest).

A change takes the same way as a [new version](updates.md#a-new-version-of-a-cube): who is
connected may finish first.

## Files of its own

For example a configuration. It is there at every start and replaces a file of the image:

```json
"files": [
  { "path": "/etc/app/settings.conf", "content": "level = info\n" },
  { "path": "/opt/prepare.sh", "content": "#!/bin/sh\n…", "executable": true }
]
```

A file that is no text is written as Base64, together with `"base64": true`. The web
interface does that by itself when you choose a file of your computer.

All files together may have 1 MiB. The program can read but not change them. **Everybody who
may look at this server can read them**, so passwords belong into
[secrets](try-a-cube.md#passwords-and-other-secrets).

## Health

A program can run and still not do its job. A check finds that out:

```json
"health": { "port": 8080, "path": "/health" }
```

| Field | Meaning | Without it |
|---|---|---|
| `port` | It works if this TCP port accepts connections | |
| `path` | At this port, this page must be there as well, with a status from 200 to 399 | only the port counts |
| `command` | Instead of a port: it works if this program in the Cube ends with exit code 0 | |
| `everySeconds` | How often to look | 10 |
| `timeoutSeconds` | How long one look may take | 5 |
| `failures` | After so many failures in a row it does not work | 3 |
| `startSeconds` | How long it may take to get ready | 60 |
| `restart` | End it when it does not work, so that it starts again | no |

This is what it is good for:

- The state says whether it works, and you get an [alert](alerts.md) if it does not.
- An [update](updates.md) waits until the new version works. If it does not, that is
  reported, and you decide about going back.
- Cubes that [need](updates.md#restart-of-the-server) this one start once it works.

A Cube that does not work still gets connections. Whether that makes sense is a matter of
the application.

## Times

A Cube that does its work and ends, for example a clean-up every night:

```json
"schedule": { "at": ["03:00"], "days": ["mon", "fri"], "retries": 2 }
```

| Field | Meaning |
|---|---|
| `at` | Times of day, by the clock of the server |
| `everyMinutes` | Instead of `at`: every so many minutes, counted from midnight |
| `days` | Only on these days: `mon`, `tue`, `wed`, `thu`, `fri`, `sat`, `sun` |
| `retries` | How often a failed run is repeated. Without it, never |

- It runs once when you start it, and then at its times. To run it in between, start it
  again. In the browser, press **Run it now**.
- There is one run at a time. If one takes longer than until the next time, that time is
  left out.
- After a time without power, a run that was missed is made up for, once.
- A run has failed if its exit code is not 0. You get an [alert](alerts.md) if the repeated
  runs fail as well.
- An update waits for the end of the present run.
- `qf cube stop` ends the plan.

## Limits

| Field | Meaning |
|---|---|
| `memoryMib`, `cpuPercent`, `processes` | Every Cube has them |
| `diskMibPerSecond` | Optional. How much it may read, and how much it may write |
| `networkMbitPerSecond` | Optional. How much it may send, and how much it may receive, over all its connections |
| `outputMib` | Optional. How much of its latest [output](logs.md) is kept, 2 to 10240. Without it, 2 |
| `machine` | Optional. The Cube is a [virtual machine](machines.md) |
| `extends` | Optional. The Cube is an [extension](extensions.md) of another one |

Temporary folders are in memory, so the limit for the disk does not affect them.

## A command in a running Cube

For looking around and for repairs:

```sh
qf role activate commands
qf cube run web -- ls -l /etc
qf cube run web --seconds 600 -- sh -c 'echo several; echo steps'
```

It runs with the rights of the Cube, with its variables and secrets. That is why it has a
role of its own, `commands`, and asks for a fresh proof.

If it takes longer than a few seconds, it goes on by itself. `qf cube run web --cancel` ends
it. There is one at a time for each Cube.

`qf cube commands web` shows who has run what and what it said. This record stays with the
Cube, at most 2 MiB of it. The [audit](permission.md#the-audit) names the command, but not
what it said.

There is no terminal: a command cannot ask anything back.

## Coming from Docker, Compose or Kubernetes

In the browser, under **New Cube**, **From Docker**:

- The name of an image or a complete `docker run` line.
- **Compose or Kubernetes file**: paste it, or choose it together with the files that it
  names, such as `.env` or a configuration. Each program in it becomes a Cube, and the
  settings are filled in. What has no counterpart is named.

From Compose, this is taken over: image, command, entrypoint, environment, `env_file`,
volumes, tmpfs, user, limits, health check, `depends_on`, restart, configs, secrets, and
values from `.env`. From Kubernetes: Pods, Deployments, StatefulSets, DaemonSets, Jobs and
CronJobs, with ConfigMaps.

Some steps remain yours, on purpose:

| Step | Where |
|---|---|
| Who may reach whom | Connections |
| Open ports and websites | Ingress |
| The content of secrets | In the form, under Secrets |

Programs still find each other by the name of their Cube.

## Not covered yet

| Missing | Planned with |
|---|---|
| A terminal in the browser | not decided |
| Several copies of a Cube that share the load | several servers |
| Programs that run before a Cube, and several programs that share a network | not decided |
