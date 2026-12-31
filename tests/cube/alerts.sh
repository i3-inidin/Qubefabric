# Somebody outside is told when something is wrong. Included by run.sh.
# shellcheck shell=sh disable=SC2154

inbox=$work/inbox
mkdir "$inbox"
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/CN=receiver" \
    -addext "subjectAltName=IP:127.0.0.1" -days 2 -keyout "$work/receiver.key" -out "$work/receiver.pem" 2>/dev/null
python3 "$here/receiver.py" "$work/receiver.pem" "$work/receiver.key" "$inbox" >"$work/receiver" 2>&1 &
receiver=$!
eventually grep -q ready "$work/receiver"
told() { grep -q -- "$2" "$inbox/$1" 2>/dev/null; }
soon() { # soon <command...>: gives it two minutes, because short problems are no message
    for _ in $(seq 12); do eventually "$@" && return 0; done
    return 1
}
hook=https://127.0.0.1:9443/secret-part
mail_to() { # mail_to <password>
    printf '%s\nyes\n%s\n' "$1" "$passphrase" | person alert set smtps://127.0.0.1:9465 \
        --from server@example.org --to kim@example.org,lee@example.org \
        --account server --certificate "$work/receiver.pem"
}

echo "Alerts"
accept box "$work/operator.pem" --offline >/dev/null
qf role activate operation >/dev/null
refuses "nobody is told at first" 1 qf alert test
refuses "an address without encryption is refused" 1 qf alert set http://127.0.0.1:9443/
check "a web address is chosen" qf alert set "$hook" --certificate "$work/receiver.pem"
check "the preview does not show its secret part" sh -c "! grep -q secret-part '$work/check'"
check "a test is sent" qf alert test
check "it has arrived" told web "^/secret-part Qubefabric on "
check "nobody but root can read the address" sh -c "[ \$(stat -c %a /var/lib/qubefabric-prototype/alerts) = 700 ]"
manifest box '["/bin/sh", "-c", "sleep 1; exit 3"]'
jq '.restart = true' "$work/box.json" >"$work/weak.json"
touch "$inbox/refuse"
check "a Cube starts that ends again and again" qf cube start weak --manifest "$work/weak.json" --images "$images/box"
complains() { qf server 2>&1 | grep -q "WARNING   the latest alert could not be sent: .* status 503"; }
check "that it cannot be told is shown" soon complains
rm "$inbox/refuse"
check "it is told as soon as that works" soon told web "PROBLEM: Cube weak is not running"
listed() { qf alert list 2>&1 | grep -q "^Wrong     Cube weak is not running.*(told)"; }
check "it is listed" eventually listed
check "its end is told as well" qf cube stop weak
check "once it is certain" soon told web "SOLVED: Cube weak is not running"
check "once only" test "$(grep -c 'PROBLEM: Cube weak' "$inbox/web")" = 1
check "a mail server is chosen" mail_to swordfish
check "a test is sent" qf alert test
check "both have got it" sh -c "grep -q 'RCPT TO:<kim@example.org>' '$inbox/mail' && grep -q 'RCPT TO:<lee@example.org>' '$inbox/mail'"
check "it has a subject" told mail "^Subject: .*This is a test"
check "another password is given" mail_to wrong
refuses "it does not arrive" 1 qf alert test
check "nothing of a message is left" sh -c "! ls -d /run/qubefabric-prototype/alert-*"
check "the password is in no log" sh -c "! grep -rq swordfish '$audit'"
check "nobody is told any more" qf alert off
qf cube remove weak >/dev/null 2>&1
kill "$receiver"
