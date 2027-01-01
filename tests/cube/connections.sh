# An application uses PostgreSQL in another Cube, a third one stays out.
# Included by run.sh.
# shellcheck shell=sh disable=SC2154

password="only for tests"
places=/run/qubefabric-prototype/connect
postgres() { # postgres <name> <script>: starts a Cube with the PostgreSQL image
    manifest postgres "$(jq -n --arg script "$2" '["/bin/sh", "-c", $script]')"
    jq '.user = "postgres" | .memoryMib = 256 | .writable += [
        { path: "/var/lib/postgresql", sizeMib: 128 }, { path: "/var/run/postgresql", sizeMib: 1 }]' \
        "$work/postgres.json" >"$work/$1.json"
    qf cube start "$1" --manifest "$work/$1.json" --images "$images/postgres"
}
within() { # within <name> <command...>: like a program in this Cube
    target=$(pid "$1")
    shift
    nsenter --target "$target" --all --setuid 70 --setgid 70 env PGPASSWORD="$password" \
        PGCONNECT_TIMEOUT=5 "$@"
}
ask() { within "$1" psql -h "$2" -U postgres -tAc "$3"; }
ready() { within db pg_isready -q -h 127.0.0.1; }
noted() { qf connection log "$1" 2>&1 | grep -q -- "$2"; }
endpoint() { # endpoint <name>: number of the endpoint process of this Cube
    pgrep -P "$(pgrep -f "[q]f-runtime supervise $1\$")" -x qf-endpoint
}
user() { ps -o uid= -p "$(endpoint "$1")" | tr -d ' '; }
listed() { qf connection list 2>&1 | grep -qx "app -> db:5432"; }
audited() { qf audit --last 300 2>&1 | grep -q -- "$1"; }
unconnected() { [ -z "$(nsenter -t "$(pid "$1")" -n ss -Htn state established)" ]; }
rule="--from app --to db --port 5432"

echo "Three Cubes without any permission"
accept postgres "$work/operator.pem" --offline >/dev/null
waiting='trap "exit 0" TERM; while :; do sleep 1; done'
check "the database starts" postgres db "POSTGRES_PASSWORD='$password' exec docker-entrypoint.sh postgres"
check "the application starts" postgres app "$waiting"
check "a third Cube starts" postgres other "$waiting"
check "the database is ready" eventually ready
refuses "the application does not even find the name" 2 ask app db "select 1"
check "the reason can be looked up" noted app 'asked for "db", which it may not reach'
check "the status says so" says app "no connection is allowed"
for name in db app other; do
    user "$name" >>"$work/users"
    check "the endpoint of $name has a user number of its own" test "$(user $name)" -ge 2147422208
    check "and no rights" grep -qx 'CapEff:	0000000000000000' "/proc/$(endpoint $name)/status"
done
check "all of them differ" test "$(sort -u "$work/users" | wc -l)" = 3

echo "One permission"
# shellcheck disable=SC2086 # several words
check "the connection is allowed" qf connection allow $rule
check "the preview says that it is encrypted" grep -q "encrypted between the two Cubes" "$work/check"
# shellcheck disable=SC2086
refuses "it cannot be allowed twice" 1 qf connection allow $rule
check "it is listed" listed
check "the application gets an answer" ask app db "select 1"
check "it is seen under an address of its own" \
    test "$(ask app db "select host(inet_client_addr())")" = 198.18.0.1
wrong() { within app env PGPASSWORD=wrong psql -h db -U postgres -c "select 1"; }
refuses "the database still asks for its own password" 2 wrong
large() { ask "$1" "$2" "copy (select repeat('x', 1000) from generate_series(1, $3)) to stdout"; }
check "a large answer arrives completely" test "$(large app db 50000 | wc -c)" = 50050000
check "both sides know the connection" noted app "opened   app -> db:5432, encrypted to run 1 of db"
check "on the other side as well" noted db "opened   app -> db:5432, encrypted from run 1 of app"

# Longer than a permission lasts without being renewed on time.
ask app db "select pg_sleep(65)" >/dev/null 2>"$work/long" &
long=$!

