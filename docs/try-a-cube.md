# Try a Cube

This guide does every step by hand. The [easy way](installation.md#the-easy-way) is a script
that does all of it.

**Only on a machine without real data.** You need Debian 13 on a 64-bit PC processor.
A virtual machine is fine, a rented one as well. A container, such as LXC, is not enough.
Sign in as an ordinary user who may use `sudo`. The first two steps are explained in
[installation](installation.md).

## 1. Build and install

```sh
sudo apt update
sudo apt install git rustup gcc libssl-dev pkg-config \
    runc iproute2 nftables cryptsetup-bin e2fsprogs skopeo jq curl
git clone --branch area-6 https://github.com/i3-inidin/Qubefabric.git
cd Qubefabric
cargo build --workspace --release
target/release/qf account key admin.key
sudo target/release/qf-setup install admin admin.pub.pem
```

Most rented servers have no security chip. The last command then says so and asks you to
add `--without-chip`. What is missing without it is explained in
[installation](installation.md#protection-against-an-older-state).

## 2. Fetch an image and sign in

```sh
mkdir images && sh tests/cube/images.sh images
qf login admin --key admin.key
qf role activate image-trust
qf role activate operation
qf whoami
```

Your session is kept in a private folder in memory, which the system provides when you
sign in to the server directly. After `su` or `sudo -i` it is missing. `qf` then names
the command that provides it. From then on it exists all the time, so end your session
with `qf logout` when you leave.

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
| `label` | How much protection the data needs, `L1` or `L2`, see [labels](labels.md). |
| `image` | Digest of the image. A name such as `nginx:latest` is refused, because its content can change. |
| `command` | Optional. Replaces the command of the image. |
| `environment` | Optional. Variables for the program, for example `{ "MODE": "test" }`. They replace those of the image. |
| `secrets` | Optional. Names of secrets, see [below](#passwords-and-other-secrets). |
| `user` | Optional. A user of the image. Needed for images that begin as root and change the user themselves, because a Cube cannot do that. |
| `memoryMib`, `cpuPercent`, `processes` | Limits. 100 percent is one processor core. |
| `writable` | Temporary folders. Everything else is read-only. |
| `volumes` | Optional. Folders whose content is kept, encrypted. They need a key management service, see [volumes](volumes.md). |
| `stopTimeoutSeconds` | How long `qf cube stop` waits. Afterwards the Cube keeps running. |
| `restart` | Optional. With `false`, the Cube is not started again by itself. |
| `needs` | Optional. Names of Cubes that start before this one and stop after it, see [updates](updates.md#restart-of-the-server). |
| `files`, `health`, `schedule`, `diskMibPerSecond`, `networkMbitPerSecond` | Optional. Its own files, how to see that it works, when it runs, and further limits, see [settings](cubes.md). |

### Passwords and other secrets

A manifest can be read by everybody who may look at this server. So a password does
not belong into it. Store it on its own and only name it in the manifest:

```sh
qf role activate operation
qf secret set db-password
```

```json
"secrets": [{ "name": "db-password", "variable": "POSTGRES_PASSWORD" }]
```

The program finds it in the file `/run/secrets/db-password` and, because a variable is
named here, in this variable as well. Several Cubes can use the same secret. Its content
is never shown again. After a change, a Cube gets the new content with its next start.

### Ports

A program may use every port in the network of its Cube, also those below 1024. It needs no
right for that, because nobody else uses this network. The ports of the server are not
affected.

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

To see it in a browser, open a port of the server for it. **Everybody who reaches the
server can then reach this Cube**, without encryption, so close the port afterwards:

```sh
qf role activate internet
qf port open 8080 --to web:8080
```

The page is at `http://<server>:8080`. Qubefabric does not change the firewall. If there is
one on the server or at your provider, open the port there as well, for example:

```sh
sudo ufw allow 8080/tcp
```

Without opening the firewall, a tunnel shows the page at `http://localhost:8080` on your own
computer, as long as this runs there:

```sh
ssh -L 8080:localhost:8080 <server>
```

For a real website with a certificate, see [internet](internet.md#publishing-a-website).

```sh
qf port close 8080
```

From now on, the Cube is supposed to run. If its program ends or the server restarts,
it is started again until you stop it. If that does not work, `qf cube status web` says
why. The server keeps a copy of the image for this.

A Cube that nobody needs any more is deleted together with its volumes and everything
that was permitted to it:

```sh
qf role activate data-deletion
qf cube stop web
qf cube remove web
```

All of this is possible in the browser as well, see [web interface](web.md). How to bring
a new version is explained in [updates](updates.md).

## 6. Let a second Cube visit the first one

This one asks for the page every five seconds and writes down what it gets:

```sh
qf image sign images/box --key operator.pem --source docker.io/library/busybox
digest=$(jq -r '.manifests[0].digest' images/box/index.json)
cat > guest.json <<EOF
{
  "version": 1,
  "label": "L1",
  "image": "$digest",
  "command": ["/bin/sh", "-c",
    "trap exit TERM; while true; do wget -T 3 -qO- http://web:8080/ | grep title || echo no answer; sleep 5; done"],
  "memoryMib": 32,
  "cpuPercent": 50,
  "processes": 16,
  "stopTimeoutSeconds": 15
}
EOF
qf cube start guest --manifest guest.json --images images/box
qf cube log guest
```

`trap exit TERM` lets the script end when it is asked to. A program that ignores this
keeps running after `qf cube stop`, until you add `--force`.

The guest gets no answer, because nobody has allowed it. Allow it, wait a moment and look again:

```sh
qf role activate connections
qf connection allow --from guest --to web --port 8080
qf cube log guest
```

More about this is explained in [connections](connections.md).

## Run all tests

```sh
sudo env QF_THROWAWAY_MACHINE=yes sh tests/cube/run.sh target/release images
```

## 7. Remove everything

```sh
sudo qf-setup remove
```
