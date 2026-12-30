# New versions of running Cubes. Included by run.sh.
# shellcheck shell=sh disable=SC2154

within() { # within <name> <command...>: like a program in this Cube
    target=$(pid "$1")
    shift
    nsenter --target "$target" --all --setuid 0 --setgid 0 "$@"
}
said() { qf cube log "$1" 2>&1 | grep -q -- "$2"; }
run_of() { [ "$(jq -r .generation "$data/$1/state.json")" = "$2" ] && says "$1" "State     running"; }
under_way() { qf update list 2>&1 | grep -q -- "$1"; }
over() { under_way "no update is under way"; }
audited() { qf audit --last 300 2>&1 | grep -q -- "$1"; }
version() { # version <text> [<how it reacts to the stop signal>]: writes a manifest
    script="trap '${2-exit 0}' TERM; echo 'this is $1'
        nc -ll -p 8000 -e /bin/cat & while :; do sleep 1; done"
    manifest box "$(jq -n --arg script "$script" '["/bin/sh", "-c", $script]')"
    jq '.restart = true | .stopTimeoutSeconds = 2' "$work/box.json" >"$work/$1.json"
}
update() { qf cube update "$1" --manifest "$work/$2.json" --images "$images/${3:-box}"; }
hold() { # opens a connection from app to server and keeps it
    rm -f "$work/line" "$work/held"
    mkfifo "$work/line"
    within app nc server 8000 <"$work/line" >"$work/held" 2>/dev/null &
    exec 8>"$work/line"
    talks first
}
talks() { # talks <word>: the connection that is kept still works
    echo "$1" >&8
    eventually grep -qx "$1" "$work/held"
}
release() { exec 8>&-; }
visits() { [ "$(within app sh -c 'echo knock | nc -w 2 server 8000')" = knock ]; }

accept box "$work/operator.pem" --offline >/dev/null
accept postgres "$work/operator.pem" --offline >/dev/null
for role in operation connections forced-end; do qf role activate "$role" >/dev/null; done
for name in one two three; do version "$name"; done

echo "A new version while nobody is connected"
refuses "a Cube that never ran cannot be updated" 1 update server two
check "the first version starts" qf cube start server --manifest "$work/one.json" --images "$images/box"
check "the second one replaces it" update server two
check "the preview says what happens" grep -q "Nobody new is let in. Who is connected may finish" "$work/check"
check "it is running" run_of server 2
check "it is the new one" said server "this is two"
check "the audit names the end of the update" audited "server  update  cube server  done"
shows() { qf cube manifest server 2>&1 | grep -q "this is $1"; }
check "it is the one of the new version" shows two
check "one command returns to the former version" qf cube back server
check "it is running" run_of server 3
check "it is the former one" shows one

echo "A new version while somebody is connected"
check "an application starts" shell app 'trap "exit 0" TERM; while :; do sleep 1; done'
check "it may reach the Cube" qf connection allow --from app --to server --port 8000
check "it is connected" hold
check "the update is ordered" update server two
check "it names what it waits for" grep -q "waits for 1 connection from app" "$work/check"
check "so does the list" under_way "cube server: waits for 1 connection from app"
check "the connection still works" talks second
refuses "nobody new is let in" 1 visits
noted() { qf connection log server 2>&1 | grep -q "about to be stopped"; }
check "the reason can be looked up" noted
check "the former version is still running" run_of server 3
refuses "a second update is refused" 1 update server three
check "the way out is named" grep -q "qf update cancel server" "$work/answer"
release
check "once the connection has ended, the new version runs" patiently run_of server 4
check "the update is over" eventually over
check "everybody is let in" visits

echo "An update is broken off"
hold
check "it is ordered" update server three
check "it is cancelled" qf update cancel server
check "the connection has not noticed" talks third
check "everybody is let in again" visits
check "the former version is still running" run_of server 4
refuses "it cannot be cancelled twice" 1 qf update cancel server

echo "A person does not want to wait"
check "it is ordered again" update server three
check "with a role of its own, the new version comes at once" qf update force server
cp "$work/check" "$work/shown"
check "the preview named who is cut off" grep -q "^Cut off   1 connection from app to server" "$work/shown"
check "it is running" run_of server 5
closed() { ! pgrep -f '[n]c server 8000'; }
check "the connection has ended" eventually closed
release
check "everybody is let in" visits

echo "A program that does not stop"
version deaf ""
check "it starts" update server deaf
check "the next version is ordered" update server one
check "its program is asked, but not ended" patiently under_way "its time is up and it still runs"
check "it is still running" run_of server 6
check "a person ends it" qf update force server
cp "$work/check" "$work/shown"
check "the preview says what is lost" grep -q "What it has not stored is lost" "$work/shown"
check "the new version runs" patiently run_of server 7
check "the update is over" eventually over