echo "Everything else stays closed"
refuses "the third Cube does not find the name" 2 ask other db "select 1"
refuses "nor does the known address help" 2 ask other 198.18.0.1 "select 1"
check "that was noted" noted other "refused  a connection to an unknown address"
refuses "the way back is closed" 2 ask db app "select 1"
refuses "even with the known address" 2 ask db 198.18.0.1 "select 1"
check "that was noted" noted db "refused  db -> app:5432: not allowed"
refuses "another port is closed" 2 within app psql -h db -p 5433 -U postgres -c "select 1"
check "that was noted" noted app "refused  app -> db:5433: not allowed"
refuses "there is no way to the internet" 1 within app wget -T 3 -q -O /dev/null http://1.1.1.1/
knock() { # knock <user> <group>: somebody without proof wants to talk TLS
    setpriv --reuid "$1" --regid "$2" --clear-groups timeout 5 \
        openssl s_client -unix "$places/db.sock" -tls1_3 -groups X25519MLKEM768 -quiet </dev/null
}
refuses "an ordinary user does not reach the endpoint" 1 knock tester tester
knock "$(user other)" "$(ps -o gid= -p "$(endpoint other)" | tr -d ' ')" >/dev/null 2>&1
check "without a proof nobody gets in" noted db "refused  a caller without proof"

echo "What can be seen between the Cubes"
marker=visible-only-inside
strace -f -yy -s 400 -e trace=read,write,recvfrom,sendto -p "$(endpoint app)" -o "$work/trace" 2>/dev/null &
tracer=$!
eventually grep -q "TracerPid:	$tracer" "/proc/$(endpoint app)/status"
ask app db "select '$marker'" >/dev/null
sleep 0.5
kill "$tracer"
wait "$tracer" 2>/dev/null
check "the application side shows the text" sh -c "grep -v UNIX '$work/trace' | grep -q $marker"
check "between the Cubes there is traffic" sh -c "[ \$(grep -c 'UNIX' '$work/trace') -gt 10 ]"
check "but never the text" sh -c "! grep UNIX '$work/trace' | grep -q $marker"

echo "Single parcels (UDP)"
parcels() { # parcels <name> <address> <port> <count> <size>: all of them have to come back
    nsenter -t "$(pid "$1")" -n python3 -c '
import socket, sys
address, port, count, size = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as client:
    client.settimeout(5)
    client.connect((address, port))
    for number in range(count):
        parcel = str(number).encode().ljust(size, b".")
        client.send(parcel)
        answer = client.recv(65535)
        if answer != b"198.18.0.1 " + parcel:
            sys.exit("a wrong answer: %r" % answer[:80])' "$2" "$3" "$4" "$5"
}
echoing db 5300 &
echoing=$!
refuses "without a permission nothing arrives" 1 parcels app 198.18.0.1 5300 1 10
check "one for TCP is none for UDP" qf connection allow --from app --to db --port 5300
refuses "so it stays closed" 1 parcels app 198.18.0.1 5300 1 10
check "UDP is allowed" qf connection allow --from app --to db --port 5300/udp
check "parcels arrive, and so do the answers" eventually parcels app 198.18.0.1 5300 50 400
check "large ones as well" parcels app 198.18.0.1 5300 5 50000
check "that was noted" noted app "opened   app -> db:5300/udp, encrypted to run 1 of db"
refuses "another port stays closed" 1 parcels app 198.18.0.1 5301 1 10
check "that was noted" noted app "refused  app -> db:5301/udp: not allowed"
check "UDP is withdrawn" qf connection withdraw --from app --to db --port 5300/udp
refuses "then nothing arrives any more" 1 parcels app 198.18.0.1 5300 1 10
check "the other one is withdrawn" qf connection withdraw --from app --to db --port 5300
kill "$echoing"

echo "Withdrawal"
check "a connection survives the renewal of its permission" wait "$long"
within app psql -h db -U postgres -c "select pg_sleep(100)" >"$work/busy" 2>&1 &
busy=$!
(sleep 100 | within app psql -h db -U postgres) >"$work/idle" 2>&1 &
sessions() { [ "$(within db psql -U postgres -tAc "select count(*) from pg_stat_activity where client_port > 0")" = "$1" ]; }
check "one connection is working, another one waits" eventually sessions 2
began=$(date +%s)
# shellcheck disable=SC2086
check "the permission is withdrawn" qf connection withdraw $rule
check "both connections have ended" grep -qx "Ended     2 open connections, none is left" "$work/check"
refuses "the application notices at once" 2 wait "$busy"
check "within a few seconds" test $(($(date +%s) - began)) -le 5
check "the database has none left" eventually unconnected db
refuses "no new one is opened" 2 ask app db "select 1"
check "the reason was noted" noted app "CUT OFF: the permission has ended"
# shellcheck disable=SC2086
check "it can be allowed again" qf connection allow $rule
check "without a restart it works again" ask app db "select 1"

