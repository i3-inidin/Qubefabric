# Backups

Once a day, Qubefabric copies all Cubes with their volumes and the settings of the
server into a folder on another disk. You can bring back a single Cube, or everything
that is missing.

## Set it up

**1. Choose a folder for backups and logs.** Both get folders of their own in it. Without
a decision it is `/srv/qubefabric-data`. Better is one on another disk, or on another
computer that the server has mounted. The page **Storage**, **Backup folder** shows the disks
of the server with their free room, so that you can take one.

**2. Decide when.** A name for the folder, one or more times of day, and how many backups
are kept: the latest ones, and if you like also the last one of each week and each month.

The room of a [partition](storage.md) can be used as well: choose it under **Storage**, **What goes
where**.

Folders that are missing are created. The same on the command line:

```sh
qf role activate operation
qf storage set /srv/disk/qubefabric-data
qf backup set backups --at 02:30,14:30 --keep 14 --weeks 8 --months 12
qf backup now
qf backup list
```

If the folder is on the disk of the server itself, the preview warns: such a backup is
lost together with the server.

Backups only go where somebody has chosen the folder for it. A place outside of it is
refused. If you choose another folder later, what is there stays there, and the present
backups and logs continue at their place until you change them as well.

## What is in it

| | In the backup | Readable for whoever has the folder |
|---|---|---|
| Volumes | yes | no, they stay encrypted |
| Secrets, private keys of websites | yes, if the server is connected to a KMS | no, the KMS protects their key |
| Settings of the Cubes, images, permissions | yes | yes |
| Accounts, passkeys, connection to the KMS | no, set them up on the new server | |
| Logs and audit | no | |

**The KMS and its key are not in it.** Without them, nobody can open the volumes, not
even from a backup. Back the KMS up separately.

Not every Cube needs the same. On its page under **Backups**, or with
`qf backup scope <cube>`, you choose:

- `everything`, as long as nobody decides otherwise
- `settings`: its settings and its image, but not its volumes. For data that can be made
  again
- `nothing`

Every backup is complete by itself. Parts that are there already are not stored a
second time, so the next one only takes room for what has changed.

## What happens to running Cubes

They keep running. All volumes of one Cube are copied as they are at the same moment,
as if the power had failed right then. Databases are made for that and start from it.

Most of the data is copied beforehand. Then the volume stands still for a last look at
all of it. Programs that write wait for that long, about a second for every GiB on a
fast disk. Reading is not affected. Choose a time at which a short pause does not matter.

## Bring something back

On the page **Backups**, **Restore**, choose a backup and what you need from it. On the command line:

```sh
qf role activate data-deletion
qf backup restore <backup> --cube db
qf backup restore <backup>
```

- With `--cube`, this Cube returns to the state of the backup. Stop it first. What was
  written to its volumes since then is lost, and the preview says so. If something goes
  wrong on the way, the present volume stays as it is.
- Without it, every Cube comes back that is not on this server. Others stay untouched.

Permissions, ports and websites of these Cubes come back as well. A secret that exists
here stays as it is. Cubes that were running at that time are started by themselves.

## Try a backup out

A backup that nobody has tried is a hope. **Try out** starts a Cube from it next to the
present one, under a name of its own:

```sh
qf backup try <backup> db --as db-trial
```

It gets a copy of its volumes as they were then. It is cut off from all connections, so it
cannot send mail twice or confuse another Cube. Look at its output, and run commands in it
to see whether the data is right. Then stop and delete it. The present Cube is not touched.

Its image must be accepted here, and its secrets must be stored here.

## Take a Cube to another server

An export is a folder with one Cube: its settings, image, volumes and secrets. A
passphrase protects it, so the other server may have another KMS.

On the page **Backups**, **Export and import**, choose **Export a Cube**. Then copy the folder from `exports` in
the folder for backups and logs to the same place on the other server, and choose **Import
a Cube** there. On the command line:

```sh
qf role activate keys
qf backup export db
qf backup list
```

On the other server:

```sh
qf role activate image-trust
qf backup import <export> --as db
```

- The passphrase needs at least 12 characters. Without it, nobody can open the export.
- Whoever has the folder and the passphrase can read everything. The KMS cannot take that
  back. Delete the export when you do not need it any more.
- The name must be free on the other server. Nothing is ever replaced.
- Permissions and websites are not part of it. Decide there what the Cube may reach.
- The preview names the key its image was signed with, if it is not accepted there yet.
- The Cube keeps running on the first server. Stop it there before others write to both.

## After the loss of the server

1. Install Qubefabric on a new one, see [installation](installation.md).
2. Connect it to the KMS and let the KMS accept it, see [volumes](volumes.md).
3. Connect the disk with the backups. Choose the folder that was used before:
   `qf storage set <folder>`, then `qf backup set <name>` with the same name.
4. `qf backup list` shows the backups of the former server. Bring one back.

The new server begins backups of its own next to them. It does not remove those of the
former one. Delete them yourself when you are sure.

## If something goes wrong

A failed backup shows up on the first page, and is tried again after an hour. The same
goes for two days without any backup. If the disk is missing, nothing is written
to the disk of the server instead.
