# Runs a virtual machine in its Cube: prepares the disk, starts QEMU, and turns a wish to
# end into pressing the power button.
# Usage: <folder> <GiB> <address of a disk, or empty> <uefi, or empty> <options for QEMU...>
# shellcheck shell=sh
set -eu
folder=$1 size=$2 from=$3 firmware=$4
shift 4
disk=$folder/disk.qcow2
new=$folder/disk.new
trap 'exit 143' TERM INT

# A program in the foreground would delay the wish to end.
patiently() {
    "$@" &
    wait $!
}

rm -f "$new"
if [ ! -e "$disk" ]; then
    if [ -n "$from" ]; then
        echo "The disk is being copied from $from"
        patiently qemu-img convert -O qcow2 "$from" "$new" || {
            place=${from#*://}
            echo "The disk was not fetched. Is this Cube allowed to reach ${place%%/*}?"
            echo "That is decided on the page Egress, or with: qf internet allow"
            exit 1
        }
        patiently qemu-img resize -q "$new" "${size}G"
    else
        patiently qemu-img create -q -f qcow2 "$new" "${size}G"
    fi
    mv "$new" "$disk"
    echo "The disk is ready"
fi
# It can grow. QEMU refuses to make it smaller, and then it stays as it is.
patiently qemu-img resize -q "$disk" "${size}G" 2>/dev/null || true
if [ -n "$firmware" ]; then
    [ -e "$folder/firmware" ] || cp /usr/share/OVMF/OVMF_VARS_4M.ms.fd "$folder/firmware"
    mkdir -p "$folder/tpm"
    swtpm socket --tpm2 --daemon --tpmstate "dir=$folder/tpm" \
        --ctrl type=unixio,path=/run/machine/tpm
fi
mkfifo /run/machine/power.in /run/machine/power.out
qemu-system-x86_64 "$@" </dev/null &
machine=$!
trap 'echo "The machine is asked to shut down"; echo system_powerdown >/run/machine/power.in' TERM INT
code=0
while kill -0 "$machine" 2>/dev/null; do
    code=0
    wait "$machine" || code=$?
done
echo "The machine is off"
exit "$code"
