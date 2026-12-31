# Certificates that the server fetches itself. Pebble, the program with which
# Let's Encrypt tests, plays the authority. Included by sites.sh.
# shellcheck shell=sh disable=SC2154

openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/CN=authority" \
    -addext "subjectAltName=IP:$shop" -keyout "$work/pebble.key" -out "$work/pebble.csr" 2>/dev/null
openssl x509 -req -in "$work/pebble.csr" -CA "$work/ca.pem" -CAkey "$work/ca.key" -days 2 \
    -copy_extensions copyall -out "$work/pebble.pem" 2>/dev/null
jq -n --arg at "$shop" --arg work "$work" '{ pebble: {
    listenAddress: "\($at):14000", managementListenAddress: "\($at):15000",
    certificate: "\($work)/pebble.pem", privateKey: "\($work)/pebble.key",
    httpPort: 80, tlsPort: 443, retryAfter: { authz: 1, order: 1 },
    profiles: { default: { description: "so short that it is renewed soon", validityPeriod: 90 } }
} }' >"$work/pebble.json"
outside env PEBBLE_VA_NOSLEEP=1 "$images/authority/pebble" -config "$work/pebble.json" \
    -dnsserver "$shop:53" >"$work/pebble.log" 2>&1 &
authority=$!
directory=https://$shop:14000/dir
answers() { outside curl -sf --cacert "$work/ca.pem" -o /dev/null "$directory"; }
root() { outside curl -sk "https://$shop:15000/roots/0" >"$work/root.pem"; }
gets_pages() { # gets_pages <name> <text>: with a certificate from that authority
    visit --cacert "$work/root.pem" --resolve "$1:443:$here_is" "https://$1/" | grep -q "$2"
}
long() { # long <command...>: gives it up to two minutes
    for _ in $(seq 12); do eventually "$@" && return 0; done
    return 1
}

echo "Certificates that the server fetches"
check "the authority is there" patiently answers
root
refuses "an address without encryption is refused" 1 qf site authority "http://$shop/dir"
check "it is chosen" qf site authority "$directory" --certificate "$work/ca.pem"
check "the preview names the one before" grep -q "^Before    https://acme-v02.api.letsencrypt.org/directory" "$work/check"
check "a website is published without a certificate" qf site add auto.example.org --to box:8000 --automatic
cp "$work/check" "$work/shown"
check "the preview names the authority" grep -q "$directory" "$work/shown"
check "and the public lists" grep -q "in public lists of certificates" "$work/shown"
check "it gets one" long gets_pages auto.example.org "another page"
[ "$failed" = 0 ] || tail -n 30 "$work/pebble.log"
check "it is listed as renewed" sites "auto.example.org -> box:8000  certificate valid for 0 more days, renewed in time"
check "nothing is shown to the authority any more" sh -c "! grep -q token /run/qubefabric-prototype/certificate-proofs.json"
check "no program for fetching is left" sh -c "! pgrep -x qf-certificates"
check "the other websites noticed nothing" serves www.example.org nginx
earlier=$(serial auto.example.org)
another_one() { now=$(serial auto.example.org) && [ -n "$now" ] && [ "$now" != "$earlier" ]; }
check "it is renewed by itself" long another_one
qf audit --last 50 >"$work/seen" 2>&1
check "the audit names it" grep -q "server  fetch-certificate" "$work/seen"
check "a person can give it another certificate" qf site certificate auto.example.org \
    --certificate "$work/blog.pem" --key "$work/blog.key"
given() { [ "$(serial auto.example.org)" = "$(of_file blog)" ]; }
check "that one is used" patiently given

echo "A name that leads elsewhere"
check "it is published" qf site add lost.example.org --to box:8000 --automatic
check "the reason is named" long sites "lost.example.org -> box:8000  NO CERTIFICATE YET: the authority could not see the website"
check "and when the next attempt follows" sites "The next attempt follows in 60 minutes"
qf server >"$work/seen" 2>&1
check "the server warns" grep -q "WARNING   lost.example.org" "$work/seen"
check "the other websites work" serves www.example.org nginx
check "it is removed" qf site remove lost.example.org
check "the first one as well" qf site remove auto.example.org

echo "The web interface on the internet"
panel=https://panel.example.org:7443
panel() { visit --cacert "$work/root.pem" --resolve "panel.example.org:7443:$here_is" "$@"; }
panel_is() { # panel_is <status> <curl arguments...>
    wanted=$1
    shift
    [ "$(panel -o /dev/null -w '%{http_code}' "$@")" = "$wanted" ]
}
open_panel() { panel_is "$1" -X POST -d '{}' -H "Content-Type: application/json" -H "Origin: $2" "$panel/api/open"; }
closed() { ! ss -Hltn 'sport = 7443' | grep -q .; }
refuses "an IP address is no name" 1 qf address set 203.0.113.1
check "it gets a name" qf address set panel.example.org
check "the preview shows the address" grep -q "$panel" "$work/check"
check "it opens with a certificate that the Cube ingress helped to get" long panel_is 200 "$panel/"
check "a page calls it by its own name" open_panel 200 "$panel"
check "another page gets nothing" open_panel 403 https://example.org
check "nor does the address of the tunnel" open_panel 403 http://localhost:7480
check "another name is refused" panel_is 421 -H "Host: example.org" "$panel/"
check "with a key exchange that withstands quantum computers" panel_is 200 --curves X25519MLKEM768 "$panel/"
old_panel() { panel --tls-max 1.2 -o /dev/null "$panel/"; }
refuses "older encryption is refused" 35 old_panel
check "without encryption browsers are sent on" test \
    "$(panel -o /dev/null -w '%{http_code} %{redirect_url}' "http://panel.example.org:7443/")" = "301 $panel/"
check "the tunnel still works" curl -sf -o /dev/null http://localhost:7480/
qf server >"$work/seen" 2>&1
check "the server names it" grep -q "^Web       $panel  certificate valid" "$work/seen"
qf role activate accounts >/dev/null
check "an invitation leads there" qf passkey add phone
check "with the whole address" grep -q "$panel/#invite=" "$work/check"
check "it is closed again" qf address clear
check "nobody listens any more" patiently closed
refuses "it cannot be closed twice" 1 qf address clear
check "the usual authority is chosen again" qf site authority default
kill "$authority"
