#!/bin/sh
# A person finds Qubefabric, runs install.sh on a fresh small server and uses the
# browser. Usage: vm.sh <branch> <root or admin>
# Root opens the web interface to the internet at once, on a server with ufw. The other
# one begins with a tunnel and opens it later, on a server with rules for nftables.
# Needs KVM, QEMU, cloud-localds, expect, certutil, Node.js and Chrome, and that the name
# qubefabric.example.test leads to this computer.
set -u
here=$(cd "$(dirname "$0")" && pwd)
branch=$1
failed=0
. "$here/../machine.sh"
. "$here/authority.sh"
name=qubefabric.example.test

check() { # check <text> <command...>
    text=$1
    shift
    if "$@" >"$work/check" 2>&1; then echo "  ok    $text"; else
        echo "  FAIL  $text"
        sed 's/^/        /' "$work/check" | tail -n 20
        failed=1
    fi
}
# Without the text that is replaced again and again on the same line.
seen() { sed 's/\r*$//' "$work/seen" | tr '\r' '\n' | sed 's/\x1b\[[0-9;]*[mK]//g' | grep -av '^  \.\.\. ' | cat -s; }
shown() { seen | grep -aq -- "$1"; }
person() { # person <choice>: runs the script at a real terminal
    expect "$here/person.exp" "$1" ssh -tt -i "$work/key" -p 2222 -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR "$person@127.0.0.1" \
        "QF_BRANCH=$branch QF_AUTHORITY=https://10.0.2.2:14000/dir \
        QF_AUTHORITY_CERTIFICATE=authority.pem sh install.sh" >"$work/seen" 2>&1
}
tell() { seen | sed 's/^/        | /'; }

as_root() { if [ "$person" = root ]; then vm "$1"; else vm "sudo sh -c '$1'"; fi; }
# with_browser <choice> <beginning of the invitation> <all or passkey>
with_browser() {
    person "$1" &
    script=$!
    invitation=''
    for _ in $(seq 1500); do
        invitation=$(seen | grep -ao "$2/#invite=[0-9a-f]*" | head -n 1)
        [ -z "$invitation" ] || break
        # It leads somewhere else, so nobody will come.
        ! shown '#invite=' || break
        kill -0 "$script" 2>/dev/null || break
        sleep 1
    done
    if [ -n "$invitation" ]; then
        HOME=$work/home node "$here/browser.mjs" "$invitation" "${PICTURES:-$work}" "$3" || failed=1
    else
        kill "$script" 2>/dev/null
    fi
    wait "$script"
}
opened() { curl -fsS --cacert "$work/root.pem" -o /dev/null "https://$name:7443/"; }

# Root has two further disks. The other one has none, as on a small rented server.
further=''
[ "$2" != root ] || further="12G 12G"
begin_machine "$2" 2048 12G ,hostfwd=tcp:127.0.0.1:5080-:80,hostfwd=tcp:127.0.0.1:7443-:7443 || exit 1
check "the authority is there" begin_authority
[ "$failed" = 0 ] || exit 1
vm 'cat >install.sh' <"$here/../../install.sh"
vm 'cat >authority.pem' <"$work/pebble.pem"
as_root "echo 10.0.2.15 $name >>/etc/hosts"

if [ "$2" = root ]; then
    # Somebody has set up a firewall already. Without a name, the folder is the usual one.
    check "a firewall is there" vm "apt-get update -q && apt-get install -y -q ufw &&
        ufw allow 22/tcp && ufw --force enable"
    vm 'cat >second-disk' <<'END'
set -e
apt-get install -y -q fdisk
printf 'label: gpt\nsize=1G\n' | sfdisk /dev/vdd
udevadm settle
mkfs.ext4 -q /dev/vdd1
mkdir /srv/present
mount /dev/vdd1 /srv/present
echo /dev/vdd1 /srv/present ext4 defaults 0 2 >>/etc/fstab
echo "still here" >/srv/present/note
END
    check "a part of the second disk is in use" vm "sh second-disk"
    FOLDER='' ADDRESS=$name
    place=https://$name:7443
else
    vm 'cat >rules' <<END
flush ruleset
table inet filter {
    chain input {
        type filter hook input priority filter; policy drop;
        ct state established,related accept
        iif lo accept
        tcp dport 22 accept
    }
}
END
    check "a firewall is there" as_root "apt-get update -q && apt-get install -y -q nftables &&
        cp rules /etc/nftables.conf && systemctl enable --now nftables && nft list ruleset | grep drop"
    # Somebody without root rights names a folder that is there already.
    FOLDER=/srv ADDRESS=none
    place=http://localhost:7480
    tunnel web 7480
fi
export FOLDER ADDRESS

