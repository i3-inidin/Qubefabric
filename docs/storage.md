# Disks and partitions

Qubefabric divides the free room of your disks into partitions, and you decide what each
of them is for: volumes of Cubes, disks of virtual machines, backups, logs or an S3 storage.
A full partition then never takes the room of another one, and the system of the server keeps
its own.

You do not need any of this to begin. Without partitions, everything lies on the disk of the
server itself.

## Leave room during the installation of the server

Qubefabric only takes what nobody uses. It **never shrinks a partition** and never touches the
one with the system. Many providers fill the whole disk with the system by default. So choose
the sizes yourself when you install Debian, and leave the rest of each disk free.

An example for two equal disks that the provider mirrors:

| Part | Size | For |
|---|---|---|
| `/boot` | 1 GiB, mirrored | Starting the server |
| swap | 4 to 8 GiB | If you want it |
| `/` | 60 to 100 GiB, mirrored | Debian and Qubefabric itself, with images |
| the rest | **do not create anything** | Partitions of Qubefabric |

If the installer insists on a partition for the rest, create one without a mirror on each
disk. Delete its content or never mount it. Then Qubefabric can take that one as well.

A further disk, connected later, can be taken as a whole.

## During the installation of Qubefabric

`install.sh` [asks about free room](installation.md#disks) and creates the partitions as well.
Everything below shows how to do it later, or to change it.

## 1. Take the room

The page **Storage**, **Disks** shows every disk with its parts:

| State | Meaning |
|---|---|
| in use | The system or somebody else needs it. It cannot be taken |
| free | No partition is there |
| not in use | A partition or a disk that nobody has open. If something is stored there, it is named, and **taking it deletes it** |
| for partitions | Belongs to Qubefabric |

Press **Take it**, on both disks if you want mirrors. Qubefabric uses the packages `lvm2` and
`fdisk` for this. If they are missing, it installs them first and says so before. Before it adds
a partition to a disk, it keeps a copy of the former table in
`/var/lib/qubefabric-prototype/partition-tables`.

As long as nothing lies on it, you can give it back on the same page.

## 2. Create partitions

On the page **Storage**, **Partitions**, choose a name, a size and the place:

- **On two disks at once** writes everything twice. If one disk fails, nothing is lost and
  everything goes on working. It needs room on both disks.
- **On one disk** has more room, but the data is there only once.

Leave some of the room free: a partition grows while it is in use, but never shrinks. One on a
single disk can be mirrored later.

## 3. Say what goes where

You can choose this while you create a partition, or later under **What goes where**:

| Use | What happens |
|---|---|
| New volumes of Cubes, new volumes of virtual machines | They are created there, unless the settings of a Cube name another partition |
| Backups | The folder for backups moves there. Earlier ones stay where they are |
| Logs | The audit and the other logs move there. From then on, this partition must be there whenever the server starts |
| S3 storage | See below |

Volumes that are there already stay where they are. **Storage**, **Volumes** moves them one by
one. Their Cube has to be stopped meanwhile.

**Volumes are encrypted on every partition, backups and logs lie there as they are.** The volumes
within a backup are encrypted as well.

Put backups on another disk than the data. A mirror is no backup: what somebody deletes is gone
on both sides.

## S3 storage

Many programs store files in "buckets" with the protocol S3. The template **S3 storage** starts
RustFS, a server for that, in a Cube of its own:

1. Connect the server to a [KMS](volumes.md), because its files lie in an encrypted volume.
2. Create a partition and choose **S3 storage** as its use, or open the template under
   **New Cube**.
3. Fetch and accept the image.
4. Store the secrets `s3-access-key` and `s3-secret-key`. They are the name and the password for
   your programs. Choose a long password.
5. Start it, and allow connections to port 9000. For programs elsewhere, publish a website for
   it on the page **Ingress**.

Its own web interface, with which you create buckets, listens on port 9001.

## When a disk fails

Alerts tell you about it, and the page **Partitions** shows which mirror is concerned. Everything
on a mirror goes on working.

1. Replace the disk and take its room on the page **Disks**.
2. Press **Repair** at each partition concerned. The second side is made anew in the background.

Partitions on that disk alone are lost. Create new ones and bring the data back from a
[backup](backup.md).

The mirror of the system itself was made by your provider and is not touched. Repair it as the
provider describes.

## On the command line

```sh
qf role activate operation
qf storage list
qf storage take /dev/nvme0n1@125831168
qf partition create data --size 204800 --mirror
qf partition grow data --size 307200
qf partition use data --for cubes
qf volume move db data --to data
```

Sizes are in MiB. The name of a free part is its disk with the place where it begins, as the
list shows it. Taking, giving back and deleting need the role `data-deletion`, moving the logs
needs `logs`.

## What it consists of

| Part | Where |
|---|---|
| Volume group | `qubefabric`, made by LVM. Other groups of the server are not touched |
| Partitions | `/dev/qubefabric/p-<name>`, with the file system ext4 |
| Their content | `/mnt/qubefabric/<name>`. Programs on it cannot be started |

When Qubefabric is removed, the partitions stay with the backups and logs on them. The volumes
are deleted, as on the disk of the server. To delete all of it, use `sudo vgremove qubefabric`
afterwards.

## Limits

- A mirror has exactly two sides.
- A partition that is full does not grow by itself. Alerts warn before.
- Ready-made file systems, network storage such as NFS, and a whole disk for a single Cube cannot
  be connected yet.
