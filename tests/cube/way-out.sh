# Creates the network qf-test, in which all ports are free. Its programs reach the
# internet through this computer. Included by run.sh.
# shellcheck shell=sh

set -e
ip netns add qf-test
ip link add qf-out type veth peer name qf-in netns qf-test
ip address add 10.77.0.1/30 dev qf-out
ip link set qf-out up
ip -n qf-test address add 10.77.0.2/30 dev qf-in
ip -n qf-test link set qf-in up
ip -n qf-test route add default via 10.77.0.1
echo 1 >/proc/sys/net/ipv4/ip_forward
nft add table ip qf-test
nft 'add chain ip qf-test out { type nat hook postrouting priority 100; }'
nft add rule ip qf-test out ip saddr 10.77.0.0/30 masquerade
# Docker refuses everything that it does not know.
for way in -i -o; do
    iptables -I FORWARD "$way" qf-out -j ACCEPT 2>/dev/null || true
done
# The usual server for names only answers inside the first network.
if [ -s /run/systemd/resolve/resolv.conf ]; then
    mount --bind /run/systemd/resolve/resolv.conf "$(readlink -f /etc/resolv.conf)"
fi
set +e
