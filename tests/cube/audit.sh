# Checks the audit and a restart of the service. Included by run.sh.
# shellcheck shell=sh disable=SC2154

echo "The audit"
recorded() { qf audit --last 1000 | grep -q -- "$1"; }
check "names who started what" recorded "admin  start-cube  cube web  done"
check "names a forced end" recorded "admin  force-end  cube stubborn  done"
check "names failures" recorded "start-cube  cube missing  FAILED"
check "names refused sign-ins" recorded "unknown  sign-in .*REFUSED"
check "is complete" recorded "entries, complete"
check "is private" sh -c "[ \$(stat -c %a '$audit'/*.jsonl | sort -u) = 600 ]"
check "contains no secret" sh -c "! grep -rqE 'PRIVATE KEY|passphrase for' '$audit'"

echo "A full disk"
check "a Cube is running" shell quiet 'trap "exit 0" TERM; while :; do sleep 1; done'
sleep 1
qf role activate connections >/dev/null
check "a connection is allowed" qf connection allow --from quiet --to another --port 80
stuff() { dd if=/dev/zero bs=4096 oflag=append conv=notrunc of="$audit/filler" 2>/dev/null; }
stuff
check "people can still sign in" login
for role in connections image-trust forced-end; do qf role activate "$role" >/dev/null 2>&1; done
use_spare() { # writes until the room kept for this is given up
    for _ in $(seq 40); do
        qf role activate operation >/dev/null 2>&1 || return 1
        [ -e "$audit/spare" ] || return 0
    done
    return 1
}
check "there is some room kept for them" use_spare
stuff
fill() { # uses up what is left of the last block
    for _ in $(seq 40); do qf role activate operation >/dev/null 2>&1 || return 0; done
    return 1
}
check "nothing more can be recorded" fill
refuses "a start is refused" 1 shell another 'exit 0'
check "the reason is named" grep -qE "cannot write the audit|no Cube can run" "$work/answer"
check "nothing was started" sh -c "[ ! -e '$data/another' ]"
check "what protects is still possible" qf connection withdraw --from quiet --to another --port 80
check "the gap is pointed out" grep -q "could not be recorded" "$work/check"
check "the running Cube stops in order" patiently says quiet "exit code 0"
rm "$audit/filler"
check "with free space it goes on" patiently shell another 'exit 0'
check "no half line was left behind" recorded "entries, complete"

echo "A restart of the service"
check "a Cube is running" shell lasting 'trap "exit 0" TERM; while :; do sleep 1; done'
sleep 1
kill "$service"
wait "$service" 2>/dev/null
check "all services end with it" eventually sh -c "! pgrep -x 'qf-(api|audit|issuer|local)'"
: >"$work/api.log"
serve
refuses "every session has ended" 1 qf whoami
check "a new session opens" login
check "the Cube continued without the service" says lasting "State     running"
check "the audit continues" recorded "entries, complete"
check "the role is activated" qf role activate operation
check "the Cube can be stopped" qf cube stop lasting

echo "An answer that gets lost"
check "starts" shell slow 'trap "echo asked; sleep 3; exit 0" TERM; while :; do sleep 1; done'
sleep 1
qf cube stop slow >"$work/lost" 2>&1 &
stopping=$!
eventually grep -q asked "$data/slow/output.log"
pkill -KILL -x qf-api
wait "$stopping"
order=$(sed -n 's/^Order  *//p' "$work/lost")
check "the order can be found later" grep -q "qf order $order" "$work/lost"
check "a new session opens" login
refuses "its result is not made up" 1 qf order "$order"
check "but named as unclear" grep -q "UNCLEAR" "$work/answer"
check "it was carried out only once" test "$(grep -c "stop-cube  cube slow  confirmed" "$work/answer")" = 1
check "the program ended in order" eventually says slow "exit code 0"
check "and was asked once" sh -c "[ \$(grep -c asked '$data/slow/output.log') = 1 ]"

cp "$audit/00000001.jsonl" "$work/original"
sed -i '0,/admin/s//other/' "$audit/00000001.jsonl"
check "a changed audit is noticed" recorded "WARNING: the audit was damaged or changed"
cat "$work/original" >"$audit/00000001.jsonl"
check "without the change it is complete again" recorded "entries, complete"
