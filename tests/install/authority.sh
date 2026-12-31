# Plays an authority for certificates in front of the machine: Pebble, the program with
# which Let's Encrypt tests. The machine sees this computer as 10.0.2.2. Included by vm.sh.
# shellcheck shell=sh disable=SC2154

begin_authority() {
    curl -fsSL --proto '=https' --retry 3 -o "$work/pebble.tar.gz" \
        https://github.com/letsencrypt/pebble/releases/download/v2.8.0/pebble-linux-amd64.tar.gz
    echo "34595d915bbc2fc827affb3f58593034824df57e95353b031c8d5185724485ce  $work/pebble.tar.gz" |
        sha256sum --check --quiet || return 1
    tar -xzf "$work/pebble.tar.gz" -C "$work" --strip-components 3 pebble-linux-amd64/linux/amd64/pebble
    chmod 755 "$work/pebble"
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/CN=authority" \
        -addext "subjectAltName=IP:10.0.2.2" -days 2 \
        -keyout "$work/pebble.key" -out "$work/pebble.pem" 2>/dev/null
    # It looks for the proof at port 5080 of this computer, which is port 80 of the machine.
    cat >"$work/pebble.json" <<END
{ "pebble": {
    "listenAddress": "127.0.0.1:14000", "managementListenAddress": "127.0.0.1:15000",
    "certificate": "$work/pebble.pem", "privateKey": "$work/pebble.key",
    "httpPort": 5080, "tlsPort": 5443,
    "profiles": { "default": { "description": "usual", "validityPeriod": 7776000 } }
} }
END
    PEBBLE_VA_NOSLEEP=1 "$work/pebble" -config "$work/pebble.json" >"$work/pebble.log" 2>&1 &
    echo $! >"$work/pebble.pid"
    curl -sk --retry 20 --retry-delay 1 --retry-all-errors -o "$work/root.pem" \
        https://127.0.0.1:15000/roots/0 || {
        cat "$work/pebble.log"
        return 1
    }
    # The browser of the person trusts it as others trust Let's Encrypt.
    mkdir -p "$work/home/.pki/nssdb"
    certutil -d "sql:$work/home/.pki/nssdb" -N --empty-password &&
        certutil -d "sql:$work/home/.pki/nssdb" -A -t C,, -n authority -i "$work/root.pem"
}
