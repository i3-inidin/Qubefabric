#!/bin/sh
# Tries three Cubes with a kernel of their own in user space (gVisor).
#
# Usage: trial.sh <folder with the built programs> <folder with test images>
# Replaces runc on this computer. Only for throwaway machines.
set -u
if [ "${QF_THROWAWAY_MACHINE:-}" != yes ]; then
    echo "set QF_THROWAWAY_MACHINE=yes to confirm that this machine is disposable"
    exit 1
fi
here=$(cd "$(dirname "$0")" && pwd)
data=/var/lib/qubefabric-prototype/cubes
work=$(mktemp -d)
images=$2
# The services have users of their own and must reach the programs.
chmod 755 "$work"
mkdir "$work/bin"
cp "$1"/qf "$1"/qf-* "$work/bin"
bin=$work/bin
password="only for tests"
failed=0

# Qubefabric looks for runc here. The network of the Cube stays the one that the
# endpoint has prepared.
for place in /usr/sbin/runc /usr/bin/runc; do
    [ ! -e "$place" ] || mv "$place" "$place.away"
done
cat >/usr/bin/runc <<'END'
#!/bin/sh
exec "$(command -v runsc)" --network=host "$@"
END
chmod 755 /usr/bin/runc

pass() { echo "  ok    $1"; }
check() { # check <text> <command...>
    text=$1
    shift
    if "$@" >"$work/output" 2>&1; then pass "$text"; else
        echo "  FAIL  $text"
        failed=1
        tail -n 5 "$work/output" | sed 's/^/        /'
    fi
}
eventually() {
    for _ in $(seq 100); do
        "$@" && return 0
        sleep 0.1
    done
    return 1
}
# Without a person: this is about isolation, not about permission.
helper() { timeout 25 "$bin/qf-runtime" "$@"; }
start() { # start <name> <image> <script> [<memory>]
    digest=$(jq -r '.manifests[0].digest' "$images/$2/index.json")
    jq -n --arg image "$digest" --arg script "$3" --argjson memory "${4:-512}" '{
        version: 1, label: "L1", image: $image, command: ["/bin/sh", "-c", $script],
        user: "postgres", memoryMib: $memory, cpuPercent: 200, processes: 256,
        writable: [{ path: "/tmp", sizeMib: 32 }, { path: "/var/lib/postgresql", sizeMib: 128 },
            { path: "/var/run/postgresql", sizeMib: 1 }], stopTimeoutSeconds: 10, restart: false
    }' | helper start "$1" "$images/$2"
}
last() { # last <name> <text>: the Cube says this now
    tail -n 1 "$data/$1/output.log" | grep -q -- "$2"
}
said() { grep -q -- "$2" "$data/$1/output.log"; }

"$bin/qf-host" 2>"$work/host.log" &
service=$!
eventually test -S /run/qubefabric-prototype/api.sock
printf 'a passphrase for tests\na passphrase for tests\n' | "$bin/qf" account key "$work/admin.key" >/dev/null
echo yes | "$bin/qf-setup" start-over admin "$work/admin.pub.pem" >/dev/null
"$bin/qf" image key "$work/images.pem" >/dev/null
echo yes | "$bin/qf" image sign "$images/postgres" --key "$work/images.pem" --source test --offline >/dev/null
if ! helper trust <"$work/images.pub.pem"; then
    cat "$work/host.log"
    exit 1
fi

echo "Three Cubes, each with a kernel of its own"
login="export PGPASSWORD='$password' PGCONNECT_TIMEOUT=2"
ask="psql -h db -U postgres"
client="trap 'exit 0' TERM; $login; echo \"kernel \$(uname -r)\"
while :; do
    if $ask -tAc 'select 1' >/dev/null 2>&1; then echo answered; else echo refused; fi
    sleep 1
done"
check "the database starts" start db postgres \
    "POSTGRES_PASSWORD='$password' exec docker-entrypoint.sh postgres"
check "the application starts" start app postgres "$client"
check "a third Cube starts" start other postgres "$client"
check "its kernel can be looked up" eventually said app "^kernel "
check "it is not the one of the server" sh -c "! grep -qx 'kernel $(uname -r)' $data/app/output.log"
grep "^kernel " "$data/app/output.log" | sed 's/^/        /'
check "the database is ready" eventually said db "listening on IPv4 address"
check "the application is refused without a permission" eventually last app refused

echo "Connections"
check "one connection is allowed" helper allow app db 5432
check "the application gets an answer" eventually last app answered
check "the third Cube stays out" last other refused
check "the permission is withdrawn" helper withdraw app db 5432
check "the application is refused again" eventually last app refused
helper connection-log app | tail -n 4 | sed 's/^/        /'

echo "Speed on this machine, for information"
helper allow app db 5432 >/dev/null
helper stop app >/dev/null
start app postgres "$login
time sh -c \"for i in \\\$(seq 20); do $ask -tAc 'select 1' >/dev/null; done\"
echo '20 sign-ins'
time $ask -tAc \"copy (select repeat('x', 1000) from generate_series(1, 200000)) to stdout\" >/dev/null
echo '200 MB, all done'" >/dev/null
eventually last app "all done"
sed 's/^/        /' "$data/app/output.log"
for name in db other; do
    group=/sys/fs/cgroup/qubefabric-prototype/$name-1
    echo "        $name uses $(($(cat "$group/memory.current") / 1048576)) MiB in $(cat "$group/pids.current") threads"
done

echo "Stop"
for name in db other; do check "$name stops in order" helper stop "$name"; done
check "the end is reported" sh -c "'$bin/qf-runtime' status db | grep 'exit code 0'"
kill "$service"
if [ "$failed" != 0 ]; then
    cat "$work/host.log"
    for name in db app other; do
        echo "== $name"
        helper status "$name"
        tail -n 20 "$data/$name/output.log"
        cut -c1-300 "$data/$name/runc.log" 2>/dev/null | tail -n 10
    done
fi
exit "$failed"
