# Changes what an order depends on while it is under way. Included by run.sh.
# shellcheck shell=sh disable=SC2154

operator=$(qf image trusted)

echo "A key is withdrawn while a Cube starts"
manifest web null
start race web >"$work/race" 2>&1 &
starting=$!
# Without a pause, to catch the helper while it unpacks the image.
until [ -e "$data/race/state.json" ] || ! kill -0 "$starting" 2>/dev/null; do :; done
pkill -STOP -f 'qf-runtime start race'
check "it is still being prepared" says race "State     starting"
check "the key is withdrawn" qf image distrust "$operator"
pkill -CONT -f 'qf-runtime start race'
refuses "the start fails" 1 wait "$starting"
check "the reason is named" grep -q "no longer trusted" "$work/race"
check "nothing is left of it" nothing_left race
check "the key is trusted again" qf image trust "$work/operator.pub.pem"

echo "A key is withdrawn and trusted again while a person decides"
mkfifo "$work/decision"
person cube start thought --manifest "$work/web.json" --images "$images/web" \
    <"$work/decision" >"$work/thought" 2>&1 &
deciding=$!
exec 8>"$work/decision"
check "the question waits" eventually grep -q "Type yes" "$work/thought"
check "the key is withdrawn" qf image distrust "$operator"
check "and trusted again" qf image trust "$work/operator.pub.pem"
echo yes >&8
exec 8>&-
refuses "the old preview does not count any more" 1 wait "$deciding"
check "the reason is named" grep -q "the situation has changed" "$work/thought"
check "nothing was started" test ! -e "$data/thought"
