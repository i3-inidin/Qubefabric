# The disk with the logs fills up. Included by run.sh.
# shellcheck shell=sh disable=SC2154

disk() { # disk <name>: a small disk of its own, mounted at /srv/<name>
    mkdir -p "/srv/$1"
    truncate -s 1G "$work/$1.disk"
    mkfs.ext4 -q "$work/$1.disk" && mount -o loop "$work/$1.disk" "/srv/$1"
}
entries() { qf audit --last 1 2>&1 | sed -n 's/^\([0-9]*\) entries, complete$/\1/p'; }
logs=/srv/logs-one/qubefabric-audit

echo "Moving the logs"
disk logs-one
disk logs-two
login >/dev/null
qf role activate operation >/dev/null
qf server >"$work/seen" 2>&1
check "the server names their place" grep -q "^Logs      $audit, [0-9]* MiB of [0-9]* MiB are free" "$work/seen"
refuses "this needs a role of its own" 1 qf log move --to /srv/logs-one
qf role activate logs >/dev/null
mkdir "$work/open"
chmod 777 "$work/open"
qf storage set "$work" >/dev/null
refuses "not to a folder that others can change" 1 qf log move --to "$work/open"
check "the reason is named" grep -q "others than root can change" "$work/answer"
check "another folder for logs is chosen" qf storage set /srv
before=$(entries)
check "they move" qf log move --to logs-one
check "the preview says what is needed from now on" grep -q "this disk must be there whenever" "$work/check"
after=$(entries)
check "no entry is missing" test "$after" -gt "$before"
check "nothing is left at the earlier place" sh -c "! ls $audit/*.jsonl 2>/dev/null"
check "only their service can read them" sh -c "[ \$(stat -c %a $logs) = 700 ] && [ \$(stat -c %u $logs) != 0 ]"
refuses "they are there already" 1 qf log move --to /srv/logs-one
qf server >"$work/seen" 2>&1
check "the server names the new place" grep -q "^Logs      $logs" "$work/seen"

echo "The services start again"
kill "$service"
wait "$service" 2>/dev/null
serve
login >/dev/null
for role in operation logs image-trust; do qf role activate "$role" >/dev/null; done
check "they find the logs" test "$(entries)" -gt "$after"

echo "The disk with the logs is full"
check "a Cube starts" lasting patient 'trap "echo finished; exit 0" TERM; while :; do sleep 1; done'
fallocate -l 500M /srv/logs-one/filler
check "the server warns" eventually sh -c "'$bin/qf-runtime' server | grep -q 'ACT NOW'"
rest=$(($(df --output=avail -B1M /srv/logs-one | tail -n 1) - 40))
fallocate -l "${rest}M" /srv/logs-one/more
check "the Cube stops" patiently says patient "State     ended, exit code 0"
check "it could finish its work" said patient "^finished"
qf server >"$work/seen" 2>&1
check "the server says why" grep -q "^HALTED    the disk with the logs is full" "$work/seen"
check "and what helps" grep -q "qf log move --to" "$work/seen"
refuses "nothing starts now" 1 shell other 'sleep 1'
check "the reason is named" grep -q "no Cube can run at the moment" "$work/answer"
sleep 3
check "the Cube waits" says patient "Waiting   the logs cannot be written"
dd if=/dev/zero of=/srv/logs-one/last bs=4096 2>/dev/null
check "even without any room, people can sign in" login
check "and get the role they need" qf role activate logs
qf role activate operation >/dev/null
check "another folder for them can be chosen" qf storage set "$work"
qf storage set /srv >/dev/null
mkdir -p /srv/logs-small
mount -t tmpfs -o size=100M,mode=755 none /srv/logs-small
refuses "the logs do not go where they would be stuck again" 1 qf log move --to /srv/logs-small
check "the reason is named" grep -q "has too little room" "$work/answer"
umount /srv/logs-small

echo "Moving them away solves it"
check "they move" qf log move --to /srv/logs-two
check "the Cube starts by itself" patiently run_of patient 2
qf server >"$work/seen" 2>&1
refuses "the server is no longer halted" 1 grep -q "^HALTED" "$work/seen"
qf audit --last 50 >"$work/seen" 2>&1
check "the audit names the warning" grep -q "server  warn-log-disk" "$work/seen"
check "the halt" grep -q "server  halt  logs  done  the disk with the logs is full" "$work/seen"
check "and the end of it" grep -q "server  continue" "$work/seen"
check "it is complete" grep -q "entries, complete" "$work/seen"

echo "Their disk is missing"
kill "$service"
wait "$service" 2>/dev/null
umount /srv/logs-two
"$bin/qf-host" 2>>"$work/api.log" &
service=$!
check "the reason is named" eventually grep -q "the logs lie in /srv/logs-two/qubefabric-audit, is its disk missing" "$work/api.log"
check "no other audit begins" test ! -e /srv/logs-two/qubefabric-audit
mount -o loop "$work/logs-two.disk" /srv/logs-two
check "with it the services start" patiently login
qf role activate operation >/dev/null
check "the Cube stops" qf cube stop patient
qf role activate logs >/dev/null
check "they can go back to the first disk, into a new folder" qf log move --to logs-back
umount /srv/logs-one /srv/logs-two