echo "Failures"
connected() { ! unconnected db; }
cut_off() { # cut_off <name>: ends this endpoint while a connection waits for data
    eventually unconnected db
    nsenter -t "$(pid app)" -n python3 -u -c '
import socket
stream = socket.create_connection(("198.18.0.1", 5432), 10)
try:
    print("data" if stream.recv(1) else "a regular end")
except ConnectionResetError:
    print("an error")' >"$work/held" 2>&1 &
    held=$!
    eventually connected
    kill -KILL "$(endpoint "$1")"
    wait "$held"
    cat "$work/held"
    grep -qx "an error" "$work/held"
}
check "if its own endpoint is lost, the application gets an error" cut_off app
check "the address it knows still leads to the database" eventually ask app 198.18.0.1 "select 1"
check "the same if the other endpoint is lost" cut_off db
check "a lost endpoint is replaced" eventually ask app db "select 1"
check "that was noted" noted db "the endpoint has ended, all connections are gone"
check "the database stops" qf cube stop db
refuses "without it there is no connection" 2 ask app db "select 1"
check "the reason is named" noted app "db is not running"
check "it starts again" postgres db "POSTGRES_PASSWORD='$password' exec docker-entrypoint.sh postgres"
check "it is ready" eventually ready
check "the application reaches the new run" ask app db "select 1"
check "and knows that it is a new one" noted app "encrypted to run 2 of db"

ask app db "select pg_sleep(100)" >/dev/null 2>&1 &
busy=$!
check "a connection is open" eventually sessions 1
kill -STOP "$(endpoint db)"
# shellcheck disable=SC2086
check "it is withdrawn although one endpoint does not react" qf connection withdraw $rule
check "that is said" grep -q "all connections of db were cut off" "$work/check"
refuses "the connection has ended" 2 wait "$busy"
# shellcheck disable=SC2086
check "it is allowed again" qf connection allow $rule
check "and works again" eventually ask app db "select 1"
pkill -STOP -f 'qf-runtime supervise app$'
# shellcheck disable=SC2086
refuses "a supervisor that does not react is no success" 1 qf connection withdraw $rule
check "that is said" grep -q "NOT CONFIRMED: cube app did not confirm" "$work/answer"
refuses "the other side refuses already" 2 ask app db "select 1"
pkill -CONT -f 'qf-runtime supervise app$'
# shellcheck disable=SC2086
check "it is allowed again" qf connection allow $rule
check "and works again" eventually ask app db "select 1"
pkill -KILL -f 'qf-runtime supervise app$'
refuses "without its supervisor a Cube has no connections" 2 ask app db "select 1"
check "no endpoint stays behind" sh -c "[ \$(pgrep -xc qf-endpoint) = 2 ]"

echo "A program that tries without end"
flood() {
    nsenter -t "$(pid other)" -n python3 -c '
import socket
for _ in range(3000):
    try:
        socket.create_connection(("198.18.0.9", 80), 5).recv(1)
    except OSError:
        pass'
}
check "it is turned away every time" flood
check "its refusals are counted, not listed" eventually noted other "more refusals"
check "its endpoint still works" test -n "$(endpoint other)"

echo "Speed on this machine, for information"
qf cube stop app >/dev/null
postgres app "$waiting" >/dev/null
timed() { # timed <text> <command...>
    text=$1
    shift
    from=$(date +%s%N)
    "$@" >/dev/null 2>&1
    echo "        $text: $((($(date +%s%N) - from) / 1000000)) ms"
}
many() { within "$1" sh -c "for i in \$(seq 20); do psql -h $2 -U postgres -tAc 'select 1'; done"; }
timed "20 sign-ins inside one Cube" many db 127.0.0.1
timed "20 sign-ins between two Cubes" many app db
timed "200 MB inside one Cube" large db 127.0.0.1 200000
timed "200 MB between two Cubes" large app db 200000

echo "What an administrator can look up"
qf connection log app 2>&1 | head -n 4 | sed "s/^/        /"
group=/sys/fs/cgroup$(sed 's/^0:://' "/proc/$(endpoint app)/cgroup")
check "an endpoint has a resource group of its own" test "${group%-endpoint}" != "$group"
setpriv --reuid "$(user app)" --regid 65534 --clear-groups sleep 1000 &
stray=$!
echo "$stray" >"$group/cgroup.procs"
for name in app db other; do
    check "$name stops" qf cube stop "$name"
    check "nothing of it is left" nothing_left "$name"
done
refuses "nor anything its endpoint has started" 137 wait "$stray"
check "no endpoint is left" sh -c "! pgrep -x qf-endpoint"
check "no meeting place is left" sh -c "! ls $places | grep -E '^(app|db|other).sock'"
# shellcheck disable=SC2086
qf connection withdraw $rule >/dev/null
check "the audit names the permission" audited "allow-connection  connection app -> db:5432  done"
check "and its withdrawal" audited "withdraw-connection  connection app -> db:5432  done"
