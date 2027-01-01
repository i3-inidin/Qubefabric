# Helpers for the tests of real Cubes. Included by run.sh.
# shellcheck shell=sh disable=SC2154

person() { # person <command...>: qf as an ordinary user without root rights
    runuser -u tester -- env XDG_RUNTIME_DIR="$work/session" "$bin/qf" "$@"
}
qf() { # confirms every question and gives the passphrase if it is asked for
    printf 'yes\n%s\n' "$passphrase" | person "$@"
}
login() { printf '%s\n' "$passphrase" | person login admin --key "$work/session/admin.key"; }
serve() { # starts the service and waits until it listens
    "$bin/qf-host" 2>>"$work/api.log" &
    service=$!
    eventually test -S /run/qubefabric-prototype/api.sock
    eventually grep -q "qf-api: ready" "$work/api.log"
}
pass() { echo "  ok    $1"; }
fail() { echo "  FAIL  $1"; failed=1; }
check() { # check <text> <command...>
    text=$1
    shift
    "$@" >"$work/output" 2>&1
    have=$?
    # Only now, so that a check can look at the output of the one before it.
    mv "$work/output" "$work/check"
    if [ "$have" = 0 ]; then pass "$text"; else
        fail "$text"
        tail -n 5 "$work/check" | sed 's/^/        /'
    fi
}
refuses() { # refuses <text> <expected exit code> <command...>
    text=$1
    want=$2
    shift 2
    "$@" >"$work/check" 2>&1
    have=$?
    cp "$work/check" "$work/answer"
    if [ "$have" = "$want" ]; then pass "$text"; else
        fail "$text (exit code $have, expected $want)"
        sed 's/^/        /' "$work/check"
    fi
}
digest() { jq -r '.manifests[0].digest' "$images/$1/index.json"; }
manifest() { # manifest <image> <command as JSON or null>
    jq -n --arg image "$(digest "$1")" --argjson command "$2" '{
        version: 1, label: "L1", image: $image, command: $command,
        memoryMib: 64, cpuPercent: 100, processes: 64,
        writable: [{ path: "/tmp", sizeMib: 32 }], stopTimeoutSeconds: 5, restart: false
    }' >"$work/$1.json"
}
gvisor() { # installs it, with the programs that belong to it
    cp -r "$images/kernel/usr/." /usr/
}
internal() { # internal <name>: the manifest with this name asks for the label L2
    jq '.label = "L2"' "$work/$1.json" >"$work/$1.new" && mv "$work/$1.new" "$work/$1.json"
}
start() { qf cube start "$1" --manifest "$work/$2.json" --images "$images/$2"; }
shell() { # shell <name> <script>: runs a script as a Cube
    manifest box "$(jq -n --arg script "$2" '["/bin/sh", "-c", $script]')"
    start "$1" box
}
pid() { jq -r '.phase.pid' "$data/$1/state.json"; }
says() { qf cube status "$1" 2>&1 | grep -q -- "$2"; }
eventually() { # eventually <command...>: gives it up to ten seconds
    for _ in $(seq 100); do
        "$@" && return 0
        sleep 0.1
    done
    return 1
}
patiently() { # the same for half a minute
    eventually "$@" || eventually "$@" || eventually "$@"
}
only_loopback() { # only_loopback <pid>: no other network device exists
    [ "$(nsenter -t "$1" -n ip -o link | cut -d: -f2 | tr -d ' ')" = lo ]
}
identity() { qf cube status web | sed -n 's/^Identity  //p'; }
accept() { # accept <image> <key> [--offline]
    echo yes | "$bin/qf" image sign "$images/$1" --key "$2" --source "docker.io, test image $1" $3
}
no_stray_key() { # only the issuer and the local authority store a private key
    # Libraries inside the image contain the words as well, but no key.
    grep -rl 'PRIVATE KEY' /var/lib/qubefabric-prototype /run/qubefabric-prototype |
        grep -v "^$data/web/bundle/root/" >"$work/keys"
    cat "$work/keys"
    [ "$(sort "$work/keys" | tr '\n' ' ')" = "/var/lib/qubefabric-prototype/issuer/key.pem /var/lib/qubefabric-prototype/local/state.json " ] &&
        ! grep -rlx -- '-----BEGIN PRIVATE KEY-----' "$data"
}
nothing_left() { # nothing_left <name>
    ! ls -d "$groups/$1"-* 2>/dev/null && ! ls -d "$data/$1/bundle" 2>/dev/null
}
echoing() { # echoing <name> <port>: a program in this Cube that answers every parcel.
    # Only with `&` behind it.
    exec nsenter -t "$(pid "$1")" -n python3 -c '
import socket, sys
with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as server:
    server.bind(("198.19.0.1", int(sys.argv[1])))
    while True:
        parcel, sender = server.recvfrom(65535)
        server.sendto(sender[0].encode() + b" " + parcel, sender)' "$2"
}
