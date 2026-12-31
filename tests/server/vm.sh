#!/bin/sh
# Installs Qubefabric in a virtual machine with Debian 13 and a security chip,
# restarts the machine, resets it to an older state and removes everything.
#
# Usage: vm.sh <folder with the built programs> <folder with test images>
# Needs KVM, QEMU, swtpm and cloud-localds. Changes nothing outside the machine.
set -u
here=$(cd "$(dirname "$0")" && pwd)
programs=$1
images=$2
work=$(mktemp -d)
image=https://cloud.debian.org/images/cloud/trixie/20261217-2695/debian-13-generic-amd64-20261217-2695.qcow2
sum=9f1a8c1fbca490070086a4c815400a9e6da6815aabe14cc855f295177feb51b4d24eb88beeafcd8979231f7b0571b03cea264aa4a1c4eb8e18fcbcf8fb953c96
failed=0
kms=$work/kms
. "$here/../kms/bao.sh"
trap 'docker rm -f kms >/dev/null 2>&1; kill $(cat "$work"/*.pid 2>/dev/null) 2>/dev/null; rm -rf "$work"' EXIT

vm() { # vm <command>: runs it as an ordinary user who may use sudo
    ssh -q -i "$work/key" -p 2222 -o StrictHostKeyChecking=no -o ConnectTimeout=3 \
        -o UserKnownHostsFile=/dev/null admin@127.0.0.1 "$@"
}
reachable() { # waits up to a minute
    for _ in $(seq 120); do
        vm true && return 0
        sleep 0.5
    done
    tail -n 30 "$work/console.log"
    return 1
}
boot() {
    swtpm socket --tpm2 --tpmstate "dir=$work/chip" --pid "file=$work/chip.pid" \
        --ctrl "type=unixio,path=$work/chip.sock" --daemon
    qemu-system-x86_64 -enable-kvm -cpu host -smp 2 -m 2048 -display none \
        -serial "file:$work/console.log" -pidfile "$work/vm.pid" -daemonize \
        -drive "file=$work/disk.qcow2,if=virtio" \
        -drive "file=$work/seed.img,if=virtio,format=raw" \
        -nic user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:2222-:22 \
        -chardev "socket,id=chip,path=$work/chip.sock" \
        -tpmdev emulator,id=chip,chardev=chip -device tpm-crb,tpmdev=chip
    reachable
}
restart() { # restart [<part>]: restarts the machine and proves that it really happened
    before=$(vm cat /proc/sys/kernel/random/boot_id)
    if [ -n "${1:-}" ]; then part "$1"; else vm sudo systemctl reboot; fi
    begin=$(date +%s)
    for _ in $(seq 120); do
        now=$(vm cat /proc/sys/kernel/random/boot_id) && [ -n "$before" ] &&
            [ -n "$now" ] && [ "$now" != "$before" ] && break
        sleep 0.5
    done
    took=$(($(date +%s) - begin))
    if [ -z "${now:-}" ] || [ "$now" = "$before" ]; then
        echo "  FAIL  the machine did not restart"
        failed=1
    elif [ "$took" -gt 60 ]; then
        echo "  FAIL  the restart took $took seconds"
        failed=1
    fi
}
part() { # part <name>: runs one part of the test inside the machine
    vm "sudo sh test/inside.sh $1" || failed=1
}

curl -fsSL -o "$work/disk.qcow2" "$image"
echo "$sum  $work/disk.qcow2" | sha512sum --check --quiet || exit 1
qemu-img resize -q "$work/disk.qcow2" 8G
ssh-keygen -q -t ed25519 -N '' -f "$work/key"
cat >"$work/user" <<EOF
#cloud-config
users:
  - name: admin
    shell: /bin/bash
    sudo: ALL=(ALL) NOPASSWD:ALL
    ssh_authorized_keys: ["$(cat "$work/key.pub")"]
packages: [runc, jq, nftables, cryptsetup-bin]
EOF
printf 'instance-id: test\nlocal-hostname: server\n' >"$work/meta"
cloud-localds "$work/seed.img" "$work/user" "$work/meta"
mkdir "$work/chip"
kms_start &
boot || exit 1
wait
vm 'cloud-init status --wait' >/dev/null

mkdir "$work/test"
cp "$here/inside.sh" "$here/lib.sh" "$here/chip.sh" "$here/chip.py" "$work/test"
for name in qf qf-api qf-audit qf-certificates qf-endpoint qf-gateway qf-host qf-images qf-issuer qf-keys qf-local qf-runtime qf-setup qf-sign-image qf-web; do
    cp "$programs/$name" "$work/test"
done
strip "$work"/test/qf*
cp -r "$images" "$work/test/images"
tar -C "$work" -cz test | vm 'tar -xz'

part chip
part install
part cube
part update
kms_key server
vm sudo cat server.pem >"$work/server.pem"
kms_accept "$work/server.pem" server
vm tee ca.pem <"$kms/ca.pem" >/dev/null
part database
echo "== The server restarts, nobody signs in, and the KMS is not ready"
kms_seal
restart
part restarted
kms_unseal
part continued
echo "== The server restarts on order, once nobody is connected any more"
restart planned
part returned
part reset
part remove
restart
part removed
[ "$failed" = 0 ] && echo "all server tests passed"
exit "$failed"
