# Alerts

The server tells somebody outside when something is wrong, and again when that is over.

## Set it up

On the page **Alerts**, **Receivers**, or on the command line:

```sh
qf role activate operation
qf alert set https://hooks.example.org/services/...
qf alert test
```

| | Web address | Mail |
|---|---|---|
| Address | `https://...` | `smtps://mail.example.org`, or `smtp://mail.example.org:587` if encryption begins after the greeting |
| Further options | none | `--from`, `--to` with commas between several people, `--account` |
| What arrives | JSON with the field `text`, as Slack, Mattermost, Google Chat and others expect it. For Discord, add `/slack` to its address | A mail in plain text |

The connection is always encrypted, and the other side has to prove itself. If the server
does not know who issued its certificate, give that one: `--certificate ca.pem`.

## Several receivers

Each one has a name, and may only want to know about some of it:

```sh
qf alert set https://hooks.example.org/services/... --name team --topics cubes,care
qf alert topics everything --name team
qf alert test --name team
qf alert off --name team
```

| Topic | What belongs to it |
|---|---|
| `cubes` | Cubes that do not run or do not work, and their memory |
| `care` | Weaknesses, newer versions of images, strange behavior |
| `backup` | Backups |
| `internet` | Websites, certificates, the gateway |
| `server` | Everything else: disks, memory, processors, logs, software, restarts |

The first receiver is called `main`, and as long as there is only one, no name is needed.

## Limits of your own

```sh
qf alert rules --disk 85 --memory 90 --processor 95 --cube-memory 90 --after 5 --again 12
```

| Option | Meaning | At the beginning |
|---|---|---|
| `--disk` | Percent of the disk of the server | 90 |
| `--memory`, `--processor` | Percent of the whole server, as an average over five minutes | `off` |
| `--cube-memory` | Percent of what a Cube may use, as an average over five minutes | `off` |
| `--after` | Minutes until a problem is worth a message | 1 |
| `--again` | Hours until an open problem is told again. `off` for never | 24 |

What you leave out gets the value from the beginning. In the web interface, all of them
are on the page **Alerts**.

## What is told

| Problem | When |
|---|---|
| A Cube does not run although it is supposed to | After a minute. A restart that works at once is no message |
| A Cube ends again and again | After a minute |
| A Cube runs, but its [health check](cubes.md#health) fails | After a minute |
| The latest run of a Cube with [times](cubes.md#times) has failed, and so have its repetitions | After a minute |
| A Cube is [cut off](incidents.md) | After a minute |
| A Cube does [something strange](care.md#strange-behavior) | After a minute, until somebody knows about it |
| A [weakness](care.md#known-weaknesses) that matters has become known | After the daily check |
| There is a newer version of an image, or it could not be installed | If that was [decided](care.md#newer-versions) for the Cube |
| All Cubes were stopped because the logs cannot be written | After a minute |
| A disk fills up | The one with the logs as soon as the server warns, that of the server from its limit on |
| Memory or processors are busy | If you have chosen a limit for them |
| Newer versions of Qubefabric or of packages of the system | If that was [decided](updates.md#every-day) |
| No backup could be made | As soon as the server warns, see [backups](backup.md) |
| A certificate cannot be fetched or runs out | As soon as the server warns, see [internet](internet.md#certificates) |
| The gateway to the internet does not work | After a minute |
| The server was started again | Once |

Unless you choose otherwise, each problem is told once, then every day until it is over. If a message cannot be sent,
the server tries again, at first after a minute and later every half hour. Until then, the
web interface and `qf server` show the reason.

## Limits

- **A server that is off tells nobody.** Let something outside of it look regularly
  whether one of your websites answers.
- Cubes without `"restart": true` may end at any time. Nobody is told about them.
- A message contains the name of the server, names of Cubes and websites, and the reason.
- The address and the password are stored like other secrets of the server: encrypted
  with the security chip if there is one, otherwise only protected by the rights of the
  file. They are not part of a backup.
