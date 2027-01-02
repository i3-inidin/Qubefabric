# A fresh Debian 13 in a virtual machine. Included by tests that need one.
# Needs KVM, QEMU and cloud-localds. Changes nothing outside the machine.
# shellcheck shell=sh

work=$(mktemp -d)
image=https://cloud.debian.org/images/cloud/trixie/20261217-2695/debian-13-generic-amd64-20261217-2695.qcow2
sum=9f1a8c1fbca490070086a4c815400a9e6da6815aabe14cc855f295177feb51b4d24eb88beeafcd8979231f7b0571b03cea264aa4a1c4eb8e18fcbcf8fb953c96
trap 'kill $(cat "$work"/*.pid 2>/dev/null) 2>/dev/null; rm -rf "$work"' EXIT

vm() {
    ssh -q -i "$work/key" -p 2222 -o StrictHostKeyChecking=no -o ConnectTimeout=3 \
        -o UserKnownHostsFile=/dev/null "$person@127.0.0.1" "$@"
}
reachable() {
    for _ in $(seq 180); do
        vm true && return 0
        sleep 1
    done
    tail -n 30 "$work/console.log"
    return 1
}
tunnel() { # tunnel <name> <port>: the port of the machine is there on this computer
    ssh -q -i "$work/key" -p 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
        -N -L "$2:localhost:$2" "$person@127.0.0.1" &
    echo $! >"$work/$1.pid"
}
# In $further, a test can name the sizes of further disks. They are /dev/vdc, /dev/vdd …
# begin_machine <person> <memory in MiB> <size of the disk> [<further ports>]
begin_machine() {
    person=$1
    curl -fsSL -o "$work/disk.qcow2" "$image"
    echo "$sum  $work/disk.qcow2" | sha512sum --check --quiet || return 1
    qemu-img resize -q "$work/disk.qcow2" "$3"
    ssh-keygen -q -t ed25519 -N '' -f "$work/key"
    rights='sudo: ALL=(ALL) NOPASSWD:ALL'
    [ "$person" != root ] || rights='lock_passwd: true'
    cat >"$work/user" <<END
#cloud-config
disable_root: false
users:
  - name: $person
    shell: /bin/bash
    $rights
    ssh_authorized_keys: ["$(cat "$work/key.pub")"]
END
    printf 'instance-id: test\nlocal-hostname: server\n' >"$work/meta"
    cloud-localds "$work/seed.img" "$work/user" "$work/meta"
    drives=''
    for size in ${further:-}; do
        file=$work/further-${#drives}.img
        truncate --size "$size" "$file"
        drives="$drives -drive file=$file,if=virtio,format=raw"
    done
    # shellcheck disable=SC2086
    qemu-system-x86_64 -enable-kvm -cpu host -smp 2 -m "$2" -display none \
        -serial "file:$work/console.log" -pidfile "$work/vm.pid" -daemonize \
        -drive "file=$work/disk.qcow2,if=virtio" -drive "file=$work/seed.img,if=virtio,format=raw" $drives \
        -nic "user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:2222-:22${4:-}"
    reachable || return 1
    vm 'cloud-init status --wait' >/dev/null
}
