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
long() { soon "$@" || soon "$@" || soon "$@"; } # the average needs some minutes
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
echo "Logs on another server"
elsewhere() { # elsewhere <option...>: sends them there with a token
    printf 'token-7\nyes\n%s\n' "$passphrase" | person log forward https://127.0.0.1:9443/logs \
        --certificate "$work/receiver.pem" --token "$@"
}
qf role activate logs >/dev/null
refuses "nothing is sent at first" 1 qf log test
check "the audit and the output are sent" elsewhere --form lines --what audit,output
check "one entry is accepted" qf log test
check "the audit is there" eventually told logs '"action":"start-cube".*"source":"audit"\|"source":"audit".*"start-cube"'
check "with the token" told logs "^Bearer token-7"
first=$(grep -c '"number":1,' "$inbox/logs")
manifest box '["/bin/sh", "-c", "echo spoken by a Cube; while :; do sleep 1; done"]'
qf cube start speaks --manifest "$work/box.json" --images "$images/box" >/dev/null
check "so is what a Cube writes" patiently told logs "spoken by a Cube"
check "nothing is sent twice" test "$first" = 1
touch "$inbox/refuse"
# Something new has to be sent for that.
qf cube stop speaks --force >/dev/null
check "that it fails is shown" patiently sh -c "'$bin/qf-runtime' server | grep -q 'which fails'"
rm "$inbox/refuse"
check "later it goes on" long told logs '"action":"stop-cube"'
check "the audit has no gap there" sh -c "grep -o '\"number\":[0-9]*' '$inbox/logs' | cut -d: -f2 |
    awk 'NR > 1 && \$1 != last + 1 { bad = 1 } { last = \$1 } END { exit bad }'"
check "as OpenTelemetry" elsewhere
check "everything comes again for that" patiently told logs '"resourceLogs"'
check "the audit is kept for a year" qf log keep 365
check "the server says so" sh -c "'$bin/qf-runtime' server | grep -q '^Kept      the audit for 365 days'"
refuses "no time makes no sense" 1 qf log keep 0
check "logs stay here again" qf log forward off
check "the token is in no log" sh -c "! grep -rq token-7 '$audit'"
qf cube remove speaks >/dev/null 2>&1

echo "Several receivers, and own limits"
mail_to swordfish >/dev/null
check "a second one is chosen" qf alert set "$hook" --certificate "$work/receiver.pem" --name team --topics server
refuses "then a name is needed" 1 qf alert test
check "both are named" grep -q "main, team" "$work/answer"
refuses "unknown topics are refused" 1 qf alert topics weather --name team
check "other topics are chosen without the address" qf alert topics backup,server --name team
check "the preview names them" grep -q "^About     backup, server" "$work/check"
refuses "a limit has to make sense" 1 qf alert rules --disk 200
check "the disk is always too full for this" qf alert rules --disk 1 --memory 1 --again off
rules_listed() { qf alert list 2>&1 | grep -q "^Disk      of the server: from 1 %"; }
check "the limits are listed" rules_listed
check "the team hears of the disk" soon told web "PROBLEM: The disk of the server is"
check "and of the memory" long told web "of the memory of the server are in use"
check "and so do the others" soon told mail "PROBLEM: The disk of the server is"
check "the usual limits are back" qf alert rules
check "that is over" soon told web "SOLVED: The disk of the server is"
check "one of them is not told any more" qf alert off team
check "nobody is told any more" qf alert off
qf cube remove weak >/dev/null 2>&1
kill "$receiver"
