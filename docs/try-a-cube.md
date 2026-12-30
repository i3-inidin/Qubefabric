# Try a Cube

**Only on a machine without real data.** You need Debian 13 with root rights. A
virtual machine is fine. The first two steps are explained in
[installation](installation.md).

## 1. Build and install

```sh
sudo apt install runc nftables cryptsetup-bin skopeo jq curl gcc git libssl-dev pkg-config
cargo build --workspace --release
target/release/qf account key admin.key
sudo target/release/qf-setup install admin admin.pub.pem
```

## 2. Fetch an image and sign in

```sh
mkdir images && sh tests/cube/images.sh images
qf login admin --key admin.key
qf role activate image-trust
qf role activate operation
qf whoami
```

Who may do what is explained in [permission](permission.md).

## 3. Approve the image

Create a key for images once. The server only gets its public part.

```sh
qf image key operator.pem
qf image trust operator.pub.pem
```

Then let the image be examined, decide and sign it:

```sh
qf image sign images/web --key operator.pem --source docker.io/nginxinc/nginx-unprivileged
```

This asks osv.dev for known weaknesses. Only names and versions of packages are sent.
Add `--offline` to send nothing.

Keep `operator.pem` secret. Whoever has it decides what may run. What the
signature proves is explained in [trust](trust.md).

## 4. Write a manifest

```sh
digest=$(jq -r '.manifests[0].digest' images/web/index.json)
cat > web.json <<EOF
{
  "version": 1,
  "label": "L1",
  "image": "$digest",
  "memoryMib": 64,
  "cpuPercent": 100,
  "processes": 64,
  "writable": [{ "path": "/tmp", "sizeMib": 32 }],
  "stopTimeoutSeconds": 10
}
EOF
```

| Field | Meaning |
|---|---|
| `image` | Digest of the image. A name such as `nginx:latest` is refused, because its content can change. |
| `command` | Optional. Replaces the command of the image. |
| `user` | Optional. A user of the image. Needed for images that begin as root and change the user themselves, because a Cube cannot do that. |
| `memoryMib`, `cpuPercent`, `processes` | Limits. 100 percent is one processor core. |
| `writable` | Temporary folders. Everything else is read-only. |
| `volumes` | Optional. Folders whose content is kept, encrypted. They need a key management service, see [volumes](volumes.md). |
| `stopTimeoutSeconds` | How long `qf cube stop` waits. Afterwards the Cube keeps running. |
| `restart` | Optional. With `false`, the Cube is not started again by itself. |
| `needs` | Optional. Names of Cubes that start before this one and stop after it, see [updates](updates.md#restart-of-the-server). |

## 5. Start, look, stop

```sh
qf cube start web --manifest web.json --images images/web
qf cube status web
qf cube log web
qf cube stop web
qf audit
```

Before every change, `qf` shows what would happen and waits for your `yes`.

The web server answers on port 8080, but only inside its own network. Use the
process number from the status:

```sh
sudo nsenter -t <process> -n curl http://127.0.0.1:8080/
```

From now on, the Cube is supposed to run. If its program ends or the server restarts,
it is started again until you stop it. If that does not work, `qf cube status web` says
why. The server keeps a copy of the image for this.

All of this is possible in the browser as well, see [web interface](web.md). To let two
Cubes talk to each other, continue with [connections](connections.md). How to bring a new
version is explained in [updates](updates.md).

## Run all tests

```sh
sudo env QF_THROWAWAY_MACHINE=yes sh tests/cube/run.sh target/release images
```

## 6. Remove everything

```sh
sudo qf-setup remove
```
