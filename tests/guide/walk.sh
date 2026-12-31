#!/bin/sh
# Follows docs/try-a-cube.md word by word, as an ordinary user on a fresh server.
# Usage: walk.sh <part>, called by vm.sh inside the machine.
set -u
failed=0
here=$(cd "$(dirname "$0")" && pwd)
answer() { expect "$here/answer.exp" "$@"; }
step() { # step <text> <command...>
    text=$1
    shift
    if "$@" >/tmp/output 2>&1; then echo "  ok    $text"; else
        echo "  FAIL  $text (exit code $?)"
        failed=1
    fi
    sed 's/^/        | /' /tmp/output | tail -n "${lines:-25}"
}
shows() { # shows <text> <command...>: waits up to 40 seconds for it
    text=$1
    shift
    for _ in $(seq 40); do
        "$@" 2>&1 | grep -q -- "$text" && return 0
        sleep 1
    done
    "$@"
    return 1
}
web_pid() { qf cube status web | tee /tmp/status | grep -ioE 'process +[0-9]+' | grep -oE '[0-9]+'; }

case $1 in
build)
    cd "$HOME" || exit 1
    stat -c 'home directory %a, %U' .
    lines=3
    step "packages" sh -c 'sudo apt-get update -q && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q \
        git rustup gcc libssl-dev pkg-config runc iproute2 nftables cryptsetup-bin e2fsprogs skopeo jq curl expect'
    step "clone" git clone -q --branch "$2" https://github.com/i3-inidin/Qubefabric.git
    cd Qubefabric || exit 1
    begin=$(date +%s)
    step "build" cargo build --workspace --release
    echo "  build took $(($(date +%s) - begin)) seconds, $(du -sh target | cut -f1) on disk"
    ;;
install)
    cd "$HOME/Qubefabric" || exit 1
    step "personal key" answer target/release/qf account key admin.key
    if answer sudo target/release/qf-setup install admin admin.pub.pem >/tmp/output 2>&1; then
        echo "  FAIL  installed without a chip and without a word"
        failed=1
    fi
    sed 's/^/        | /' /tmp/output
    step "installation" answer sudo target/release/qf-setup install admin admin.pub.pem --without-chip
    lines=5
    step "images" sh -c 'mkdir images && sh tests/cube/images.sh images'
    lines=25
    step "sign in" answer qf login admin --key admin.key
    step "server" qf server
    other() { sudo su - other -c "qf whoami" 2>&1; }
    step "another user" sudo useradd -m other
    step "after su, the remedy is named" shows "enable-linger $(id -u other)" other
    step "the remedy" sudo loginctl enable-linger "$(id -u other)"
    step "it helps" shows "you are not signed in" other
    ;;
cube)
    cd "$HOME/Qubefabric" || exit 1
    step "role" answer qf role activate image-trust
    step "role" answer qf role activate operation
    step "who am I" qf whoami
    step "image key" answer qf image key operator.pem
    step "trust" answer qf image trust operator.pub.pem
    step "sign, with osv.dev" answer qf image sign images/web --key operator.pem --source docker.io/nginxinc/nginx-unprivileged
    # The manifests come from the guide itself.
    sed -n '/^digest=.*images\/web/,/^```/p' docs/try-a-cube.md | grep -v '^```' >/tmp/web.sh
    step "manifest" sh /tmp/web.sh
    step "start" answer qf cube start web --manifest web.json --images images/web
    step "status" qf cube status web
    step "the page answers inside" shows "Welcome to nginx" sudo nsenter -t "$(web_pid)" -n curl -s http://127.0.0.1:8080/
    step "log" qf cube log web
    step "role" answer qf role activate internet
    step "open a port" answer qf port open 8080 --to web:8080
    ;;
guest)
    cd "$HOME/Qubefabric" || exit 1
    step "close the port" answer qf port close 8080
    step "sign" answer qf image sign images/box --key operator.pem --source docker.io/library/busybox
    sed -n '/^digest=.*images\/box/,/^EOF/p' docs/try-a-cube.md >/tmp/guest.sh
    step "manifest" sh /tmp/guest.sh
    step "start" answer qf cube start guest --manifest guest.json --images images/box
    step "it gets no answer" shows "no answer" qf cube log guest
    step "role" answer qf role activate connections
    step "allow" answer qf connection allow --from guest --to web --port 8080
    step "it gets the page" shows "Welcome to nginx" qf cube log guest
    step "list" qf connection list
    step "stop" answer qf cube stop web
    step "start again" answer qf cube start web --manifest web.json --images images/web
    step "status" qf cube status web
    ;;
site)
    cd "$HOME/Qubefabric" || exit 1
    step "certificate" openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 30 \
        -subj /CN=www.example.org -addext subjectAltName=DNS:www.example.org -keyout www.key -out www.pem
    step "sign" answer qf image sign images/envoy --key operator.pem --source docker.io/envoyproxy/envoy
    jq --arg image "$(jq -r '.manifests[0].digest' images/envoy/index.json)" \
        '{version, label, image: $image, memoryMib: 256, cpuPercent: 200, processes: 64, stopTimeoutSeconds: 30}' \
        web.json >ingress.json
    step "start the entrance" answer qf cube start ingress --manifest ingress.json --images images/envoy
    step "publish" answer qf site add www.example.org --to web:8080 --certificate www.pem --key www.key
    step "list" qf site list
    step "role" answer qf role activate accounts
    step "invite a passkey" answer qf passkey add laptop
    ;;
after)
    cd "$HOME/Qubefabric" || exit 1
    step "sign in again" answer qf login admin --key admin.key
    step "server" qf server
    step "web runs" shows "running" qf cube status web
    step "guest runs" shows "running" qf cube status guest
    step "ingress runs" shows "running" qf cube status ingress
    step "audit" qf audit
    step "sign in to change something" answer qf role activate operation
    step "guest ends when asked" answer qf cube stop guest
    ;;
remove)
    cd "$HOME/Qubefabric" || exit 1
    step "remove" answer sudo qf-setup remove
    step "nothing is left" sh -c '! ls -d /opt/qubefabric* /var/lib/qubefabric* /usr/local/bin/qf 2>/dev/null'
    ;;
esac
exit "$failed"
