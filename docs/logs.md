# Logs

There are two kinds of logs:

| Log | Shows | Command |
|---|---|---|
| Output of a Cube | What the program inside has written, over all its runs | `qf cube log <name> [--last <n>]` |
| Audit | Who did what on the server, when and with which result | `qf audit` |

The output is limited: older parts are replaced by newer ones. Without your decision,
that is 2 MiB for each Cube. `"outputMib": 50` in its [manifest](cubes.md) keeps more, in
the web interface the field **Output in MiB**.

The audit only grows, unless you decide otherwise.

## How long the audit is kept

```sh
qf role activate logs
qf log keep 400
qf log keep forever
```

Every day, entries that are older than that many days are removed. The server notes what
the oldest remaining entry has to refer to, so the rest can still be checked for changes.
`qf audit` says how many entries are gone. Nobody can bring them back.

How long you have to keep them is up to you. At the beginning, that is for ever.

## Send logs to another server

Whoever is root on this server can replace the whole audit. A copy elsewhere shows that.

```sh
qf log forward https://logs.example.org/v1/logs --token
qf log test
qf log forward off
```

| Option | Meaning |
|---|---|
| `--form otlp` | OpenTelemetry as JSON. Grafana Loki, Elastic, Splunk, VictoriaLogs and many others accept it. This is the usual one |
| `--form lines` | One JSON object in each line, for Vector, Fluent Bit or Logstash |
| `--what audit`, `output` or `audit,output` | Without it, only the audit |
| `--token` | Asks for a token, which is sent as `Authorization: Bearer` |
| `--account <name>` | Asks for the password of this account |
| `--certificate <file>` | If this server does not know who issued the certificate of the other one |

New entries are sent within a few seconds. If the other server cannot be reached, the
audit waits and nothing of it is removed, whatever you have chosen above. After 15 minutes
there is an [alert](alerts.md). The output of a Cube waits only until newer output takes its
place.

**What programs write can contain personal data and secrets.** With `output`, all of it goes
to the other server.

## When the disk fills up

Without the audit, nobody could find out later what has happened. A server that
cannot write it any more therefore **stops all Cubes** in an orderly way. This is on
purpose and cannot be switched off.

Long before that, it warns. `qf server` shows how much room is left and how long it
will last at the present pace:

| Stage | When | What happens |
|---|---|---|
| Early warning | Less than 10 percent free, or enough for less than 14 days | `qf server` and the audit say so |
| Act now | Less than 512 MiB free, or enough for less than a day | The same, more urgently |
| Halt | Less than 64 MiB free, or writing fails for more than half a minute | All Cubes are asked to finish. None starts |

As soon as at least 128 MiB are free again, all Cubes that are supposed to run start by
themselves.

A few megabytes are set aside on this disk. Should it ever be completely full, they are
given up, so that you can still sign in and move the logs away.

## Move the logs to another disk

With [partitions](storage.md), choose one under **Storage**, **What goes where**. Otherwise:

The disk must be mounted already. Choose a folder on it for backups and logs, and then a
name for the logs in there. What is missing is created:

```sh
qf role activate operation
qf storage set /srv/disk/qubefabric-data
qf role activate logs
qf log move --to logs
```

In the web interface, everything about logs is on the page **Logs**.

Everything is copied and compared first. New entries can still be written meanwhile.
Then the new place takes effect in a single step, and the earlier files are deleted. If
anything goes wrong before that, the logs stay where they are and the server continues
there.

Only root may be able to change the folder and everything above it. A disk with too
little room is refused.

**From then on, this disk must be there whenever the server starts.** Without it, the
services wait and no Cube runs. The reason is in the system journal:

```sh
journalctl -u qubefabric-prototype
```

