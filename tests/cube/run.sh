#!/bin/sh
# Runs real containers as Cubes and checks what happens on the server.
#
# Usage: run.sh <folder with the built programs> <folder with test images>
# Needs root rights and changes the computer. Only for throwaway machines.
set -u
programs=$1
images=$2
data=/var/lib/qubefabric-prototype/cubes
groups=/sys/fs/cgroup/qubefabric-prototype
work=$(mktemp -d)
failed=0

if [ "${QF_THROWAWAY_MACHINE:-}" != yes ]; then
    echo "set QF_THROWAWAY_MACHINE=yes to confirm that this machine is disposable"
    exit 1
fi

qf() { "$programs/qf" "$@"; }
pass() { echo "  ok    $1"; }
fail() { echo "  FAIL  $1"; failed=1; }
check() { # check <text> <command...>
    text=$1
    shift
    if "$@" >"$work/check" 2>&1; then pass "$text"; else
        fail "$text"
        tail -n 5 "$work/check" | sed 's/^/        /'
    fi
}
refuses() { # refuses <text> <expected exit code> <command...>
    text=$1
    want=$2
    shift 2
    "$@" >"$work/check" 2>&1
    have=$?
    cp "$work/check" "$work/answer"
    if [ "$have" = "$want" ]; then pass "$text"; else
        fail "$text (exit code $have, expected $want)"
        sed 's/^/        /' "$work/check"
    fi
}
digest() { jq -r '.manifests[0].digest' "$images/$1/index.json"; }
manifest() { # manifest <image> <command as JSON or null>
    jq -n --arg image "$(digest "$1")" --argjson command "$2" '{
        version: 1, label: "L1", image: $image, command: $command,
        memoryMib: 64, cpuPercent: 100, processes: 64,
        writable: [{ path: "/tmp", sizeMib: 32 }], stopTimeoutSeconds: 5
    }' >"$work/$1.json"
}
start() { qf cube start "$1" --manifest "$work/$2.json" --images "$images/$2"; }
shell() { # shell <name> <script>: runs a script as a Cube
    manifest box "$(jq -n --arg script "$2" '["/bin/sh", "-c", $script]')"
    start "$1" box
}
pid() { jq -r '.phase.pid' "$data/$1/state.json"; }
says() { qf cube status "$1" 2>&1 | grep -q -- "$2"; }
eventually() { # eventually <command...>: gives it up to ten seconds
    for _ in $(seq 100); do
        "$@" && return 0
        sleep 0.1
    done
    return 1
}
only_loopback() { # only_loopback <pid>: no other network device exists
    [ "$(nsenter -t "$1" -n ip -o link | cut -d: -f2 | tr -d ' ')" = lo ]
}
identity() { qf cube status web | sed -n 's/^Identity  //p'; }
no_stray_key() { # only the issuer stores a private key
    # Libraries inside the image contain the words as well, but no key.
    grep -rl 'PRIVATE KEY' /var/lib/qubefabric-prototype /run/qubefabric-prototype |
        grep -v "^$data/web/bundle/rootfs/" >"$work/keys"
    cat "$work/keys"
    [ "$(cat "$work/keys")" = /var/lib/qubefabric-prototype/issuer/key.pem ] &&
        ! grep -rlx -- '-----BEGIN PRIVATE KEY-----' "$data"
}
nothing_left() { # nothing_left <name>
    ! ls -d "$groups/$1"-* 2>/dev/null && ! ls -d "$data/$1/bundle" 2>/dev/null
}

echo "Only approved images"
manifest web null
refuses "without a trusted key nothing starts" 1 start web web
check "a key is created" qf image key "$work/operator.pem"
refuses "an existing key is not overwritten" 1 qf image key "$work/operator.pem"
check "the secret part is private" sh -c "[ \$(stat -c %a '$work/operator.pem') = 600 ]"
refuses "the secret part cannot be trusted by mistake" 1 qf image trust "$work/operator.pem"
check "the public part is trusted" qf image trust "$work/operator.pub.pem"
refuses "an unsigned image is refused" 1 start web web
check "the reason is named" grep -q "not signed by a trusted key" "$work/answer"
qf image key "$work/stranger.pem" >/dev/null
qf image sign "$images/web" --key "$work/stranger.pem" >/dev/null
refuses "an image signed by a stranger is refused" 1 start web web
check "an image is signed" qf image sign "$images/web" --key "$work/operator.pem"
check "another image is signed" qf image sign "$images/box" --key "$work/operator.pem"

echo "A web server from a public image"
check "starts" start web web
one=$(pid web)
check "is reported as running" says web "State     running"
check "answers inside its own network" \
    eventually nsenter -t "$one" -n curl -fsS -o /dev/null http://127.0.0.1:8080/
check "has no way out of its network" only_loopback "$one"
check "belongs to a user number of its own" sh -c "[ \$(stat -c %u /proc/$one) -ge 1879048192 ]"
check "has no special rights" grep -qx 'CapBnd:	0000000000000000' "/proc/$one/status"
check "cannot gain rights" grep -qx 'NoNewPrivs:	1' "/proc/$one/status"
check "has a filter for kernel functions" grep -qx 'Seccomp:	2' "/proc/$one/status"
if [ "$failed" != 0 ]; then
    qf cube status web
    tail -n 30 "$data/web/output.log"