echo "== The first installation, by $2"
with_browser none "$place" all
check "the script has come to its end" test "$?" = 0
tell
check "it says that everything is ready" shown "Qubefabric is ready"
check "it noticed the passkey" shown "the passkey laptop works"
if [ "$2" = root ]; then
    check "it names the address" shown "Open it      $place"
    check "others reach it there" opened
    check "nothing speaks about a tunnel" sh -c "! grep -q 'ssh -L' '$work/seen'"
else
    check "it names the way to the server" shown "ssh -L 7480:localhost:7480 $person@"
    check "nobody else reaches it" sh -c "! curl -sk -m 5 https://$name:7443/"
fi
partitions_open() { vm "for one in cubes machines backups logs; do mountpoint /mnt/qubefabric/\$one || exit 1; done"; }
if [ "$2" = root ]; then
    check "it offers the empty disk" shown "Use the whole disk /dev/vdc, 12 GiB"
    check "and only the free part of the other one" shown "Use the free part of /dev/vdd, 10 GiB"
    check "the partitions are there" partitions_open
    check "each one lies on two disks" vm "test \$(lvs --noheadings -o segtype qubefabric | grep -c raid1) = 4"
    check "the logs are on theirs" vm "find /mnt/qubefabric/logs/logs -type f | grep -q ."
    check "what was on the disk before is still there" vm "grep -q 'still here' /srv/present/note"
else
    check "it says that no room is free" shown "All disks are in use completely"
    check "so there are no partitions" vm "! ls -d /mnt/qubefabric 2>/dev/null"
fi
check "nothing went wrong on the way" sh -c "! grep -q FAIL '$work/seen'"
check "the passphrase was never shown" sh -c "! grep -q 'a passphrase for tests' '$work/seen'"
check "nor is it in the log, and no invitation" vm "! grep -rq 'a passphrase for tests\|#invite=' /srv/qubefabric/install.log"
check "nobody else can look into the folder" test "$(vm stat -c %a /srv/qubefabric)" = 700
check "nothing lies in the home directory" vm "! ls -d qubefabric .cargo .rustup 2>/dev/null"
check "no session is left" vm "! ls -d /dev/shm/qubefabric* 2>/dev/null"
FOLDER=''

echo "== Called again: update"
if [ "$2" = root ]; then
    person 1
    ended=$?
else
    # It offers to open the web interface to the internet.
    ADDRESS=$name
    with_browser 1 "https://$name:7443" passkey
    ended=$?
    tell
    check "it noticed the new passkey" shown "the passkey laptop-2 works"
fi
check "the script has come to its end" test "$ended" = 0
check "there is nothing newer" shown "is installed already"
check "others reach it" opened

echo "== Called again: another browser"
with_browser 2 "https://$name:7443" passkey
check "it noticed the passkey" shown "the passkey laptop-[23] works"
[ "$failed" = 0 ] || vm 'qf server; tail -n 60 /srv/qubefabric/install.log' | sed 's/^/        | /'

if [ "$2" = admin ]; then
    . "$here/renew.sh"
fi

echo "== Called again: remove"
person 4
check "the script has come to its end" test "$?" = 0
seen | tail -n 25 | sed 's/^/        | /'
vm 'ls -d /opt/qubefabric* /var/lib/qubefabric* /run/qubefabric* /usr/local/bin/qf \
    /usr/local/sbin/qf-setup /etc/systemd/system/qubefabric* 2>/dev/null' >"$work/left"
check "nothing is left" sh -c "! grep . '$work/left'"
check "nothing is mounted any more" vm "! grep qubefabric /proc/self/mountinfo"
check "the key is still there" vm test -s /srv/qubefabric/admin.key

[ "$2" != root ] || check "the partitions keep the logs" vm \
    "mount /dev/qubefabric/p-logs /mnt && find /mnt/logs -type f | grep -q . && umount /mnt"

check "the firewall is as before" as_root \
    '! { ufw status; nft list ruleset; cat /etc/nftables.conf; } 2>/dev/null | grep -i "7443\|\"qubefabric"'

echo "== Installed anew, and interrupted before the browser"
person stop
check "the earlier key is used" shown "Your key from an earlier attempt"
check "it says how to go on" shown "Interrupted"
check "no session is left" vm "! ls -d /dev/shm/qubefabric* 2>/dev/null"
if [ "$2" = root ]; then
    check "the earlier partitions are found" shown "partitions of an earlier installation are used again"
    check "and used" partitions_open
fi
check "both Cubes run" vm "pgrep -f '[n]ginx: master' && pgrep -f '[g]rep title'"
seen | tail -n 25 | sed 's/^/        | /'
[ "$failed" = 0 ] && echo "the installation works"
exit "$failed"
