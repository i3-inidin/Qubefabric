# Try a Cube

**Only on a throwaway Linux machine.** There is no installation yet, and nothing
starts by itself after a restart.

You need root rights, `runc`, `skopeo`, `jq`, cgroup version 2, Rust, and
OpenSSL 3.5 or newer with its development files (`libssl-dev`, `pkg-config`).
Debian 13 has all of them.

## 1. Build and fetch an image

```sh
cargo build --workspace
mkdir images && sh tests/cube/images.sh images
```

## 2. Create the first administrator and start the service

`qf` works as an ordinary user. Only the service needs root rights.

```sh
target/debug/qf account key admin.key
sudo target/debug/qf-api setup admin admin.pub.pem
sudo target/debug/qf-api serve
```

The service keeps running in this terminal. Use a second one from here on:

```sh
target/debug/qf login admin --key admin.key
target/debug/qf role activate image-trust
target/debug/qf role activate operation
target/debug/qf whoami
```

Who may do what is explained in [permission](permission.md).

## 3. Approve the image

Create a key for images once. The server only gets its public part.

```sh
target/debug/qf image key operator.pem
target/debug/qf image trust operator.pub.pem
```

Then check the image completely and sign it:

```sh
target/debug/qf image sign images/web --key operator.pem
```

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
| `memoryMib`, `cpuPercent`, `processes` | Limits. 100 percent is one processor core. |
| `writable` | Temporary folders. Everything else is read-only. |
| `stopTimeoutSeconds` | How long `qf cube stop` waits. Afterwards the Cube keeps running. |

## 5. Start, look, stop

```sh
target/debug/qf cube start web --manifest web.json --images images/web
target/debug/qf cube status web
target/debug/qf cube stop web
target/debug/qf audit
```

Before every change, `qf` shows what would happen and waits for your `yes`.

The web server answers on port 8080, but only inside its own network. Use the
process number from the status:

```sh
sudo nsenter -t <process> -n curl http://127.0.0.1:8080/
```

Its output is in `/var/lib/qubefabric-prototype/cubes/web/output.log`.

## Run all tests

```sh
sudo env QF_THROWAWAY_MACHINE=yes sh tests/cube/run.sh target/debug images
```
