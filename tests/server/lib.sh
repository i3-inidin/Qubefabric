# Helpers for the tests of a whole server. Included by inside.sh.
# shellcheck shell=sh disable=SC2154,SC2034

state=/var/lib/qubefabric-prototype/local/state.json
passphrase="a passphrase for tests"
public=$home/anna.pub.pem
unit=/etc/systemd/system/qubefabric-prototype.service
# Outside of the folders that are compared, and kept over a restart.
before=/var/tmp/before
failed=0

pass() { echo "  ok    $1"; }
fail() {
    echo "  FAIL  $1"
    sed 's/^/        /' /tmp/output | tail -n 15
    failed=1
}
check() { # check <text> <command...>
    text=$1
    shift
    # Only now, so that a check can look at the output of the one before it.
    "$@" >/tmp/newer 2>&1
    result=$?
    mv /tmp/newer /tmp/output
    if [ "$result" = 0 ]; then pass "$text"; else fail "$text"; fi
}
refuses() { # refuses <text> <command...>
    text=$1
    shift
    if "$@" >/tmp/output 2>&1; then fail "$text"; else pass "$text"; fi
}
missing() { ! names "$1"; }
names() { cat /tmp/output && grep -q -- "$1" /tmp/output; }
qf() { # as an ordinary user, confirms and gives the passphrase if asked
    printf 'yes\n%s\n' "$passphrase" |
        runuser -u admin -- env XDG_RUNTIME_DIR="/run/user/1000" qf "$@"
}
login() {
    printf '%s\n' "$passphrase" |
        runuser -u admin -- env XDG_RUNTIME_DIR="/run/user/1000" qf login anna --key "$home/anna.key"
}
setup() { # setup <answer> <words...>
    answer=$1
    shift
    echo "$answer" | ./qf-setup "$@"
}
eventually() {
    for _ in $(seq 100); do
        "$@" && return 0
        sleep 0.1
    done
    return 1
}
patiently() { eventually "$@" || eventually "$@" || eventually "$@" || eventually "$@" || eventually "$@" || eventually "$@"; }
ask() { # asks the database, inside of its Cube
    nsenter --target "$(jq -r .phase.pid /var/lib/qubefabric-prototype/cubes/db/state.json)" \
        --all --setuid 70 --setgid 70 env PGPASSWORD=test psql -h 127.0.0.1 -U postgres -tAc "$1"
}
remembers() { [ "$(ask "select text from notes" 2>/dev/null)" = kept ]; }
says() { # what it says is shown if the check fails
    qf cube status "$1" >/tmp/status 2>&1
    cat /tmp/status
    grep -q -- "$2" /tmp/status
}
server() { qf server | grep -q -- "$1"; }
key() { printf '%s\n%s\n' "$passphrase" "$passphrase" | runuser -u admin -- ./qf account key "$home/anna.key"; }
chip() { python3 chip.py "$@"; }
unchanged() { # everything on the server is as it was before the first installation
    snapshot >/tmp/now 2>/dev/null
    diff "$before" /tmp/now
}
services() { pgrep -x 'qf-(host|api|audit|issuer|keys|local)' | wc -l; }
all_services() { [ "$(services)" = 6 ]; }
# Every file on the disk and every setting an installation could touch. Debian sets up
# apt-listchanges by itself, some time after the first start.
snapshot() {
    find /etc /opt /usr /var/lib /srv /root -xdev \
        ! -path '/var/lib/systemd/*' ! -path '/var/lib/cloud*' ! -path '/var/lib/private*' \
        ! -path '/var/lib/chrony*' ! -path '/etc/resolv.conf' ! -path '/var/lib/dhcpcd*' \
        ! -path '/var/lib/apt/*' ! -path '/var/lib/dpkg/*' ! -path '/var/cache/*' \
        ! -name '*listchanges*' \
        '(' -type f -printf '%p %s %m %U %G %T@\n' -o -type l -printf '%p %l\n' \
        -o -printf '%p %m %U %G\n' ')' | sort
    # Without the sessions of the test itself.
    find /run/qubefabric* /sys/fs/cgroup/qubefabric* -printf '%p\n' 2>/dev/null
    systemctl list-unit-files --no-legend --no-pager | grep -v " transient " | grep -v listchanges | sort
    dpkg-query -W
}
lost_rights() { # starting over tells every running Cube at once
    qf connection log web | grep "belongs to an earlier state of the server"
}
