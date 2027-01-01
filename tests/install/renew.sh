# Updates Qubefabric from its web interface, as far as the command line can show it.
# Included by vm.sh. The newer version lies in a repository on the same computer.
# shellcheck shell=sh disable=SC2154

echo "== A newer version of Qubefabric"
renewed() { # a new version ends all sessions
    vm 'qf server' >"$work/server" 2>&1
    if grep -q "please sign in" "$work/server"; then
        vm "echo 'a passphrase for tests' | qf login admin --key /srv/qubefabric/admin.key" >/dev/null 2>&1
        vm 'qf server' >"$work/server" 2>&1
    fi
    grep -q -- "$1" "$work/server"
}
patiently() { # patiently <tries> <command...>: looks every five seconds
    tries=$1
    shift
    for _ in $(seq "$tries"); do
        "$@" && return 0
        sleep 5
    done
    sed 's/^/        /' "$work/server"
    return 1
}
change() { vm "echo yes | $1"; }
vm 'cat >newer.sh' <<'END'
set -e
git clone -q "file:///srv/qubefabric/source" newer
cd newer
git config user.name tester
git config user.email tester@example.test
git checkout -q -B "$1"
git commit -q --allow-empty -m "A change for this test"
git -C /srv/qubefabric/source remote set-url origin "file://$PWD"
END
check "a newer version is there" vm "sh newer.sh '$branch'"
check "somebody is signed in" vm \
    "echo 'a passphrase for tests' | qf login admin --key /srv/qubefabric/admin.key"
check "with the role" vm "qf role activate operation"
check "the version is known" renewed "^Version   [0-9a-f]"
before=$(sed -n 's/^Version   //p' "$work/server")
refuses_update() { ! change "qf server update 0123456789"; }
check "only what was found is installed" refuses_update
check "it looks for a newer one" change "qf server look"
check "it finds it" patiently 60 renewed "^Newer "
newer=$(sed -n 's/^Newer     \([0-9a-f]*\) .*/\1/p' "$work/server")
check "the update begins" vm \
    "printf 'yes\na passphrase for tests\n' | qf server update $newer"
grep -q "A change for this test" "$work/check"
check "the preview names what is new" test "$?" = 0
check "it is built and used" patiently 360 renewed "^Version   $newer"
check "it says so" patiently 60 renewed "^Software .*$newer: done on"
check "nothing newer is left" sh -c "! grep -q '^Newer ' '$work/server'"
check "both Cubes run" vm "pgrep -f '[q]f-runtime supervise web' && pgrep -f '[q]f-runtime supervise guest'"
check "everybody signs in again" vm \
    "echo 'a passphrase for tests' | qf login admin --key /srv/qubefabric/admin.key"
check "with the role" vm "qf role activate operation"
check "the return begins" vm "printf 'yes\na passphrase for tests\n' | qf server back"
check "the version before is used" patiently 60 renewed "^Version   $before"
vm "qf role activate operation" >/dev/null
check "the packages are looked at every day" change \
    "qf server daily --qubefabric tell --packages install"
