#!/bin/sh
# A fresh Debian 13 without a security chip, on which walk.sh follows the guide.
# Usage: vm.sh <branch>
# Needs KVM, QEMU and cloud-localds. Changes nothing outside the machine.
set -u
here=$(cd "$(dirname "$0")" && pwd)
branch=$1
failed=0
. "$here/../machine.sh"
part() {
    echo "== $1"
    vm "sh guide/walk.sh $*" || failed=1
}
visit() { # visit <text> <words> <curl arguments...>: a visitor from outside
    text=$1
    words=$2
    shift 2
    for _ in $(seq 30); do
        curl -s -m 5 "$@" | grep -q "$words" && echo "  ok    $text" && return
        sleep 1
    done
    echo "  FAIL  $text"
    curl -sv -m 5 "$@" 2>&1 | tail -n 15
    failed=1
}

begin_machine admin 4096 20G \
    ",hostfwd=tcp:127.0.0.1:18080-:8080,hostfwd=tcp:127.0.0.1:18443-:443" || exit 1
tar -C "$here/.." -c guide | vm 'tar -x'

part build "$branch"
part install
part cube
visit "the page is there from outside" "Welcome to nginx" http://127.0.0.1:18080/
# The way without opening a firewall: through a tunnel.
tunnel page 8080
visit "the page is there through a tunnel" "Welcome to nginx" http://localhost:8080/
kill "$(cat "$work/page.pid")"
part guest
part site
visit "the website is there from outside" "Welcome to nginx" -k \
    --resolve www.example.org:18443:127.0.0.1 https://www.example.org:18443/
tunnel web 7480
visit "the web interface is there through a tunnel" "Qubefabric" http://localhost:7480/
echo "== The server restarts"
begin=$(date +%s)
before=$(vm cat /proc/sys/kernel/random/boot_id)
vm sudo systemctl reboot
for _ in $(seq 120); do
    now=$(vm cat /proc/sys/kernel/random/boot_id) && [ -n "$now" ] && [ "$now" != "$before" ] && break
    sleep 1
done
took=$(($(date +%s) - begin))
echo "  the restart took $took seconds"
[ "$took" -lt 60 ] || failed=1
part after
visit "the website is there again" "Welcome to nginx" -k \
    --resolve www.example.org:18443:127.0.0.1 https://www.example.org:18443/
part remove
[ "$failed" = 0 ] && echo "the guide works"
exit "$failed"
