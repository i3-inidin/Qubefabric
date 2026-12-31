# Logs

There are two kinds of logs:

| Log | Shows | Command |
|---|---|---|
| Output of a Cube | What the program inside has written, over all its runs | `qf cube log <name> [--last <n>]` |
| Audit | Who did what on the server, when and with which result | `qf audit` |

The output is limited: older parts are replaced by newer ones. The audit only grows.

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

The disk must be mounted already. Choose a folder on it for backups and logs, and then a
name for the logs in there. What is missing is created:

```sh
qf role activate operation
qf storage set /srv/disk/qubefabric-data
qf role activate logs
qf log move --to logs
```

In the web interface, both are on the page **Storage**.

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

## Not covered yet

| Missing | Planned with |
|---|---|
| How long entries are kept | after the prototype |
| A separate log server | several servers |
