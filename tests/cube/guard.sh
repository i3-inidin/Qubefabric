# The firewall of the server. A second network on this computer plays the internet.
# Included by run.sh.
# shellcheck shell=sh disable=SC2154

echo "The firewall"
ip netns add beyond
ip link add qf-guard type veth peer name eth0 netns beyond
ip address add 203.0.113.9/24 dev qf-guard
ip link set qf-guard up
ip netns exec beyond ip address add 203.0.113.10/24 dev eth0
ip netns exec beyond ip link set eth0 up
servers=
for port in 8091 8092; do
    python3 -m http.server -b 203.0.113.9 -d "$images" "$port" >/dev/null 2>&1 &
    servers="$servers $!"
done
reaches_port() { ip netns exec beyond curl -s -m 3 -o /dev/null "http://203.0.113.9:$1/"; }
stays_out() { ! reaches_port "$1"; }
firewall_is() { qf server 2>&1 | grep -q -- "$1"; }
qf role activate operation >/dev/null
check "programs of the server can be reached" eventually reaches_port 8091
check "it is off at first" firewall_is "^Firewall  off"
refuses "nonsense is no port" 1 qf server firewall on --open everything
check "it is turned on" qf server firewall on --open 8092@203.0.113.0/28
check "the preview names the trial" grep -q "^Trial     for 2 minutes" "$work/check"
check "a program is not reached any more" stays_out 8091
check "the chosen port is" reaches_port 8092
check "it says that it is only tried" firewall_is "WARNING   the firewall is only tried"
check "the server itself goes on" curl -s -m 5 -o /dev/null http://203.0.113.9:8091/
nft delete table inet qubefabric_guard
check "nobody confirms it, and the one before is back" long firewall_is "^Firewall  off"
check "the program is reached again" eventually reaches_port 8091
qf server firewall on >/dev/null
check "this time somebody confirms it" qf server firewall keep
refuses "once is enough" 1 qf server firewall keep
check "both are out" sh -c "! ip netns exec beyond curl -s -m 3 http://203.0.113.9:8092/"
nft delete table inet qubefabric_guard
check "a table that got lost comes back" long stays_out 8091
check "it is turned off" qf server firewall off
check "everything is as before" reaches_port 8091

echo "Stricter settings"
before=$(cat /proc/sys/kernel/kptr_restrict)
check "the kernel becomes strict" qf server harden --ssh-passwords allowed --kernel strict
check "it is" test "$(cat /proc/sys/kernel/kptr_restrict)" = 2
check "also after a restart" grep -q "^kernel.kptr_restrict = 2" /etc/sysctl.d/90-qubefabric.conf
check "a Cube still starts" qf cube start strict --manifest "$work/box.json" --images "$images/box"
qf role activate forced-end >/dev/null
qf cube stop strict --force >/dev/null
check "the usual settings return" qf server harden --ssh-passwords allowed --kernel usual
check "they are as before" test "$(cat /proc/sys/kernel/kptr_restrict)" = "$before"
# shellcheck disable=SC2086
kill $servers
ip netns delete beyond
