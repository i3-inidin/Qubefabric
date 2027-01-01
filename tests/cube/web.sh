# The web interface in a real browser. Included by run.sh.
# shellcheck shell=sh disable=SC2154

page=http://localhost:7480
status() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
is() { # is <status> <curl arguments...>
    wanted=$1
    shift
    [ "$(status "$@")" = "$wanted" ]
}
post() { is "$1" -X POST -d '{}' "$page/api/open" "$2" "$3" "$4" "$5"; }

echo "Who gets something from the web service"
json="Content-Type: application/json"
check "the page is there" eventually is 200 "$page/"
check "for its own page the way to the server opens" post 200 -H "Origin: $page" -H "$json"
check "another page gets nothing" post 403 -H "Origin: http://example.org" -H "$json"
check "nor does a form" post 403 -H "Origin: $page" -H "Content-Type: text/plain"
check "another name for this computer is refused" is 421 -H "Host: example.org" "$page/"
check "it is only reachable from here" sh -c "! ss -Hltn 'sport = 7480' | grep -vE '127.0.0.1:7480|\[::1\]:7480'"

echo "A person uses it"
accept box "$work/operator.pem" --offline >/dev/null
shell other 'exit 0' >/dev/null
refuses "an invitation needs a role of its own" 1 qf passkey add laptop
qf role activate accounts >/dev/null
check "an invitation is created" qf passkey add laptop
invitation=$(grep -o "$page/#invite=[0-9a-f]*" "$work/check")
check "its code is not in the audit" sh -c "! grep -rq '${invitation##*=}' '$audit'"
pictures=${PICTURES:-$work}
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/CN=www.example.org" \
    -addext "subjectAltName=DNS:www.example.org" -days 30 -keyout "$work/site.key" -out "$work/site.pem" 2>/dev/null
mkdir "$work/service"
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/CN=localhost" \
    -addext "subjectAltName=DNS:localhost" -days 2 -keyout "$work/service.key" -out "$work/service/service.pem" 2>/dev/null
python3 "$here/../web/provider.py" "$work/service/service.pem" "$work/service.key" "$work/service" &
provider=$!
python3 "$here/../web/model.py" "$work/service/service.pem" "$work/service.key" "$work/service" &
model=$!
BROWSER_TRUSTS=$(openssl x509 -in "$work/service/service.pem" -noout -pubkey |
    openssl pkey -pubin -outform der | openssl dgst -sha256 -binary | base64)
export BROWSER_TRUSTS
node "$here/../web/pages.mjs" "$invitation" "$images/box" "$pictures" "$work/site" "$work/storage" "$work/service" >"$work/pages" 2>&1 &
person=$!
for _ in $(seq 840); do
    grep -q "signed in again" "$work/pages" && break
    kill -0 "$person" 2>/dev/null || break
    sleep 1
done
qf whoami >"$work/seen" 2>&1
check "the command line lists the passkey" grep -q "^Passkey   laptop" "$work/seen"
check "it removes it" qf passkey remove laptop
wait "$person" || failed=1
kill "$provider"
cat "$work/pages"
qf audit --last 300 >"$work/seen" 2>&1
check "the audit names who signed in through the service" grep -q "mia  sign-in .*https://localhost:9444" "$work/seen"
check "and who came through a group" grep -q "server  see-groups  account ole  done" "$work/seen"
check "the model got to know the state of the server" grep -q "# This server" "$work/service/asked"
check "but nothing that was kept secret" sh -c "! grep -q 'sword fish\|open-sesame' '$work/service/asked'"
check "the audit names who has asked it" grep -q "admin  ask-assistant  small at https://localhost:9445/v1" "$work/seen"
check "but not what" sh -c "! grep -q 'get rid of' '$work/seen'"
check "it can be asked on the command line" qf assistant ask "Is there a backup" --cube postgres --output
answered() { qf assistant answer >"$work/answered" 2>&1 && grep -q "There is no backup" "$work/answered"; }
check "and answers there" eventually answered
check "with what it suggests" grep -q 'order: {"order":"backUp"}' "$work/answered"
check "it may have read what the Cube has written" grep -q "database system is ready" "$work/service/asked"
refuses "it is not asked about a Cube that does not exist" 1 qf assistant ask "What is this" --cube page
check "one's questions can be deleted" qf assistant forget
qf role activate logs >/dev/null
check "it is not needed any more" qf assistant off
refuses "then nobody is asked" 1 qf assistant ask "And now"
kill "$model"
check "the folder for backups was created" test -d "$work/storage/daily/qubefabric"
qf role activate operation >/dev/null
for name in ingress web db tool greeter cache postgres; do
    check "$name stops" qf cube stop "$name"
done

echo "Further people"
refuses "an unknown role is refused" 1 qf account add kim --key "$public" --roles "operation,king"
check "a person is added" qf account add kim --key "$public" --roles operation
refuses "the name is taken" 1 qf account add kim --key "$public" --roles operation
refuses "the last administrator stays" 1 qf account remove admin
check "they get another role" qf account roles kim operation,accounts
check "the preview says so" grep -q "^Gets      accounts" "$work/check"
refuses "the same again is refused" 1 qf account roles kim operation,accounts
check "they lose all of them" qf account roles kim none
check "that is said" grep -q "can only look" "$work/check"
refuses "the last administrator keeps the role" 1 qf account roles admin operation
check "the reason is named" grep -q "nobody else holds the role accounts" "$work/answer"
check "the person is removed" qf account remove kim
refuses "and is gone" 1 qf account remove kim

echo "Another personal key"
new=$work/session/new
printf '%s\n%s\n' "$passphrase" "$passphrase" | person account key "$new.key" >/dev/null 2>&1
refuses "the same key is refused" 1 qf account replace-key "$public"
check "the key is replaced" qf account replace-key "$new.pub.pem"
refuses "the session ends with the former key" 1 qf whoami
refuses "nobody signs in with it any more" 1 login
check "the new one opens a session" sh -c \
    "printf '%s\n' '$passphrase' | runuser -u tester -- env XDG_RUNTIME_DIR='$work/session' '$bin/qf' login admin --key '$new.key'"
qf role activate operation >/dev/null
qf role activate logs >/dev/null
check "a role ends before its time" qf role end logs
qf whoami >"$work/seen" 2>&1
check "only this one" sh -c "grep -q '^Role      logs *not active' '$work/seen' && grep -q '^Role      operation *active' '$work/seen'"
check "or all of them" qf role end
refuses "nothing can be changed without a role" 1 qf window clear