echo "A new version that does not work"
jq '.command = ["/missing"]' "$work/one.json" >"$work/missing.json"
refuses "one that cannot start is reported" 1 update server missing
check "the former version starts again" patiently run_of server 9
check "it is the former one" shows one
jq '.command = ["/bin/sh", "-c", "exit 3"]' "$work/one.json" >"$work/short.json"
refuses "one that ends at once is reported" 1 update server short
cp "$work/answer" "$work/shown"
check "that is said" grep -q "its program has ended soon after its start" "$work/shown"
check "the way back is named" grep -q "qf cube back server" "$work/shown"
check "it works" qf cube back server
check "the former version runs again" shows one

echo "The maintenance window"
at() { date -d "$1" +%H:%M; }
later="$(at "2 hours")-$(at "3 hours")"
now="$(at "1 hour ago")-$(at "1 hour")"
refuses "a wrong time is refused" 1 qf window set 25:00-26:00
check "updates only begin in it" qf window set "$later"
check "an update is ordered" update server two
check "it waits for the window" under_way "waits for the maintenance window $later"
check "the Cube is not touched" visits
kill "$service"
wait "$service" 2>/dev/null
serve
login >/dev/null
for role in operation forced-end; do qf role activate "$role" >/dev/null; done
check "a restart of the services does not matter" under_way "waits for the maintenance window $later"
check "without a window it begins" qf window clear
check "the new version runs by itself" patiently shows two
check "the update is over" patiently over

check "a window that asks at its end" qf window set "$now" --ask-at-end
hold
check "an update begins in it" update server three
check "it waits for the connection" under_way "waits for 1 connection"
check "the window ends" qf window set "$later" --ask-at-end
check "a person is asked" eventually under_way "Please decide"
check "the connection still works" talks fourth
check "the person lets it continue" qf update continue server
check "it waits for the connection again" eventually under_way "waits for 1 connection"
release
check "the new version runs" patiently shows three
check "the update is over" patiently over

echo "A Cube is stopped while it is updated"
hold
check "an update waits" update server one
check "a person stops the Cube instead" qf cube stop server
release
check "the update is over as well" over
no_door() { ! ls /run/qubefabric-prototype/doors 2>/dev/null | grep .; }
check "nobody is kept out any more" patiently no_door
check "it starts as usual" qf cube start server --manifest "$work/three.json" --images "$images/box"
check "everybody is let in" eventually visits

echo "A restart of the server"
# Only while the window is closed: this computer must not restart.
if under_way "Window    $later"; then
    check "it is ordered" qf server restart
    cp "$work/check" "$work/shown"
    check "the preview names the Cubes that start again" grep -q "^Cubes     server$" "$work/shown"
    check "and those that do not" grep -q "^Lost      app: they do not start again" "$work/shown"
    check "it waits for the window" eventually under_way "this server: waits for the maintenance window"
    check "it is cancelled" qf update cancel --server
    check "nothing is left of it" over
fi
check "the window is removed" qf window clear

echo "Cubes that need each other"
jq '.needs = ["server"]' "$work/two.json" >"$work/needy.json"
check "one that needs another one" qf cube start needy --manifest "$work/needy.json" --images "$images/box"
check "the preview says so" grep -q "^Needs     server, started before it and stopped after it" "$work/check"
kill "$service"
wait "$service" 2>/dev/null
kill -KILL "$(pid server)" "$(pid needy)"
serve
login >/dev/null
qf role activate operation >/dev/null
check "both are started again" patiently run_of needy 2
order() { qf audit --last 300 2>&1 | grep "start-again" | grep -o "cube [a-z]*" | tail -n 2 | tr '\n' ' '; }
check "the needed one first" test "$(order)" = "cube server cube needy "

echo "Images that nobody needs"
stock=/var/lib/qubefabric-prototype/images/blobs/sha256
old=$stock/$(digest postgres | cut -d: -f2)
manifest postgres '["/bin/sh", "-c", "trap \"exit 0\" TERM; while :; do sleep 1; done"]'
jq '.user = "postgres"' "$work/postgres.json" >"$work/old.json"
check "a Cube starts with another image" qf cube start mover --manifest "$work/old.json" --images "$images/postgres"
check "it moves to a new one" update mover one
check "the former one is kept for the way back" test -f "$old"
check "after the next update" update mover two
check "it is gone" test ! -e "$old"
check "the other Cubes start as before" qf cube back server
for name in server needy mover app; do
    check "$name stops" qf cube stop "$name"
done
