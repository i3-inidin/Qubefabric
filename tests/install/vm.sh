#!/bin/sh
# A person finds Qubefabric, runs install.sh on a fresh small server and uses the
# browser. Usage: vm.sh <branch> <root or admin>
# Needs KVM, QEMU, cloud-localds, expect, Node.js and Chrome.
set -u
here=$(cd "$(dirname "$0")" && pwd)
branch=$1
failed=0
. "$here/../machine.sh"

check() { # check <text> <command...>
    text=$1
    shift
    if "$@" >"$work/check" 2>&1; then echo "  ok    $text"; else
        echo "  FAIL  $text"
        sed 's/^/        /' "$work/check" | tail -n 20
        failed=1
    fi
}
# Without the text that is replaced again and again on the same line.
seen() { sed 's/\r*$//' "$work/seen" | tr '\r' '\n' | sed 's/\x1b\[[0-9;]*[mK]//g' | grep -v '^  \.\.\. ' | cat -s; }
shown() { seen | grep -q -- "$1"; }
person() { # person <choice>: runs the script at a real terminal
    expect "$here/person.exp" "$1" ssh -tt -i "$work/key" -p 2222 -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR "$person@127.0.0.1" \
        "QF_BRANCH=$branch sh install.sh" >"$work/seen" 2>&1
}
tell() { seen | sed 's/^/        | /'; }

begin_machine "$2" 2048 12G || exit 1
vm 'cat >install.sh' <"$here/../../install.sh"

echo "== The first installation, by $2"
# Somebody without root rights names a folder that is there already.
if [ "$2" = root ]; then FOLDER=''; else FOLDER=/srv; fi
export FOLDER
person none &
script=$!
for _ in $(seq 1500); do
    shown '#invite=' && break
    kill -0 "$script" 2>/dev/null || break
    sleep 1
done
invitation=$(seen | grep -o 'http://localhost:7480/#invite=[0-9a-f]*' | head -n 1)
if [ -n "$invitation" ]; then
    tunnel web 7480
    check "the page is there through the tunnel" curl -fsS --retry 20 --retry-delay 1 \
        --retry-all-errors -o /dev/null http://localhost:7480/
    node "$here/browser.mjs" "$invitation" "${PICTURES:-$work}" || failed=1
else
    kill "$script" 2>/dev/null
fi
wait "$script"
check "the script has come to its end" test "$?" = 0
tell
check "it says that everything is ready" shown "Qubefabric is ready"
check "it noticed the passkey" shown "the passkey laptop works"
check "it names the way to the server" shown "ssh -L 7480:localhost:7480 $person@"
check "nothing went wrong on the way" sh -c "! grep -q FAIL '$work/seen'"
check "the passphrase was never shown" sh -c "! grep -q 'a passphrase for tests' '$work/seen'"
check "nor is it in the log, and no invitation" vm "! grep -rq 'a passphrase for tests\|#invite=' /srv/qubefabric/install.log"
check "nobody else can look into the folder" test "$(vm stat -c %a /srv/qubefabric)" = 700
check "nothing lies in the home directory" vm "! ls -d qubefabric .cargo .rustup 2>/dev/null"
check "no session is left" vm "! ls -d /dev/shm/qubefabric* 2>/dev/null"
export FOLDER=''

echo "== Called again: update"
person 1
check "there is nothing newer" shown "is installed already"

echo "== Called again: remove"
person 3
check "the script has come to its end" test "$?" = 0
seen | tail -n 25 | sed 's/^/        | /'
vm 'ls -d /opt/qubefabric* /var/lib/qubefabric* /run/qubefabric* /usr/local/bin/qf \
    /usr/local/sbin/qf-setup /etc/systemd/system/qubefabric* 2>/dev/null' >"$work/left"
check "nothing is left" sh -c "! grep . '$work/left'"
check "nothing is mounted any more" vm "! grep qubefabric /proc/self/mountinfo"
check "the key is still there" vm test -s /srv/qubefabric/admin.key

echo "== Installed anew, and interrupted before the browser"
person stop
check "the earlier key is used" shown "Your key from an earlier attempt"
check "it says how to go on" shown "Interrupted"
check "no session is left" vm "! ls -d /dev/shm/qubefabric* 2>/dev/null"
check "both Cubes run" vm "pgrep -f '[n]ginx: master' && pgrep -f '[g]rep title'"
seen | tail -n 25 | sed 's/^/        | /'
[ "$failed" = 0 ] && echo "the installation works"
exit "$failed"
