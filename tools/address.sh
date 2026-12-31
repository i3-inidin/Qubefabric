# Opens the web interface to the internet. Included by install.sh, which signs in
# before. The name is in $address. It is empty if there shall be none.
# shellcheck shell=sh disable=SC2154

# Without signing in: this file is there as long as the web interface is open.
has_address() { as_root test -e /run/qubefabric-prototype/web-certificate.json; }
web_state() { qf server 2>/dev/null | sed -n 's/^Web  *//p'; }
present_address() { address=$(web_state | sed -n 's|^https://\([^:]*\):7443 .*|\1|p'); }

fetch_certificate() {
    order role activate internet
    # An authority of your own, for example inside of a company.
    if [ -n "${QF_AUTHORITY:-}" ]; then
        order site authority "$QF_AUTHORITY" --certificate "$QF_AUTHORITY_CERTIFICATE" || return 1
    fi
    order address set "$address" || return 1
    attempts=0
    while [ "$attempts" -lt 90 ]; do
        now=$(web_state)
        case $now in
        *"certificate valid"*) break ;;
        *"being fetched"*) ;;
        *)
            echo "$now"
            return 1
            ;;
        esac
        attempts=$((attempts + 1))
        sleep 2
    done
    echo "$now"
    # Whether the page is there at all. Its certificate was checked before.
    curl -sk --retry 10 --retry-delay 1 --retry-all-errors --max-time 60 -o /dev/null \
        --connect-to "$address:7443:127.0.0.1:7443" "https://$address:7443/"
}
open_firewall() { as_root sh "$source/tools/firewall.sh" open "$base/firewall"; }
close_firewall() { as_root sh "$source/tools/firewall.sh" close "$base/firewall"; }
close_address() {
    if web_state | grep -q '^https'; then
        order role activate internet && order address clear || return 1
    fi
    [ ! -s "$base/firewall" ] || close_firewall
}
open_address() {
    while [ -n "$address" ]; do
        try "firewall of this server" open_firewall
        [ ! -e "$base/firewall" ] || sed -n 's/^note /        /p' "$base/firewall"
        try "certificate for $address" fetch_certificate && return
        say
        say "What the server says:"
        web_state | sed 's/^/    /' | fold -s -w 84
        say
        say "Mostly the reason is one of these:"
        say "  - Your provider has a firewall in front of the server. It is set in your customer"
        say "    area there. TCP ports 80, 443 and 7443 have to be let through"
        say "  - The name does not lead to this server"
        ! is_used 80 || say "  - Another program on this server uses port 80"
        say
        say "  1  Try it again"
        say "  2  Use another name, or none"
        say "  3  Go on without. The web interface is then reached through a tunnel"
        say
        ask "What shall happen?" 1
        case $reply in
        1) ;;
        2) ask_address ;;
        *) address='' ;;
        esac
    done
    try "web interface closed to the internet" close_address
}
