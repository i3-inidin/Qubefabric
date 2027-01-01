# Volumes and the key management service

A Cube loses everything it writes when it ends, except for its **volumes**. A
volume is encrypted, belongs to one Cube and survives every restart.

## How the keys are protected

```mermaid
flowchart LR
    subgraph S["Your server"]
        C["Cube"] --- V["Encrypted volume"]
        W["Wrapped key<br/>useless on its own"]
    end
    subgraph O["Another computer"]
        K["Key management service<br/>(KMS)"]
    end
    W -->|"open this key"| K
```

Every volume has a random key of its own. Next to the volume lies this key, but only
in wrapped form. Only the KMS can open it. A stolen disk is therefore worthless, and a
stolen server is locked out at the KMS.

**The KMS never belongs on the same server.** A thief would take both.

Data keeps its key for as long as it exists. If you change the KMS or its key, only
the wrapping is replaced.

## What you are responsible for

| If this happens | Then |
|---|---|
| The KMS cannot be reached | Running Cubes continue. A Cube with volumes that has to start waits, says why, and starts by itself as soon as the KMS answers. Cubes without volumes do not notice anything. |
| The KMS and all backups of its key are lost | **The data of all volumes is lost for good.** Nobody can bring it back. |
| The security chip of the server is replaced or cleared | Start over as described in [installation](installation.md). The server then creates a new access, and the KMS must accept it as in step 2. The volumes keep their data. |
| The server is stolen | Withdraw its certificate in the KMS. From then on it cannot open any volume. |

Operation and backup of the KMS are not a task of Qubefabric. For the volumes
themselves, see [backups](backup.md).

## 1. Prepare the KMS

These commands are for [OpenBao](https://openbao.org), the only kind of KMS that is
supported so far. Run them there as its administrator. It must already run on another
computer and be reachable over HTTPS.

```sh
bao secrets enable transit
bao write -f transit/keys/server-1
bao auth enable cert

bao policy write server-1 - <<END
path "transit/encrypt/server-1" { capabilities = ["update"] }
path "transit/decrypt/server-1" { capabilities = ["update"] }
END
```

You decide whether every server gets a key of its own or several share one.

## 2. Let the KMS accept the server

The server creates its own access. Its secret part never leaves it. Show the public
part and take it to the KMS:

```sh
qf kms certificate > server-1.pem
```

```sh
bao write auth/cert/certs/server-1 certificate=@server-1.pem token_policies=server-1 token_ttl=60s
```

To lock the server out later, delete this entry:

```sh
bao delete auth/cert/certs/server-1
```

## 3. Connect the server

`kms.pem` is the certificate of the authority that issued the certificate of the KMS.
Only that one counts, not the ones known to the system.

```sh
qf role activate keys
qf kms set --address https://kms.example.org:8200 --certificate kms.pem --key server-1
qf kms status
```

The connection is tried before you confirm. If you name another KMS or key later, all
existing volumes are switched over. The earlier KMS must still be reachable for that.
If one volume fails, it stays with the earlier one and is named.

If the same KMS gets another address, or a certificate from another authority, give the
order again with the new values. The volumes can be opened with either of them.

## 4. Give a Cube a volume

Add this to its manifest, see [try a Cube](try-a-cube.md):

```json
"volumes": [{ "name": "data", "path": "/var/lib/postgresql", "sizeMib": 2048 }]
```

The volume is created at the first start and takes its whole size on the disk at once.
A database never finds out later that the room was promised twice. The empty folder
belongs to the user of the program. Programs cannot be started from it.

```sh
qf volume list
```

## More room

Write a larger `sizeMib` into the manifest and start the Cube with it, or press **Change**
on its page. The volume grows when the new version starts, and keeps its data. The room is
taken at once, and the preview refuses more than the disk has.

A volume never gets smaller. A smaller number changes nothing, so the way back to the
former version of a Cube stays open.

## Delete a volume

Stopping a Cube never deletes its data. This is an order of its own:

```sh
qf cube stop db
qf role activate data-deletion
qf volume delete db data
```

## Limits

- **How the server proves itself to the KMS** depends on the security chip. If the
  installation uses it, the access only works on this very server. Otherwise it lies on
  the disk: whoever copies the disk has it until you lock the server out.
- **The connection to the KMS** is encrypted with X25519MLKEM768. Nobody can record it
  today and open it later with a quantum computer. The certificates of both sides do
  not withstand one yet.
- **An older copy** of the whole disk is not noticed. The encryption keeps data secret,
  it does not prove that it is the latest.
- Whoever is root on the running server can read open volumes.

## Not covered yet

| Missing | Planned with |
|---|---|
| Copies on several servers | several servers |
| Other kinds of KMS | after the prototype |
