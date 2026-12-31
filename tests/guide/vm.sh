#!/bin/sh
# A fresh Debian 13 without a security chip, on which walk.sh follows the guide.
# Usage: vm.sh <branch>
# Needs KVM, QEMU and cloud-localds. Changes nothing outside the machine.
set -u
here=$(cd "$(dirname "$0")" && pwd)
branch=$1
work=$(mktemp -d)
image=https://cloud.debian.org/images/cloud/trixie/20261217-2695/debian-13-generic-amd64-20261217-2695.qcow2
sum=9f1a8c1fbca490070086a4c815400a9e6da6815aabe14cc855f295177feb51b4d24eb88beeafcd8979231f7b0571b03cea264aa4a1c4eb8e18fcbcf8fb953c96
failed=0
trap 'kill $(cat "$work"/*.pid 2>/dev/null) 2>/dev/null; rm -rf "$work"' EXIT

vm() {
    ssh -q -i "$work/key" -p 2222 -o StrictHostKeyChecking=no -o ConnectTimeout=3 \
        -o UserKnownHostsFile=/dev/null admin@127.0.0.1 "$@"
}
reachable() {
    for _ in $(seq 180); do
        vm true && return 0
        sleep 1
    done
    tail -n 30 "$work/console.log"
    return 1
}
part() {
    echo "== $1"
    vm "sh guide/walk.sh $*" || failed=1
}
visit() { # visit <text> <words> <curl arguments...>: a visitor from outside
    text=$1
    words=$2
    shift 2
    for _ in $(seq 30); do
        curl -s -m 5 "$@" | grep -q "$words" && echo "  ok    $text" && return
        sleep 1
    done
    echo "  FAIL  $text"
    curl -sv -m 5 "$@" 2>&1 | tail -n 15
    failed=1
}

curl -fsSL -o "$work/disk.qcow2" "$image"
echo "$sum  $work/disk.qcow2" | sha512sum --check --quiet || exit 1
qemu-img resize -q "$work/disk.qcow2" 20G
ssh-keygen -q -t ed25519 -N '' -f "$work/key"
cat >"$work/user" <<END
#cloud-config
users:
  - name: admin
    shell: /bin/bash
    sudo: ALL=(ALL) NOPASSWD:ALL
    ssh_authorized_keys: ["$(cat "$work/key.pub")"]
END
printf 'instance-id: guide\nlocal-hostname: server\n' >"$work/meta"
cloud-localds "$work/seed.img" "$work/user" "$work/meta"
qemu-system-x86_64 -enable-kvm -cpu host -smp 2 -m 4096 -display none \
    -serial "file:$work/console.log" -pidfile "$work/vm.pid" -daemonize \
    -drive "file=$work/disk.qcow2,if=virtio" -drive "file=$work/seed.img,if=virtio,format=raw" \
    -nic "user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:2222-:22,hostfwd=tcp:127.0.0.1:18080-:8080,hostfwd=tcp:127.0.0.1:18443-:443"
reachable || exit 1
vm 'cloud-init status --wait' >/dev/null
tar -C "$here/.." -c guide | vm 'tar -x'

part build "$branch"
part install
part cube
visit "the page is there from outside" "Welcome to nginx" http://127.0.0.1:18080/
# The way without opening a firewall: through a tunnel.
ssh -q -i "$work/key" -p 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
    -N -L 8080:localhost:8080 admin@127.0.0.1 &
echo $! >"$work/page.pid"
visit "the page is there through a tunnel" "Welcome to nginx" http://localhost:8080/
kill "$(cat "$work/page.pid")"
part guest
part site
visit "the website is there from outside" "Welcome to nginx" -k \
    --resolve www.example.org:18443:127.0.0.1 https://www.example.org:18443/
ssh -q -i "$work/key" -p 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
    -N -L 7480:localhost:7480 admin@127.0.0.1 &
echo $! >"$work/tunnel.pid"
visit "the web interface is there through a tunnel" "Qubefabric" http://localhost:7480/
echo "== The server restarts"
begin=$(date +%s)
before=$(vm cat /proc/sys/kernel/random/boot_id)
vm sudo systemctl reboot
for _ in $(seq 120); do
    now=$(vm cat /proc/sys/kernel/random/boot_id) && [ -n "$now" ] && [ "$now" != "$before" ] && break
    sleep 1
done
took=$(($(date +%s) - begin))
echo "  the restart took $took seconds"
[ "$took" -lt 60 ] || failed=1
part after
visit "the website is there again" "Welcome to nginx" -k \
    --resolve www.example.org:18443:127.0.0.1 https://www.example.org:18443/
part remove
[ "$failed" = 0 ] && echo "the guide works"
exit "$failed"
