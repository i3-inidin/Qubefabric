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
mkdir "$work/backup"
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/CN=www.example.org" \
    -addext "subjectAltName=DNS:www.example.org" -days 30 -keyout "$work/site.key" -out "$work/site.pem" 2>/dev/null
node "$here/../web/pages.mjs" "$invitation" "$images/box" "$pictures" "$work/site" "$work/backup" >"$work/pages" 2>&1 &
person=$!
for _ in $(seq 180); do
    grep -q "signed in again" "$work/pages" && break
    kill -0 "$person" 2>/dev/null || break
    sleep 1
done
qf whoami >"$work/seen" 2>&1
check "the command line lists the passkey" grep -q "^Passkey   laptop" "$work/seen"
check "it removes it" qf passkey remove laptop
wait "$person" || failed=1
cat "$work/pages"

echo "Further people"
refuses "an unknown role is refused" 1 qf account add kim --key "$public" --roles "operation,king"
check "a person is added" qf account add kim --key "$public" --roles operation
refuses "the name is taken" 1 qf account add kim --key "$public" --roles operation
refuses "the last administrator stays" 1 qf account remove admin
check "the person is removed" qf account remove kim
refuses "and is gone" 1 qf account remove kim
