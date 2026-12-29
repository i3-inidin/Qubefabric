#!/bin/sh
# One part of the test inside the virtual machine. Called by vm.sh as root.
set -u
home=/home/admin
cd "$home/test" || exit 1
state=/var/lib/qubefabric-prototype/local/state.json
passphrase="a passphrase for tests"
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
says() { qf cube status "$1" 2>&1 | grep -q -- "$2"; }
server() { qf server | grep -q -- "$1"; }
services() { pgrep -x 'qf-(host|api|audit|issuer|local)' | wc -l; }
all_services() { [ "$(services)" = 5 ]; }
# Every file on the disk and every setting an installation could touch.
snapshot() {
    find /etc /opt /usr /var/lib /srv /root -xdev \
        ! -path '/var/lib/systemd/*' ! -path '/var/lib/cloud*' ! -path '/var/lib/private*' \
        ! -path '/var/lib/chrony*' ! -path '/etc/resolv.conf' ! -path '/var/lib/dhcpcd*' \
        ! -path '/var/lib/apt/*' ! -path '/var/lib/dpkg/*' ! -path '/var/cache/*' \
        -type f -printf '%p %s %m %U %G %T@\n' -o -type l -printf '%p %l\n' \
        -o -printf '%p %m %U %G\n' | sort
    # Without the sessions of the test itself.
    find /run/qubefabric* /sys/fs/cgroup/qubefabric* -printf '%p\n' 2>/dev/null
    systemctl list-unit-files --no-legend --no-pager | grep -v " transient " | sort
    dpkg-query -W
}

case $1 in
install)
    echo "== Installation"
    snapshot >"$before" 2>/dev/null
    key() { printf '%s\n%s\n' "$passphrase" "$passphrase" | runuser -u admin -- ./qf account key "$home/anna.key"; }
    check "an ordinary user creates the key" key
    public=$home/anna.pub.pem
    refuses "an ordinary user cannot install" runuser -u admin -- ./qf-setup install anna "$public"
    refuses "nothing happens without a confirmation" setup no install anna "$public"
    check "the preview names the entry in systemd" names qubefabric-prototype.service
    check "the preview names the security chip" names "counter in the security chip"
    check "the preview knows the system" names "Debian GNU/Linux 13"
    snapshot >/tmp/now 2>/dev/null
    check "nothing was changed so far" diff "$before" /tmp/now

    unit=/etc/systemd/system/qubefabric-prototype.service
    echo "# something else" >"$unit"
    refuses "a foreign service of the same name is in the way" setup yes install anna "$public"
    check "it is named" names "$unit"
    check "it was not touched" grep -qx "# something else" "$unit"
    refuses "removal does not touch it either" setup yes remove
    check "it is still there" test -f "$unit"
    rm "$unit"

    mv /usr/sbin/runc /usr/sbin/runc.away
    refuses "a missing package is noticed" setup yes install anna "$public"
    check "it is named" names "apt install runc"
    mv /usr/sbin/runc.away /usr/sbin/runc

    foreign="/var/lib/qubefabric-prototype /run/qubefabric-prototype"
    for folder in $foreign; do
        mkdir "$folder"
        echo "not ours" >"$folder/file"
    done
    refuses "foreign folders are in the way" setup yes install anna "$public"
    refuses "removal does not take them for an installation" setup yes remove
    for folder in $foreign; do
        check "$folder is untouched" grep -qx "not ours" "$folder/file"
        rm -r "$folder"
    done

    # Fails in the middle: this service ends at once.
    mv qf-local /var/tmp/qf-local
    printf '#!/bin/sh\nexit 1\n' >qf-local
    chmod 755 qf-local
    refuses "a failed installation is reported" setup yes install anna "$public"
    check "it was removed again" names "Everything was removed again"
    snapshot >/tmp/now 2>/dev/null
    check "nothing is left of it" diff "$before" /tmp/now

    # The preview promised a protection that the service does not get.
    printf '#!/bin/sh\nexec /var/tmp/qf-local\n' >qf-local
    refuses "a missing protection is no success" setup yes install anna "$public"
    check "the reason is named" names "promised protection is missing"
    check "it was removed again" names "Everything was removed again"
    mv /var/tmp/qf-local qf-local
    mv /dev/tpmrm0 /dev/away
    refuses "without a security chip it needs a decision" setup yes install anna "$public"
    check "the way is named" names "--without-chip"
    mv /dev/away /dev/tpmrm0

    check "one command installs" setup yes install anna "$public"
    refuses "installing twice is refused" setup yes install anna "$public"
    check "all services are running" eventually all_services
    check "nobody else can sign in with their numbers" sh -c "! grep -q 21474 /etc/passwd"
    check "no network port was opened" sh -c "! ss -Hlntup | grep qf-"
    check "the administrator signs in without root rights" login
    check "the server notices a reset" server "a counter in the security chip"
    qf audit >/tmp/output 2>&1
    check "the audit names the installation and the administrator" names "root  install  account anna  done"
    ;;