fi
refuses "cannot be started twice" 1 start web web
first=$(identity)
check "has an identity" test -n "$first"
check "keeps its key out of the file system" no_stray_key
check "stops in order" qf cube stop web
check "ended by itself" says web "exit code 0"
check "is gone" sh -c "! kill -0 $one"
check "leaves nothing behind" nothing_left web
check "starts again" start web web
check "is a new run" says web "Instance  web-2"
second=$(identity)
check "has a new identity" sh -c "[ -n '$second' ] && [ '$second' != '$first' ]"
operator=$(qf image trusted)
check "the key is no longer trusted" qf image distrust "$operator"
check "the running Cube continues" says web "State     running"
check "stops again" qf cube stop web
refuses "does not start any more" 1 start web web
check "the key is trusted again" qf image trust "$work/operator.pub.pem"

echo "A program that ignores the request to stop"
check "starts" shell stubborn 'trap "" TERM; while :; do sleep 1; done'
sleep 1
refuses "is reported as still running, not as stopped" 4 qf cube stop stubborn
check "the reason is named" grep -q "does not react" "$work/answer"
check "was not harmed" says stubborn "State     running"
check "ends when forced" qf cube stop stubborn --force
check "is reported as killed" says stubborn "killed (signal 9)"
check "leaves nothing behind" nothing_left stubborn

echo "A program that needs time to finish its work"
check "starts" shell careful 'trap "sleep 8; exit 0" TERM; while :; do sleep 1; done'
refuses "is still running when the time is up" 4 qf cube stop careful
check "is told apart from one that does not react" grep -q "was asked to stop" "$work/answer"
check "finishes its work and ends by itself" eventually says careful "exit code 0"
check "leaves nothing behind" nothing_left careful

echo "Asking twice"
check "starts" shell twice 'trap "echo asked" TERM; while :; do sleep 1; done'
refuses "the first request is noticed" 4 qf cube stop twice
refuses "the second request only waits" 4 qf cube stop twice
check "the program was asked once" sh -c "[ \$(grep -c asked '$data/twice/output.log') = 1 ]"
check "its output is private" sh -c "[ \$(stat -c %a '$data/twice/output.log') = 600 ]"
check "ends when forced" qf cube stop twice --force

echo "A program that tries to break out"
shell probe '
    try() { if sh -c "$2" 2>/dev/null; then echo "OPEN $1"; else echo "closed $1"; fi; }
    try "write to the image" "echo x > /etc/passwd"
    try "mount" "mount -t tmpfs none /tmp"
    try "new namespace" "unshare -r true"
    try "device file" "mknod /tmp/disk b 8 0"
    try "kernel setting" "echo 1 > /proc/sys/kernel/panic"
    try "host name" "hostname other"
    try "foreign processes" "[ \$(ls /proc | grep -c ^[0-9]) -gt 6 ]"
    echo ok > /tmp/file && echo "writable $(cat /tmp/file)"' >/dev/null
check "ends by itself" eventually says probe "exit code 0"
check "kept its output" grep -q "writable ok" "$data/probe/output.log"
check "found every way closed" sh -c \
    "[ \$(grep -c ^closed '$data/probe/output.log') = 7 ] && ! grep ^OPEN '$data/probe/output.log'"

echo "Failures"
check "a crash is started" shell crash 'exit 7'
check "a crash is reported with its exit code" eventually says crash "exit code 7"
check "a memory hog is started" shell hog 'x=a; while :; do x=$x$x; done'
check "a memory hog is ended at its limit" eventually says hog "killed (signal 9)"
manifest box '["/missing"]'
refuses "a missing program is refused" 1 start missing box
check "the reason is kept" says missing "start failed"
check "nothing is left of it" nothing_left missing

cp -r "$images/box" "$work/damaged"
layer=$(jq -r '.layers[0].digest | sub("sha256:"; "")' \
    "$work/damaged/blobs/sha256/$(digest box | cut -d: -f2)")
printf 'X' | dd of="$work/damaged/blobs/sha256/$layer" bs=1 seek=5000 conv=notrunc 2>/dev/null
manifest box '["/bin/true"]'
refuses "a changed image is refused despite its signature" 1 \
    qf cube start changed --manifest "$work/box.json" --images "$work/damaged"
check "nothing is left of it" nothing_left changed

echo "A supervisor that disappears"
check "starts" shell orphan 'trap "exit 0" TERM; while :; do sleep 1; done'
sleep 1
pkill -KILL -f 'qf-runtime supervise orphan'
check "the Cube is still reported as running" says orphan "State     running"
check "the missing supervisor is reported" says orphan "nobody watches"
check "stopping still works" qf cube stop orphan
check "leaves nothing behind" nothing_left orphan

check "no process of a Cube is left on the server" sh -c \
    "! pgrep -f '[q]f-runtime supervise' && [ -z \"\$(runc --root /run/qubefabric-prototype/runc list -q)\" ]"
rm -r "$work"
[ "$failed" = 0 ] && echo "all Cube tests passed"
exit "$failed"
