# A virtual machine as a Cube, with a very small system. Included by run.sh.
# shellcheck shell=sh disable=SC2154

qemu=mirror.gcr.io/tianon/qemu@sha256:78287932ca93d7d8a2b64ae7a33392351c2f7be16a2c7bb58ce37480040ae662
writes() { qf cube log vm --last 1000 2>&1 | grep -q -- "$1"; }
long() { # long <command...>: a machine takes its time
    for _ in $(seq 18); do eventually "$@" && return 0; done
    return 1
}
machine() { # machine <changes for jq>
    jq "$1" "$work/vm.json" >"$work/vm.new.json"
    qf cube start vm --manifest "$work/vm.new.json" --images "$folder"
}

echo "A virtual machine"
for role in operation forced-end image-trust connections internet commands accounts; do
    qf role activate "$role" >/dev/null
done
accept box "$work/operator.pem" --offline >/dev/null
shell greeter 'mkdir /tmp/www; echo "greetings to the guest" >/tmp/www/index.html; exec httpd -f -p 8000 -h /tmp/www' >/dev/null
qf image fetch "$qemu" >/dev/null 2>&1
long sh -c "! '$bin/qf-runtime' images | grep -q '^fetching'"
folder=$("$bin/qf-runtime" images | sed -n 's/^  Folder  //p' | head -n 1)
image=$("$bin/qf-runtime" images | sed -n 's/^  Image   //p' | head -n 1)
check "its image is accepted" qf image accept "$image"
# What the guest does at its first start.
cat >"$work/first" <<'GUEST'
#!/bin/sh
{
    echo "hello from the guest"
    wget -q -O - http://greeter:8000/
    wget -q -T 5 -O - http://example.org/ || echo "example.org is not reached"
    echo "keyboards: $(grep -c 'Handlers=.*kbd' /proc/bus/input/devices)"
} >/dev/ttyS0 2>&1
while read -r line; do echo "typed: $line" >/dev/ttyS0; done </dev/tty5 &
GUEST
jq -n --arg image "$image" --rawfile first "$work/first" '{
    version: 1, label: "L1", image: $image, memoryMib: 800, cpuPercent: 200, processes: 256,
    writable: [{ path: "/machine", sizeMib: 300 }], stopTimeoutSeconds: 90, restart: false,
    machine: {
        processors: 1, memoryMib: 256, folder: "/machine", diskGib: 1, ports: ["22"],
        from: "https://download.cirros-cloud.net/0.6.3/cirros-0.6.3-x86_64-disk.img",
        userData: $first
    }
}' >"$work/vm.json"
refuses "a machine needs more memory than it gives away" 1 machine '.memoryMib = 300'
check "the reason is named" grep -q "memoryMib must be 256 more" "$work/answer"
refuses "it has no command of its own" 1 machine '.command = ["/bin/sh"]'
refuses "its disk must lie in the Cube" 1 machine '.machine.folder = "/other"'
machine . >/dev/null 2>&1
check "without a way to its disk, it says what is missing" long writes \
    "Is this Cube allowed to reach download.cirros-cloud.net?"
check "and ends" patiently says vm "^State     ended, exit code 1"
for place in download.cirros-cloud.net github.com release-assets.githubusercontent.com; do
    qf internet allow vm --to "$place:443" >/dev/null
done
qf connection allow --from vm --to greeter --port 8000 >/dev/null
check "it starts" machine .
check "the preview describes it" grep -q "^Program   a virtual machine with 1 processors, 256 MiB memory" "$work/check"
if [ -e /dev/kvm ]; then
    check "only its own user can open the device" sh -c \
        "[ \"\$(stat -c '%a %u' /dev/qubefabric/vm-kvm)\" = \"600 \$(jq .firstUser '$data/vm/state.json')\" ]"
    check "no other Cube has it" sh -c "! nsenter -t '$(pid greeter)' -m ls /dev/kvm 2>/dev/null"
fi
check "its disk arrives" long writes "The disk is ready"
check "the guest starts, and does what it was told" long writes "hello from the guest"
[ "$failed" = 0 ] || qf cube log vm --last 1000 2>&1 | tail -n 80 | sed "s/^/        | /"
check "it reaches another Cube by its name" long writes "greetings to the guest"
check "but nothing that was not allowed" long writes "example.org is not reached"
[ ! -e /dev/kvm ] || check "the processor helps" sh -c \
    "! '$bin/qf-runtime' output vm 1000 '' | grep -qi 'could not access KVM\|failed to initialize kvm'"
banner() { nsenter -t "$(pid vm)" -n curl -s -m 5 telnet://127.0.0.1:22 </dev/null | grep -aq "^SSH-"; }
check "its port is that of the Cube" long banner
screen() { printf '%s' "$1" | "$bin/qf-runtime" machine-screen vm; }
screen "" >"$work/screen.json"
check "its screen can be seen" jq -e '.width > 300 and (.parts | length) > 0 and (.data | length) > 50' "$work/screen.json"
screen "$(jq -r .seen "$work/screen.json")" >"$work/again.json"
check "what was seen is not sent again" jq -e '[.parts[] | .[2] * .[3]] | (add // 0) <= 64 * 64 * 4' "$work/again.json"
press() { printf '%s' "$1" | "$bin/qf-runtime" machine-press vm; }
check "a key can be pressed" press '[{"key":"ret","down":true},{"key":"ret","down":false}]'
check "and the pointer moved" press '[{"x":0.5,"y":0.5},{"button":"left","down":true},{"button":"left","down":false}]'
refuses "an unknown key is refused" 1 press '[{"key":"nothing-like-that","down":true}]'
refuses "other orders for QEMU are refused" 1 press '[{"execute":"quit"}]'
refuses "a Cube without a machine has no screen" 1 sh -c "'$bin/qf-runtime' machine-screen greeter </dev/null"

echo "Its screen in the browser"
qf passkey add laptop >"$work/invited" 2>&1
# As after an update that has brought a new role.
check "a role can be missing" qf account roles admin \
    operation,forced-end,incidents,image-trust,connections,internet,keys,data-deletion,logs,accounts
invitation=$(grep -o "http[^ ]*#invite=[0-9a-f]*" "$work/invited")
node "$here/../web/machine.mjs" "$invitation" "${PICTURES:-$work}" || failed=1
check "every key arrived, and none twice" long writes \
    'typed: Hello: you? z_y "1" | ~ @ 100% (many more keys than it remembers)'
check "a text that was typed at once as well" long writes \
    "typed: from the field: a long text & more of it, without an end that gets lost"
[ "$failed" = 0 ] || qf cube log vm --last 30 2>&1 | sed "s/^/        | /"

echo "Its end"
check "it shuts down like with the power button" qf cube stop vm
check "the guest had the time for it" writes "The machine is off"
check "its device is gone" test ! -e /dev/qubefabric/vm-kvm
qf audit --last 50 >"$work/seen" 2>&1
check "the audit names who has used its keyboard" grep -q "admin  use-machine  cube vm  done" "$work/seen"
qf cube stop greeter --force >/dev/null 2>&1
