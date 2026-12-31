# Cubes that are supposed to run are started again. Included by run.sh.
# shellcheck shell=sh disable=SC2154

lasting() { # lasting <name> <script>: like shell, but it is started again
    manifest box "$(jq -n --arg script "$2" '["/bin/sh", "-c", $script]')"
    jq '.restart = true' "$work/box.json" >"$work/lasting.json"
    qf cube start "$1" --manifest "$work/lasting.json" --images "$images/box"
}
run_of() { [ "$(jq -r .generation "$data/$1/state.json")" -ge "$2" ] && says "$1" "State     running"; }
said() { qf cube log "$1" 2>&1 | grep -q -- "$2"; }

echo "A program that crashes"
login >/dev/null
qf role activate operation >/dev/null
qf role activate image-trust >/dev/null
check "starts" lasting steady 'trap "exit 0" TERM; echo "hello $$"; while :; do sleep 1; done'
check "the preview says that it is started again" grep -q "^Again     after its program has ended" "$work/check"

mv "$images/box" "$images/box.away"
kill -KILL "$(pid steady)"
check "is started again, without its image folder" eventually run_of steady 2
check "its output tells both runs apart" eventually said steady "^--- steady-2, "
check "and shows what the first one said" said steady "^--- steady-1, "
mv "$images/box.away" "$images/box"
qf audit --last 300 >"$work/check" 2>&1
check "the audit names the start" grep -q "server  start-again  cube steady  done  as steady-2" "$work/check"

echo "The services end meanwhile"
kill "$service"
wait "$service" 2>/dev/null
kill -KILL "$(pid steady)"
# As after a restart of the system that keeps the memory (soft reboot).
touch /run/qubefabric-prototype/closing
serve
login >/dev/null
qf role activate operation >/dev/null
qf role activate image-trust >/dev/null
check "it is started again with them" eventually run_of steady 3

echo "A program that cannot run"
check "starts" lasting failing 'sleep 1; exit 3'
check "is tried again" eventually run_of failing 2
check "the reason is shown" eventually says failing "Waiting   failing-[0-9]* has ended, exit code 3"
check "it can be stopped although it is not running" eventually qf cube stop failing
last=$(jq -r .generation "$data/failing/state.json")
sleep 5
check "from then on it stays that way" test "$(jq -r .generation "$data/failing/state.json")" = "$last"
refuses "it waits for nothing any more" 1 says failing "Waiting"

echo "An image that is no longer trusted"
operator=$(qf image trusted)
check "the key is no longer trusted" qf image distrust "$operator"
kill -KILL "$(pid steady)"
check "the Cube stays down" eventually says steady "Waiting   .*no key for images is trusted"
check "the key is trusted again" qf image trust "$work/operator.pub.pem"
check "it starts by itself" patiently run_of steady 4
check "it stops" qf cube stop steady
sleep 2
check "and stays that way" says steady "State     ended"
check "nothing of it is left" nothing_left steady
