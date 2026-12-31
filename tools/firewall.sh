#!/bin/sh
# Lets browsers through the firewall of this server, whichever it is, and undoes that.
# install.sh calls it with root rights: firewall.sh <open or close> <file for notes>
# The file remembers what was added. A firewall that is not there is not installed.
set -u
notes=$2

ports="80 443 7443"

has() { command -v "$1" >/dev/null; }
added() { grep -qxs "$1" "$notes" || echo "$1" >>"$notes"; }
# Rules of our own carry this name, so nobody else's is ever removed.
own_rule() { # own_rule <iptables or ip6tables> <-C, -I or -D>
    "$1" "$2" INPUT -p tcp -m multiport --dports "$(echo "$ports" | tr ' ' ,)" \
        -m comment --comment qubefabric -j ACCEPT
}
nft_chains() { # all chains that can refuse what comes in: family, table and name
    nft list ruleset | awk '
        function done() { if (input && refuses && table !~ /qubefabric/) print family, table, chain }
        $1 == "table" { family = $2; table = $3 }
        $1 == "chain" { chain = $2; input = refuses = 0 }
        /hook input/ && /type filter/ { input = 1; if (/policy drop/) refuses = 1 }
        $1 != "type" && /(^|[ \t])(drop|reject)([ \t]|$)/ { refuses = 1 }
        $1 == "}" { if (chain) done(); chain = "" }' |
        # These belong to iptables, which is asked itself.
        grep -v '^ip6\{0,1\} filter INPUT$'
}

open_firewall() {
    if has ufw && LC_ALL=C ufw status | grep -q '^Status: active'; then
        for port in $ports; do
            LC_ALL=C ufw status | grep -Eq "^$port(/tcp)? +ALLOW +Anywhere" && continue
            ufw allow "$port/tcp" comment Qubefabric || return 1
            added "ufw $port"
        done
        return
    fi
    if has firewall-cmd && firewall-cmd --quiet --state; then
        for port in $ports; do
            firewall-cmd --quiet --query-port "$port/tcp" && continue
            firewall-cmd --add-port "$port/tcp" &&
                firewall-cmd --permanent --add-port "$port/tcp" || return 1
            added "firewalld $port"
        done
        return
    fi
    open_iptables && open_nft
}
open_iptables() {
    for tool in iptables ip6tables; do
        has "$tool" || continue
        "$tool" -S INPUT | grep -Eq '^-P INPUT DROP|-j (DROP|REJECT)' || continue
        own_rule "$tool" -C 2>/dev/null && continue
        own_rule "$tool" -I || return 1
        added "$tool"
        if has netfilter-persistent; then
            netfilter-persistent save
        else
            added "note Nothing here keeps rules of iptables. After a restart, open ports $ports again."
        fi
    done
}
open_nft() {
    has nft || return 0
    lines=$(nft_chains | while read -r family table chain; do
        echo "insert rule $family $table $chain tcp dport { 80, 443, 7443 } accept comment \"qubefabric\""
    done)
    [ -n "$lines" ] || return 0
    nft list ruleset | grep -q 'comment "qubefabric"' && return
    printf '%s\n' "$lines" | nft -f - || return 1
    added nft
    # The same for the next start of the server.
    conf=/etc/nftables.conf
    if [ "$(systemctl is-enabled nftables 2>/dev/null)" != enabled ] || [ ! -e "$conf" ]; then
        added "note The rules of nftables come from somewhere else. After a restart, open ports $ports again."
        return
    fi
    cp -p "$conf" "$conf.before-qubefabric"
    printf '%s\n' "$lines" | tee -a "$conf"
    nft -c -f "$conf" && return
    cp -p "$conf.before-qubefabric" "$conf"
    added "note $conf could not be extended. After a restart, open ports $ports again."
}

close_firewall() {
    while read -r kind port; do
        case $kind in
        ufw) ufw delete allow "$port/tcp" ;;
        firewalld)
            firewall-cmd --remove-port "$port/tcp"
            firewall-cmd --permanent --remove-port "$port/tcp"
            ;;
        iptables | ip6tables)
            own_rule "$kind" -D
            ! has netfilter-persistent || netfilter-persistent save
            ;;
        nft)
            nft -a list ruleset | awk '
                $1 == "table" { family = $2; table = $3 }
                $1 == "chain" { chain = $2 }
                /comment "qubefabric"/ { print "delete rule", family, table, chain, "handle", $NF }' |
                nft -f -
            sed -i '/^insert rule .* comment "qubefabric"$/d' /etc/nftables.conf
            rm -f /etc/nftables.conf.before-qubefabric
            ;;
        esac </dev/null
    done <"$notes"
    rm "$notes"
}

case $1 in
open) open_firewall ;;
close) close_firewall ;;
esac
