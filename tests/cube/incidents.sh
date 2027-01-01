# A Cube is cut off in three grades. Included by run.sh.
# shellcheck shell=sh disable=SC2154

said() { qf cube log "$1" 2>&1 | grep -q -- "$2"; }
inside() { # inside <name> <command...>: like a program in this Cube
    target=$(pid "$1")
    shift
    nsenter --target "$target" --all --setuid 0 --setgid 0 "$@"
}
visits() { [ "$(inside guest sh -c 'echo knock | nc -w 2 victim 8000')" = knock ]; }
goes_out() { [ "$(inside victim sh -c 'echo knock | nc -w 2 guest 8000')" = knock ]; }
shut_out() { ! visits && ! goes_out; }
counts() { inside victim cat /tmp/count 2>/dev/null; }
frozen() { grep -q "^frozen $1" "$groups/$2/cgroup.events"; }
hold() { # opens a connection and keeps it
    rm -f "$work/line" "$work/held"
    mkfifo "$work/line"
    inside guest nc victim 8000 <"$work/line" >"$work/held" 2>/dev/null &
    exec 8>"$work/line"
    talks first
}
talks() { echo "$1" >&8 && eventually grep -qx "$1" "$work/held"; }

accept box "$work/operator.pem" --offline >/dev/null
for role in operation connections commands forced-end data-deletion; do qf role activate "$role" >/dev/null; done
manifest box "$(jq -n --arg script "trap 'exit 0' TERM; nc -ll -p 8000 -e /bin/cat &
    n=0; while :; do n=\$((n + 1)); echo \$n >/tmp/count; sleep 1; done" '["/bin/sh", "-c", $script]')"
jq '.restart = true | .stopTimeoutSeconds = 2' "$work/box.json" >"$work/victim.json"
ready() { qf cube "$1" "$2" --manifest "$work/victim.json" --images "$images/box"; }
ready start victim >/dev/null
ready start guest >/dev/null
qf connection allow --from guest --to victim --port 8000 >/dev/null
qf connection allow --from victim --to guest --port 8000 >/dev/null

echo "Cutting a Cube off"
check "both reach each other" eventually visits
check "in both directions" eventually goes_out
check "one of them stays connected" hold
refuses "it needs a role of its own" 1 qf cube limit victim "odd requests"
qf role activate incidents >/dev/null
check "it is limited" qf cube limit victim "odd requests"
check "the preview names who is connected" grep -q "^Connected .*from guest" "$work/check"
check "nothing new gets in or out" shut_out
check "who is connected goes on" talks second
check "the state says so" says victim "^Cut off   limited since .* by admin: odd requests"
check "it is separated" qf cube separate victim "sends much data"
refuses "the connection is gone" 1 talks third
exec 8>&-
check "nothing gets in or out" shut_out
before=$(counts)
sleep 2
check "its program runs on" test "$(counts)" -gt "$before"
check "a new version is allowed" ready update victim
check "it runs" eventually says victim "Instance  victim-2"
check "it is cut off as well" shut_out

echo "Isolating it"
check "it is isolated" qf cube isolate victim "a foreign program runs"
check "its program is frozen" frozen 1 victim-2
refuses "it is not updated" 1 ready update victim
refuses "no command runs in it" 1 qf cube run victim -- true
refuses "a stop is no way out" 1 qf cube stop victim
check "the other one is not affected" qf cube run guest -- true
kill "$service"
wait "$service" 2>/dev/null
serve
login >/dev/null
for role in operation incidents forced-end data-deletion connections; do qf role activate "$role" >/dev/null; done
check "after a restart of the services it is still frozen" frozen 1 victim-2
check "it is released" qf cube release victim
check "its program goes on" frozen 0 victim-2
check "both reach each other again" eventually visits
check "it is the same run" says victim "Instance  victim-2"
check "it is isolated once more" qf cube isolate victim again
check "somebody ends it by force" qf cube stop victim --force
refuses "it does not start" 1 ready start victim
refuses "and is not deleted" 1 qf cube remove victim
check "without a program it is released as well" qf cube release victim
check "then it starts" ready start victim
qf audit --last 60 >"$work/seen" 2>&1
check "the audit names the reason" grep -q "a foreign program runs" "$work/seen"
qf cube stop victim >/dev/null
qf cube stop guest >/dev/null
