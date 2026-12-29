# Checks who may do what. Included by run.sh.
# shellcheck shell=sh disable=SC2154

echo "The first administrator"
key=$work/session/admin.key
create_key() { printf '%s\n%s\n' "$1" "$2" | person account key "$key"; }
refuses "a short passphrase is refused" 1 create_key short short
refuses "a typing error is noticed" 1 create_key "$passphrase" "$passphrase!"
check "a personal key is created" create_key "$passphrase" "$passphrase"
check "it is private" sh -c "[ \$(stat -c %a '$key') = 600 ]"
check "it is protected by the passphrase" sh -c "! grep -q 'PRIVATE KEY' '$key'"
public=$work/session/admin.pub.pem
refuses "an ordinary user cannot create accounts" 1 \
    runuser -u tester -- "$bin/qf-api" setup admin "$public"
check "the installation creates the account" "$bin/qf-api" setup admin "$public"
refuses "there is no second first administrator" 1 "$bin/qf-api" setup other "$public"

echo "Sign-in"
refuses "without the service nothing happens" 1 login
# A small disk of its own, so that it can really be filled later.
mkdir -p "$audit"
mount -t tmpfs -o size=1m,mode=700 none "$audit"
serve
refuses "a second service is refused" 1 "$bin/qf-api" serve
refuses "without a session nothing is shown" 1 qf cube status web
wrong() { printf 'another passphrase\n' | person login admin --key "$key"; }
refuses "a wrong passphrase is refused" 1 wrong
unknown() { printf '%s\n' "$passphrase" | person login root --key "$key"; }
refuses "an unknown account is refused" 1 unknown
check "the right passphrase opens a session" login
session=$work/session/qubefabric-prototype-session.json
check "the session is private" sh -c "[ \$(stat -c %a '$session') = 600 ]"
check "looking needs no role" qf audit
garbage() { # what is not understood must not harm the service
    python3 -c 'import socket
s = socket.socket(socket.AF_UNIX)
s.connect("/run/qubefabric-prototype/api.sock")
s.sendall(b"{\"kind\":\"signIn\"}\n" + b"\xff" * 100000)' && qf whoami
}
check "nonsense does not harm the service" garbage

echo "Roles and confirmation"
trusts_nothing() { qf image trusted 2>&1 | grep -q "no key is trusted"; }
"$bin/qf" image key "$work/first.pem" >/dev/null
refuses "without an active role nothing changes" 1 qf image trust "$work/first.pub.pem"
check "the missing role is named" grep -q "qf role activate image-trust" "$work/answer"
refuses "an unknown role is refused" 1 qf role activate root
refuses "an endless role is refused" 1 qf role activate operation --minutes 100000
check "a role is activated" qf role activate image-trust
answer() { printf '%s\n' "$1" "$2" | person image trust "$work/first.pub.pem"; }
refuses "no confirmation, no change" 1 answer no "$passphrase"
refuses "a critical order needs the right passphrase" 1 answer yes "another passphrase"
check "so far nothing has changed" trusts_nothing
check "with both it takes effect" answer yes "$passphrase"
check "and can be taken back" qf image distrust "$(qf image trusted)"

echo "The end of a session"
cp -p "$session" "$work/copy.json"
check "the session is closed" qf logout
cp -p "$work/copy.json" "$session"
refuses "a kept copy of it is worthless" 1 qf whoami
check "a new session opens" login
refuses "roles do not survive the session" 1 qf image trust "$work/first.pub.pem"
for role in operation forced-end image-trust; do
    check "the role $role is activated" qf role activate "$role"
done
