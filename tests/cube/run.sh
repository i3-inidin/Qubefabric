#!/bin/sh
# Runs real containers as Cubes and checks what happens on the server.
#
# Usage: run.sh <folder with the built programs> <folder with test images> [<part>]
# A part is one of: cubes, connections, volumes, internet, updates,
# additions, care, isolation, alerts, storage, web, machine.
# Without it, all of them but storage run in a row.
# Needs root rights and changes the computer. Only for throwaway machines.
set -u
if [ "${QF_THROWAWAY_MACHINE:-}" != yes ]; then
    echo "set QF_THROWAWAY_MACHINE=yes to confirm that this machine is disposable"
    exit 1
fi
# Other programs of a test machine may use the ports for websites. A network of its
# own keeps them apart. This part plays the internet itself and needs no other one.
if [ "${3:-}" = internet ] && [ "${QF_OWN_NETWORK:-}" != yes ]; then
    exec unshare --net env QF_OWN_NETWORK=yes sh "$0" "$@"
fi
# The web interface publishes a website as well, but also fetches an image.
if [ "${3:-}" = web ] && [ "${QF_OWN_NETWORK:-}" != yes ]; then
    . "$(dirname "$0")/way-out.sh"
    exec nsenter --net=/run/netns/qf-test env QF_OWN_NETWORK=yes sh "$0" "$@"
fi
[ "${QF_OWN_NETWORK:-}" != yes ] || ip link set lo up
here=$(cd "$(dirname "$0")" && pwd)
data=/var/lib/qubefabric-prototype/cubes
audit=/var/lib/qubefabric-prototype/audit
groups=/sys/fs/cgroup/qubefabric-prototype
work=$(mktemp -d)
bin=$work/bin
part=${3:-all}
passphrase="a passphrase for tests"
failed=0

# The person who works here is an ordinary user. They must reach the programs
# and images, but nothing else needs to be open for them.
chmod 755 "$work"
mkdir "$bin"
for name in qf qf-api qf-audit qf-certificates qf-endpoint qf-gateway qf-host qf-images qf-issuer qf-keys qf-local qf-runtime qf-setup qf-sign-image qf-web; do
    cp "$1/$name" "$bin"
done
cp -r "$2" "$work/images"
images=$work/images
useradd --system --shell /bin/sh tester
install -d -m 700 -o tester "$work/session"

. "$here/lib.sh"
. "$here/permission.sh"
. "$here/trust.sh"
if [ "$part" = cubes ] || [ "$part" = all ]; then
    . "$here/cubes.sh"
    . "$here/changes.sh"
    . "$here/audit.sh"
    . "$here/restart.sh"
    . "$here/logs.sh"
fi
if [ "$part" = connections ] || [ "$part" = all ]; then
    . "$here/connections.sh"
fi
if [ "$part" = volumes ] || [ "$part" = all ]; then
    . "$here/volumes.sh"
fi
if [ "$part" = internet ] || [ "$part" = all ]; then
    # Goes on with websites.
    . "$here/internet.sh"
fi
if [ "$part" = updates ] || [ "$part" = all ]; then
    . "$here/given.sh"
    . "$here/library.sh"
    . "$here/updates.sh"
fi
if [ "$part" = additions ] || [ "$part" = all ]; then
    . "$here/additions.sh"
    . "$here/incidents.sh"
fi
if [ "$part" = care ] || [ "$part" = all ]; then
    . "$here/care.sh"
fi
if [ "$part" = isolation ] || [ "$part" = all ]; then
    . "$here/isolation.sh"
fi
if [ "$part" = alerts ] || [ "$part" = all ]; then
    . "$here/alerts.sh"
    . "$here/guard.sh"
fi
if [ "$part" = storage ]; then
    # Needs disks of its own, and changes where everything goes.
    . "$here/storage.sh"
fi
if [ "$part" = machine ] || [ "$part" = all ]; then
    . "$here/machine.sh"
fi
if [ "$part" = web ] || [ "$part" = all ]; then
    . "$here/web.sh"
fi

check "no process of a Cube is left on the server" sh -c \
    "! pgrep -f '[q]f-runtime supervise' && [ -z \"\$(runc --root /run/qubefabric-prototype/runc list -q)\" ]"
kill "$service"
if [ "$failed" != 0 ]; then
    cat "$work/api.log"
else
    echo "all Cube tests passed"
fi
exit "$failed"