cube)
    echo "== A web server as a Cube"
    digest=$(jq -r '.manifests[0].digest' images/web/index.json)
    jq -n --arg image "$digest" '{ version: 1, label: "L1", image: $image, command: null,
        memoryMib: 64, cpuPercent: 100, processes: 64,
        writable: [{ path: "/tmp", sizeMib: 32 }], stopTimeoutSeconds: 5 }' >web.json
    chmod -R a+rX "$home" .
    check "a key for images is created" qf image key "$home/images.pem"
    check "a role is activated" qf role activate image-trust
    check "another one as well" qf role activate operation
    refuses "without a trusted key nothing starts" \
        qf cube start web --manifest "$PWD/web.json" --images "$PWD/images/web"
    check "the key is trusted" qf image trust "$home/images.pub.pem"
    chown -R admin images
    check "the image is signed" qf image sign "$PWD/images/web" --key "$home/images.pem" \
        --source "docker.io, test image" --offline
    check "the Cube starts" qf cube start web --manifest "$PWD/web.json" --images "$PWD/images/web"
    check "it is running" says web "State     running"
    pid=$(jq -r .phase.pid /var/lib/qubefabric-prototype/cubes/web/state.json)
    answers() { nsenter -t "$pid" -n curl -fsS -o /dev/null http://127.0.0.1:8080/; }
    check "it answers" eventually answers
    limit() { [ "$(cat /sys/fs/cgroup/qubefabric-prototype/web-1/memory.max)" = 67108864 ]; }
    check "its memory is limited" limit
    systemctl daemon-reload
    check "the limit survives a change of other services" limit

    echo "== The services fail"
    pkill -KILL -x qf-audit
    check "a service that ends is started again" eventually all_services
    pkill -KILL -x qf-host
    check "all of them are started again" eventually all_services
    check "the Cube has not noticed" answers
    check "the administrator signs in again" login
    qf cube status web >/tmp/output 2>&1
    check "the Cube is still watched" missing nobody
    qf audit >/tmp/output 2>&1
    check "the audit has no gap" names "entries, complete"
    ;;
restarted)
    check "all services are running" eventually all_services
    check "the administrator signs in" login
    check "the Cube ended with the server" says web "the server was restarted"
    qf image trusted >/tmp/output 2>&1
    check "the trusted key is still known" missing "no key is trusted"
    check "a role is activated" qf role activate operation
    check "the Cube starts again" qf cube start web --manifest "$PWD/web.json" --images "$PWD/images/web"
    check "it is a new run" says web "Instance  web-2"

    echo "== Another Cube starts while a removal waits for its confirmation"
    mkfifo /var/tmp/answer
    ./qf-setup remove </var/tmp/answer >/var/tmp/removal 2>&1 &
    removal=$!
    exec 9>/var/tmp/answer
    check "the removal waits" eventually grep -q "Type yes" /var/tmp/removal
    check "another Cube starts" qf cube start late --manifest "$PWD/web.json" --images "$PWD/images/web"
    echo yes >&9
    exec 9>&-
    refuses "the removal is refused" wait "$removal"
    check "the new Cube is named" grep -q "late-1 has started since" /var/tmp/removal
    check "nothing was deleted" grep -q "Nothing was deleted" /var/tmp/removal
    rm /var/tmp/answer /var/tmp/removal
    check "the services are running again" eventually all_services
    check "the administrator signs in" login
    check "the first Cube continues" says web "State     running"
    check "the new Cube continues" says late "State     running"
    check "a role is activated" qf role activate operation
    check "the new Cube stops" qf cube stop late
    ;;
reset)
    echo "== An older state is brought back"
    cp -p "$state" /root/backup.json
    qf role activate image-trust >/dev/null
    name=$(qf image trusted)
    check "a key is no longer trusted" qf image distrust "$name"
    systemctl stop qubefabric-prototype
    check "the Cube continues without the services" sh -c "pgrep -f '[q]f-runtime supervise web'"
    cp -p /root/backup.json "$state"
    systemctl start qubefabric-prototype
    refuses "nobody gets in with the older state" login
    check "the reason is named" names "not the last confirmed one"
    refuses "without a confirmation nothing changes" setup no start-over anna "$home/anna.pub.pem"
    check "root starts over" setup yes start-over anna "$home/anna.pub.pem"
    check "the administrator signs in" login
    qf image trusted >/tmp/output 2>&1
    check "the old key does not come back" names "no key is trusted"
    check "the reset is still noticed" server "a counter in the security chip"
    rm /root/backup.json
    ;;
remove)
    echo "== Removal"
    refuses "nothing happens without a confirmation" setup no remove
    check "the preview names the running Cube" names "Cubes     web-"
    check "it is still running" says web "State     running"
    # A foreign file next to the programs belongs to somebody else.
    echo "not ours" >/opt/qubefabric-prototype/file
    check "one command removes everything" sh -c "echo yes | /usr/local/sbin/qf-setup remove"
    check "no process is left" sh -c "! pgrep qf- && ! pgrep nginx"
    check "no resource group is left" sh -c "! ls -d /sys/fs/cgroup/qubefabric*"
    check "nothing is left in the memory of the server" sh -c "! ls -d /run/qubefabric*"
    check "a foreign file stays" grep -qx "not ours" /opt/qubefabric-prototype/file
    rm -r /opt/qubefabric-prototype
    snapshot >/tmp/now 2>/dev/null
    check "the disk is as it was before" diff "$before" /tmp/now
    check "the place in the security chip is free" python3 chip.py
    refuses "removing twice is refused" setup yes remove
    ;;
removed)
    echo "== After another restart"
    snapshot >/tmp/now 2>/dev/null
    check "the disk is as it was before" diff "$before" /tmp/now
    check "nothing of Qubefabric is running" sh -c "! pgrep qf-"
    ;;
esac
exit "$failed"
