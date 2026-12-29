# Runs Cubes from the approval of an image to a lost supervisor.
# shellcheck shell=sh disable=SC2154

echo "Only approved images"
manifest web null
refuses "without a trusted key nothing starts" 1 start web web
check "a key is created" "$bin/qf" image key "$work/operator.pem"
refuses "an existing key is not overwritten" 1 "$bin/qf" image key "$work/operator.pem"
check "the secret part is private" sh -c "[ \$(stat -c %a '$work/operator.pem') = 600 ]"
install -m 644 "$work/operator.pem" "$work/mistake.pem"
refuses "the secret part cannot be trusted by mistake" 1 qf image trust "$work/mistake.pem"
rm "$work/mistake.pem"
check "the public part is trusted" qf image trust "$work/operator.pub.pem"
refuses "an unsigned image is refused" 1 start web web
check "the reason is named" grep -q "not signed by a trusted key" "$work/answer"
"$bin/qf" image key "$work/stranger.pem" >/dev/null
accept web "$work/stranger.pem" --offline >/dev/null
refuses "an image signed by a stranger is refused" 1 start web web
refuses "without a decision nothing is signed" 1 sh -c \
    "echo no | '$bin/qf' image sign '$images/web' --key '$work/operator.pem' --source test --offline"
refuses "without a source nothing is signed" 2 "$bin/qf" image sign "$images/web" --key "$work/operator.pem"
check "an image is signed" accept web "$work/operator.pem" ""
cp "$work/check" "$work/answer"
sed 's/^/        /' "$work/answer" | head -n 12
check "its packages were counted" grep -qE "^Contains  .*, [0-9]{2,} packages" "$work/answer"
check "its known weaknesses were looked up" grep -qE "^Weakness  [0-9]+ known on 20.*osv.dev" "$work/answer"
check "another image is signed" accept box "$work/operator.pem" --offline
cp "$work/check" "$work/answer"
check "unknown content is named" grep -q "content unknown" "$work/answer"
check "a skipped look-up is named" grep -q "NOT CHECKED" "$work/answer"
refuses "a missing part of an order is named" 2 qf cube start web --images "$images/web"
check "with an example" grep -q -- "missing: --manifest" "$work/answer"

echo "A web server from a public image"
check "starts" start web web
check "the preview names the stated origin" grep -q "as stated by the operator" "$work/check"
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
began=$(date +%s)
check "ends when forced" qf cube stop stubborn --force
check "the preview promised it its time" grep -q "is asked to finish and gets 5 s" "$work/check"
check "a forced end really gave it its time" test $(($(date +%s) - began)) -ge 5
check "is reported as killed" says stubborn "killed (signal 9)"
check "leaves nothing behind" nothing_left stubborn

echo "A program that needs time to finish its work"
check "starts" shell careful 'trap "sleep 8; exit 0" TERM; while :; do sleep 1; done'
refuses "is still running when the time is up" 4 qf cube stop careful
check "is told apart from one that does not react" grep -q "was asked to stop" "$work/answer"
check "finishes its work and ends by itself" eventually says careful "exit code 0"
check "leaves nothing behind" nothing_left careful

check "starts again" shell careful 'trap "echo asked; sleep 2; exit 0" TERM; while :; do sleep 1; done'
sleep 1
check "a forced end asks first" qf cube stop careful --force
check "the program could finish its work" says careful "exit code 0"

echo "Asking twice"
check "starts" shell twice 'trap "echo asked" TERM; while :; do sleep 1; done'
refuses "the first request is noticed" 4 qf cube stop twice
refuses "the second request only waits" 4 qf cube stop twice
check "the program was asked once" sh -c "[ \$(grep -c asked '$data/twice/output.log') = 1 ]"
check "its output is private" sh -c "[ \$(stat -c %a '$data/twice/output.log') = 600 ]"
began=$(date +%s)
check "ends when forced" qf cube stop twice --force
check "the preview says that its time counts from then" grep -q "already been asked" "$work/check"
check "it does not get the time once more" test $(($(date +%s) - began)) -lt 5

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

echo "A process that cannot be recognized"
check "starts" shell hidden 'trap "exit 0" TERM; while :; do sleep 1; done'
sleep 1
pkill -KILL -f 'qf-runtime supervise hidden'
blind() { # the helper sees everything except the start time of this process
    unshare --mount sh -c 'mount -t tmpfs none "/proc/$1" && shift && "$@"' sh "$(pid hidden)" "$@"
}
for order in "status hidden" "stop hidden" "force-end hidden" "check start hidden $images/box"; do
    # shellcheck disable=SC2086
    refuses "\"${order%% /*}\" does not take it for ended" 1 blind "$bin/qf-runtime" $order <"$work/box.json"
    check "the missing proof is named" grep -q "it is unclear whether process" "$work/answer"
done
check "it was not harmed" says hidden "State     running"
check "stops again" qf cube stop hidden

echo "Remains of a start that was interrupted"
check "starts" shell remains 'trap "exit 0" TERM; while :; do sleep 1; done'
pkill -KILL -f 'qf-runtime supervise remains'
state=$data/remains/state.json
jq '.phase = { name: "starting" }' "$state" >"$work/state" && cat "$work/state" >"$state"
refuses "are not taken for ended" 1 qf cube status remains
check "the way out is named" grep -q "qf cube stop remains --force" "$work/answer"
refuses "nothing is started beside them" 1 shell remains 'exit 0'
check "are ended when forced" qf cube stop remains --force
check "leave nothing behind" nothing_left remains
