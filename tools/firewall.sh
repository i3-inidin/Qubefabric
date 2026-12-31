# Lets browsers through the firewall of this server, whichever it is, and undoes that.
# Included by install.sh. What was added is noted in the file "firewall" of the folder.
# A firewall that is not there is not installed.
# shellcheck shell=sh disable=SC2034,SC2154

ports="80 443 7443"

has() { command -v "$1" >/dev/null; }
added() { grep -qxs "$1" "$base/firewall" || echo "$1" >>"$base/firewall"; }
# Rules of our own carry this name, so nobody else's is ever removed.
own_rule() { # own_rule <iptables or ip6tables> <-C, -I or -D>
    as_root "$1" "$2" INPUT -p tcp -m multiport --dports "$(echo "$ports" | tr ' ' ,)" \
        -m comment --comment qubefabric -j ACCEPT
}
nft_chains() { # all chains that can refuse what comes in: family, table and name
    as_root nft list ruleset | awk '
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
    if has ufw && as_root env LC_ALL=C ufw status | grep -q '^Status: active'; then
        for port in $ports; do
            as_root env LC_ALL=C ufw status | grep -Eq "^$port(/tcp)? +ALLOW +Anywhere" && continue
            as_root ufw allow "$port/tcp" comment Qubefabric || return 1
            added "ufw $port"
        done
        return
    fi
    if has firewall-cmd && as_root firewall-cmd --quiet --state; then
        for port in $ports; do
            as_root firewall-cmd --quiet --query-port "$port/tcp" && continue
            as_root firewall-cmd --add-port "$port/tcp" &&
                as_root firewall-cmd --permanent --add-port "$port/tcp" || return 1
            added "firewalld $port"
        done
        return
    fi
    open_iptables && open_nft
}
open_iptables() {
    for tool in iptables ip6tables; do
        has "$tool" || continue
        as_root "$tool" -S INPUT | grep -Eq '^-P INPUT DROP|-j (DROP|REJECT)' || continue
        own_rule "$tool" -C 2>/dev/null && continue
        own_rule "$tool" -I || return 1
        added "$tool"
        if has netfilter-persistent; then
            as_root netfilter-persistent save
        else
            firewall="Nothing here keeps rules of iptables. After a restart, open ports $ports again."
        fi
    done
}
open_nft() {
    has nft || return 0
    lines=$(nft_chains | while read -r family table chain; do
        echo "insert rule $family $table $chain tcp dport { 80, 443, 7443 } accept comment \"qubefabric\""
    done)
    [ -n "$lines" ] || return 0
    as_root nft list ruleset | grep -q 'comment "qubefabric"' && return
    printf '%s\n' "$lines" | as_root nft -f - || return 1
    added nft
    # The same for the next start of the server.
    conf=/etc/nftables.conf
    if [ "$(systemctl is-enabled nftables 2>/dev/null)" != enabled ] || [ ! -e "$conf" ]; then
        firewall="The rules of nftables come from somewhere else. After a restart, open ports $ports again."
        return
    fi
    as_root cp -p "$conf" "$conf.before-qubefabric"
    printf '%s\n' "$lines" | as_root tee -a "$conf"
    as_root nft -c -f "$conf" && return
    as_root cp -p "$conf.before-qubefabric" "$conf"
    firewall="$conf could not be extended. After a restart, open ports $ports again."
}

close_firewall() {
    while read -r kind port; do
        case $kind in
        ufw) as_root ufw delete allow "$port/tcp" ;;
        firewalld)
            as_root firewall-cmd --remove-port "$port/tcp"
            as_root firewall-cmd --permanent --remove-port "$port/tcp"
            ;;
        iptables | ip6tables)
            own_rule "$kind" -D
            ! has netfilter-persistent || as_root netfilter-persistent save
            ;;
        nft)
            as_root nft -a list ruleset | awk '
                $1 == "table" { family = $2; table = $3 }
                $1 == "chain" { chain = $2 }
                /comment "qubefabric"/ { print "delete rule", family, table, chain, "handle", $NF }' |
                as_root nft -f -
            as_root sed -i '/^insert rule .* comment "qubefabric"$/d' /etc/nftables.conf
            as_root rm -f /etc/nftables.conf.before-qubefabric
            ;;
        esac </dev/null
    done <"$base/firewall"
    rm "$base/firewall"
}
