# Try a Cube

**Only on a throwaway Linux machine.** Permissions and audit are still missing.

You need root rights, `runc`, `skopeo`, `jq`, cgroup version 2 and Rust.

## 1. Build and fetch an image

```sh
cargo build --workspace
mkdir images && sh tests/cube/images.sh images
```

## 2. Write a manifest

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

## 3. Start, look, stop

```sh
sudo target/debug/qf cube start web --manifest web.json --images images/web
sudo target/debug/qf cube status web
sudo target/debug/qf cube stop web
```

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
