# Variables, secrets, and the end of a Cube that nobody needs. Included by run.sh.
# shellcheck shell=sh disable=SC2154

content="only for this test"
stores() { # stores <name> <content>
    printf '%s\nyes\n%s\n' "$2" "$passphrase" | person secret set "$1"
}
said() { qf cube log "$1" 2>&1 | grep -q -- "$2"; }
kept_apart() { ! grep -rqF --exclude="output*.log" "$1" "$data" "$audit"; }

echo "Variables and secrets"
for role in operation connections data-deletion; do qf role activate "$role" >/dev/null; done
accept box "$work/operator.pem" --offline >/dev/null
manifest box "$(jq -n '["/bin/sh", "-c", "trap \"exit 0\" TERM
    echo \"mode is $MODE, variable is $PASSWORD, file is $(cat /run/secrets/password)\"
    while :; do sleep 1; done"]')"
jq '.environment = { MODE: "test" } | .secrets = [{ name: "password", variable: "PASSWORD" }]' \
    "$work/box.json" >"$work/given.json"
given() { qf cube "$1" given --manifest "$work/given.json" --images "$images/box"; }
refuses "a missing secret prevents the start" 1 given start
check "the reason is named" grep -q "there is no secret password" "$work/answer"
check "it is stored" stores password "$content"
check "the preview does not contain it" sh -c "! grep -qF '$content' '$work/check'"
check "the Cube starts" given start
check "the preview names both" grep -q "^Secret    password, as the file /run/secrets/password and as PASSWORD" "$work/check"
check "its program has them" eventually said given "mode is test, variable is $content, file is $content"
check "neither the Cube folder nor the audit contains it" kept_apart "$content"
qf secret list >"$work/check" 2>&1
check "the list names who uses it" grep -q "^password .*used by given" "$work/check"
refuses "it cannot be deleted meanwhile" 1 qf secret remove password

echo "A restart"
check "is ordered with the same manifest" given update
check "the preview calls it a restart" grep -q "^Restart   cube given" "$work/check"
check "it is running" eventually says given "Instance  given-2"
refuses "there is no former version" 1 qf cube back given

echo "The end of a Cube"
qf connection allow --from given --to other --port 80 >/dev/null
refuses "a running Cube cannot be deleted" 1 qf cube remove given
qf cube stop given >/dev/null
check "a stopped one can" qf cube remove given
check "the preview names what goes with it" grep -q "^Withdrawn the connection given -> other:80" "$work/check"
check "nothing is left of its folder" test ! -e "$data/given"
qf connection list >"$work/check" 2>&1
refuses "nor of its connection" 1 grep -q given "$work/check"
check "now the secret can be deleted" qf secret remove password
jq 'del(.secrets)' "$work/given.json" >"$work/later.json" && mv "$work/later.json" "$work/given.json"
check "a later Cube of this name starts" given start
check "its runs are counted on" says given "Instance  given-3"
qf cube stop given >/dev/null
qf cube remove given >/dev/null
