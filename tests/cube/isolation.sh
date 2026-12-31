# Cubes with the label L2 have a kernel of their own. Included by run.sh.
# shellcheck shell=sh disable=SC2154

password="only for tests"
kernel=$(uname -r)
low=$(cat /proc/sys/net/ipv4/ip_unprivileged_port_start)
page() { nsenter -t "$(pid web)" -n curl -fsS -o /dev/null http://127.0.0.1:8080/; }
said() { grep -q -- "$2" "$data/$1/output.log"; }
last() { tail -n 1 "$data/$1/output.log" | grep -q -- "$2"; }
quiet() { ! ps -eo args | grep -q "[r]unsc.*$1"; }
database() { # database <name> <script>: PostgreSQL or a client of it, with the label L2
    manifest postgres "$(jq -n --arg script "$2" '["/bin/sh", "-c", $script]')"
    internal postgres
    jq '.user = "postgres" | .memoryMib = 256 | .writable += [
        { path: "/var/lib/postgresql", sizeMib: 128 }, { path: "/var/run/postgresql", sizeMib: 1 }]' \
        "$work/postgres.json" >"$work/$1.json"
    qf cube start "$1" --manifest "$work/$1.json" --images "$images/postgres"
}

echo "A kernel for each Cube"
qf role activate operation >/dev/null
for image in web box postgres; do accept "$image" "$work/operator.pem" --offline >/dev/null; done
manifest web null
internal web

refuses "without gVisor there is no L2" 1 start web web
check "the reason is named" grep -q "the label L2 needs gVisor" "$work/answer"
gvisor
manifest box '["/bin/httpd", "-f", "-p", "80", "-h", "/etc"]'
for label in L1 L2; do
    jq --arg label "$label" '.label = $label' "$work/box.json" >"$work/low.json"
    check "a program without rights may use a low port with $label" \
        qf cube start low --manifest "$work/low.json" --images "$images/box"
    check "it answers there" patiently nsenter -t "$(pid low)" -n curl -fsS -o /dev/null http://127.0.0.1/passwd
    qf cube stop low --force >/dev/null 2>&1
done
check "that changes nothing for the server" test "$(cat /proc/sys/net/ipv4/ip_unprivileged_port_start)" = "$low"
check "a web server starts" start web web
check "the preview names its kernel" grep -q "^Label     L2, it has a kernel of its own" "$work/check"
check "it answers" patiently page
check "the status names the label" says web "Label     L2"
check "it has no way out of its network" only_loopback "$(pid web)"
manifest box '["/bin/sh", "-c", "trap \"exit 0\" TERM; echo kernel $(uname -r); while :; do sleep 1; done"]'
internal box
check "another Cube starts" start inner box
check "it says which kernel it sees" eventually said inner "^kernel "
check "that is not the one of the server" sh -c "! grep -qx 'kernel $kernel' '$data/inner/output.log'"
check "it stops in order" qf cube stop inner
check "it ended by itself" says inner "exit code 0"
check "the web server as well" qf cube stop web
check "nothing of them is left" nothing_left inner
check "of the other one neither" nothing_left web
check "no process of gVisor either" quiet inner

echo "Changing the label"
shell plain 'echo kernel $(uname -r); trap "exit 0" TERM; while :; do sleep 1; done' >"$work/seen" 2>&1
check "with L1 it is the kernel of the server" eventually said plain "^kernel $kernel\$"
qf cube stop plain >/dev/null
internal box
check "the same Cube runs with L2" start plain box
check "with another kernel" eventually sh -c "tail -n 1 '$data/plain/output.log' | grep '^kernel' | grep -qv '$kernel'"
kill -KILL "$(pid plain)"
check "its hard end is noticed" eventually says plain "State     ended"
check "and nothing is left" nothing_left plain
check "nor a process" quiet plain

echo "Limits"
manifest box '["/bin/sh", "-c", "head -c 400m /dev/zero | tail; echo survived; sleep 60"]'
internal box
start greedy box >/dev/null 2>&1
check "who takes too much memory is ended" patiently says greedy "State     ended"
check "without having got it" sh -c "! grep -q survived '$data/greedy/output.log'"

echo "Connections"
login="export PGPASSWORD='$password' PGCONNECT_TIMEOUT=2"
client="trap 'exit 0' TERM; $login
while :; do
    if psql -h db -U postgres -tAc 'select 1' >/dev/null 2>&1; then echo answered; else echo refused; fi
    sleep 1
done"
check "a database starts" database db "POSTGRES_PASSWORD='$password' exec docker-entrypoint.sh postgres"
check "an application starts" database app "$client"
check "the database is ready" patiently said db "listening on IPv4 address"
check "the application is refused" eventually last app refused
check "a connection is allowed" qf connection allow --from app --to db --port 5432
check "it gets an answer" patiently last app answered
check "it is withdrawn" qf connection withdraw --from app --to db --port 5432
check "the application is refused again" patiently last app refused
for name in app db; do
    group=$groups/$name-1
    echo "        $name uses $(($(cat "$group/memory.current") / 1048576)) MiB in $(cat "$group/pids.current") threads"
    check "$name stops in order" qf cube stop "$name"
done
if [ "$failed" != 0 ]; then
    for name in web inner plain greedy app db; do
        echo "== $name"
        qf cube status "$name" 2>&1
        tail -n 8 "$data/$name/output.log"
        cut -c1-300 "$data/$name/runc.log" 2>/dev/null | tail -n 5
    done
fi
