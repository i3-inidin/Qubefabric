# A running database is backed up and comes back. Included by volumes.sh.
# shellcheck shell=sh disable=SC2154

backup=$work/data/backup
backed_up() { # backed_up <words>: the latest work has ended like this
    qf backup list >"$work/list" 2>&1
    ! grep -q "^ *under way" "$work/list" && grep -q "^          .*$1" "$work/list"
}
latest() { qf backup list 2>/dev/null | grep -Em1 '^[a-z0-9-]+/[0-9]+$'; }
count() { qf backup list 2>/dev/null | grep -Ec '^[a-z0-9-]+/[0-9]+$'; }
moving() { # no file system of a volume stands still
    [ -z "$(ls /run/qubefabric-prototype/volumes-still 2>/dev/null)" ]
}
write() { ask "update notes set text = '$1'; checkpoint" >/dev/null; }

echo "Backups"
qf role activate connections >/dev/null
printf 'swordfish\nyes\n%s\n' "$passphrase" | person secret set word >/dev/null 2>&1
manifest box '["/bin/sh", "-c", "trap \"exit 0\" TERM; while :; do sleep 1; done"]'
jq '.restart = true | .secrets = [{ name: "word" }]' "$work/box.json" >"$work/app.json"
qf cube start app --manifest "$work/app.json" --images "$images/box" >/dev/null 2>&1
qf connection allow --from app --to db --port 5432 >/dev/null 2>&1
refuses "nobody has said where to" 1 qf backup now
refuses "a folder anywhere is refused" 1 qf backup set "$work/backup"
check "the way is named" grep -q "qf storage set" "$work/answer"
refuses "folders of the system are no place for data" 1 qf storage set /etc/data
check "a folder for backups and logs is chosen" qf storage set "$work/data"
check "the preview says that it is new" grep -q "the folder is not there yet" "$work/check"
# The free room changes until somebody confirms, and then the order would be refused.
check "it names the size of the disk only" grep -q "^Disk      [0-9]* MiB in all$" "$work/check"
check "it is there" test -d "$work/data"
refuses "a name does not lead out of it" 1 qf backup set ../elsewhere
refuses "it does not lie within Qubefabric" 1 qf backup set /var/lib/qubefabric-prototype/cubes
refuses "a time of day is needed" 1 qf backup set "$backup" --at 2:30
check "a plan is made" qf backup set backup --keep 2
check "the preview says what waits" grep -q "writes to its volume waits" "$work/check"
check "one is made now" qf backup now
check "it is complete" patiently backed_up "[0-9] Cubes, [0-9]* MiB"
first=$(latest)
check "it is in the list" test -n "$first"
check "the database still answers" remembers
check "nothing stands still any more" moving
check "nobody can read the data in it" sh -c "! grep -rqa '$marker' '$backup'"
check "nor the secret" sh -c "! grep -rqa swordfish '$backup'"
check "only root can look into it" sh -c "[ \$(stat -c %a '$backup/qubefabric') = 700 ]"
size=$(du -sm "$backup" | cut -f1)
check "the database goes on" write changed
qf backup now >/dev/null 2>&1
check "a second one is complete" patiently backed_up "[0-9] Cubes, [0-9]* MiB"
grown=$(($(du -sm "$backup" | cut -f1) - size))
check "it only needs room for what is new ($grown of $size MiB)" test $((grown * 2)) -lt "$size"

echo "One Cube comes back"
refuses "it must not run meanwhile" 1 qf backup restore "$first" --cube db
check "the reason is named" grep -q "Stop it first" "$work/answer"
qf cube stop db >/dev/null 2>&1
check "it comes back" qf backup restore "$first" --cube db
check "the preview names the loss" grep -q "^Lost      everything in its volume data" "$work/check"
check "it is complete" patiently backed_up "db came back"
check "it starts by itself, with its earlier data" patiently remembers

echo "Everything comes back"
numbers=$(jq .firstUser "$data/db/state.json")
for name in db app; do
    qf cube stop "$name" >/dev/null 2>&1
    qf cube remove "$name" >"$work/removed" 2>&1 || cat "$work/removed"
done
qf secret remove word >/dev/null 2>&1
# It takes the user numbers that the database had, so that one gets others.
shell squatter true >/dev/null 2>&1
check "nothing is left" sh -c "[ ! -e '$volumes/db' ] && [ ! -e '$data/db' ] && [ ! -e '$data/app' ]"
check "it is brought back" qf backup restore "$first"
cp "$work/check" "$work/shown"
check "the preview names the secret" grep -q "^Secrets   word come back" "$work/shown"
check "and the permission" grep -q "^Permitted app -> db:5432" "$work/shown"
check "it is complete" patiently backed_up "came back"
check "the database runs with its data" patiently remembers
check "with other user numbers than before" test "$(jq .firstUser "$data/db/state.json")" != "$numbers"
check "the other Cube runs as well" patiently says app "State     running"
qf connection list >"$work/check" 2>&1
check "it may reach the database again" grep -q "^app -> db:5432" "$work/check"
check "it has its secret" sh -c "[ \"\$(nsenter -t $(pid app) -m cat /run/secrets/word)\" = swordfish ]"
qf audit --last 300 >"$work/check" 2>&1
check "the audit names backup and return" sh -c "grep -q 'server  back-up' '$work/check' && grep -q 'server  restore' '$work/check'"

echo "A backup nobody can trust"
sheet=$backup/qubefabric/$(echo "$first" | sed 's,/,/backups/,')/sheet.json
cp "$sheet" "$work/sheet.json"
sed -i 's/"wanted":true/"wanted":false/' "$sheet"
refuses "changed settings are noticed" 1 qf backup restore "$first"
check "the reason is named" grep -q "changed the settings" "$work/answer"
cp "$work/sheet.json" "$sheet"

. "$here/copies.sh"

echo "Every day"
mv "$backup/qubefabric" "$backup/away"
refuses "a missing disk is noticed" 1 qf backup now
mv "$backup/away" "$backup/qubefabric"
next=$(date -d "+1 minute" +%H:%M)
check "the time comes soon" qf backup set "$backup" --at "00:00,$next" --keep 2
before=$(latest)
another() { [ "$(latest)" != "$before" ]; }
soon() { patiently another || patiently another; }
check "a backup is made by itself" soon
check "only two are kept" test "$(count)" = 2
refuses "the first one is gone" 1 qf backup restore "$first"
check "no more are made" qf backup off
qf cube stop app >/dev/null 2>&1
qf cube remove app >/dev/null 2>&1
