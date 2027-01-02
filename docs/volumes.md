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
| The security chip of the server is replaced or cleared | Start over as described in [installation](installation.md). The server then creates a new access, and the KMS must accept it as in step 2. An access key or the file of a service account has to be given again. The volumes keep their data. |
| The server is stolen | Withdraw its certificate in the KMS. From then on it cannot open any volume. |

Operation and backup of the KMS are not a task of Qubefabric. For the volumes
themselves, see [backups](backup.md).

## 1. Choose a KMS

| KMS | How the server proves itself | A quantum computer and a stolen disk |
|---|---|---|
| [OpenBao](https://openbao.org), or a Vault that speaks the same language, run by yourself | With a certificate that it creates itself | does not help |
| AWS KMS | With an access key that you create there | does not help |
| Azure Key Vault | With the secret of an application that you create there | could open the keys, because they are wrapped with RSA |
| Google Cloud KMS | With the file of a service account | does not help |
| OVHcloud KMS | With the secret of a service account, or the token of a local user | does not help |

Whoever runs the KMS can open all keys. With a provider on the internet, that is this
provider. Nothing but the keys of your volumes is sent there, never any data.

**The four providers on the internet have only been tested with imitations** that check
signature, secret, key and purpose the way their documentation describes it. Try them
with something unimportant first.

All of it can also be done in the web interface, on the page **Storage**.

## 2. Prepare it

### OpenBao

Run these commands there as its administrator. It must already run on another computer and
be reachable over HTTPS.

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

### AWS KMS

1. Create a symmetric key for encryption, and an alias like `alias/server-1`.
2. Create a user who may only do `kms:Encrypt` and `kms:Decrypt` with this key.
3. Create an access key for this user.

To lock the server out later, delete the access key.

### Azure Key Vault

1. Create an RSA key in the vault, with at least 2048 bits.
2. Register an application and create a client secret for it.
3. Let it wrap and unwrap with this key, for example with the role *Key Vault Crypto
   Service Encryption User*.

To lock the server out later, delete the secret. Azure secrets expire: give the order from
step 3 again with the new one in time.

### Google Cloud KMS

1. Create a key for symmetric encryption.
2. Create a service account with the role *Cloud KMS CryptoKey Encrypter/Decrypter* for
   this key.
3. Create a key file (JSON) for the service account.

To lock the server out later, delete the key of the service account.

### OVHcloud KMS

1. Order a KMS in the OVHcloud console. That makes an *OKMS domain* in one region. Choose another
   provider or region than that of your server if you can.
2. Create a key in it: symmetric (AES), 256 bits, for *encrypt* and *decrypt*. Note its ID.
3. Create an access for the server. One of these is enough:
   - a **service account**, under *Identity and Access Management*. Note the client ID and the
     secret. This is meant for servers.
   - a **local user** with a *personal access token*.
4. Create an access policy for this identity and your OKMS domain with two actions only:
   `okms:apikms:serviceKey/encrypt` and `okms:apikms:serviceKey/decrypt`.

The page of the OKMS domain shows its ID and the address of its region.

Service accounts sign in at `www.ovh.com`, and for a KMS in the USA at `us.ovhcloud.com`. If your
customer account is in Canada, write `ca.ovh.com/` before the client ID.

To lock the server out later, delete the service account or the token, or take the policy
away. Deactivating the key locks out everybody who uses it. **Never delete the key**, or the
data of all volumes is lost.

## 3. Connect the server

```sh
qf role activate keys
```

One of these:

```sh
qf kms set --address https://kms.example.org:8200 --certificate kms.pem --key server-1

qf kms set --provider aws --region eu-central-1 --account <access key ID> \
  --key alias/server-1

qf kms set --provider azure --address https://<name>.vault.azure.net \
  --tenant <ID> --account <ID of the application> --key server-1

qf kms set --provider google --account-file access.json \
  --key projects/<project>/locations/<place>/keyRings/<ring>/cryptoKeys/<key>

qf kms set --provider ovh --address https://eu-west-rbx.okms.ovh.net \
  --domain <ID of the OKMS domain> --account <client ID> --key <ID of the key>
```

With the token of a local user at OVHcloud, leave out `--account`.

Secrets are asked for and never shown. `qf kms status` says how the connection is doing.

`kms.pem` is the certificate of the authority that issued the certificate of your KMS.
Only that one counts, not the ones known to the system. For a provider on the internet it
is not needed. If your OpenBao uses namespaces or other paths, add `--namespace`,
`--sign-in <path>`, and write the path of the engine before the key:
`--key engine/server-1`.

The connection is tried before you confirm. If you name another KMS or key later, all
existing volumes are switched over. The earlier KMS must still be reachable for that.
If one volume fails, it stays with the earlier one and is named.

If the same KMS gets another address, or a certificate from another authority, give the
order again with the new values. The volumes can be opened with either of them.

The access to an earlier provider stays on the server, because old backups may need it.
Once you do not need those any more, end it at the provider.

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

It lies on the [partition](storage.md) that is chosen for new volumes. To choose another one for
this volume, add `"partition": "<name>"`. Later, an order moves it, see below.

## More room

Write a larger `sizeMib` into the manifest and start the Cube with it, or press **Change**
on its page. The volume grows when the new version starts, and keeps its data. The room is
taken at once, and the preview refuses more than the disk has.

A volume never gets smaller. A smaller number changes nothing, so the way back to the
former version of a Cube stays open.

## Move a volume

With [partitions](storage.md), a volume can move to another one. Its Cube has to be stopped:

```sh
qf cube stop db
qf volume move db data --to fast
```

The encrypted file is copied. Only when the copy is complete is it used, and the former one
deleted. `--to --server` stands for the disk of the server itself.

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
- **The connection to OpenBao** is encrypted with X25519MLKEM768. Nobody can record it
  today and open it later with a quantum computer. The providers on the internet decide
  themselves whether they use that. No certificate withstands such a computer yet.
- **An older copy** of the whole disk is not noticed. The encryption keeps data secret,
  it does not prove that it is the latest.
- Whoever is root on the running server can read open volumes.

## Not covered yet

| Missing | Planned with |
|---|---|
| Copies on several servers | several servers |
