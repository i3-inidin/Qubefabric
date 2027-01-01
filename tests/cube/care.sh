# Weaknesses and newer versions of images in use, and strange behavior. Included by
# run.sh.
# shellcheck shell=sh disable=SC2154

cares() { qf cube care "$1" 2>&1 | grep -q -- "$2"; }
slowly() { # slowly <command...>: gives it two minutes
    for _ in $(seq 12); do eventually "$@" && return 0; done
    return 1
}
idle() { ! pgrep -f '[q]f-runtime care-work'; }
run_of() { says "$1" "Instance  $1-$2" && says "$1" "State     running"; }
with() { jq "$3" "$work/$2.json" >"$work/$1.json"; }
begin() { qf cube start "$1" --manifest "$work/$1.json" --images "$images/$2"; }

# This name leads to another image by now. The mirror does not count who asks.
echo yes | "$bin/qf" image sign "$images/box" --key "$work/operator.pem" \
    --source mirror.gcr.io/library/busybox:stable --offline >/dev/null
accept postgres "$work/operator.pem" --offline >/dev/null
for role in operation image-trust; do qf role activate "$role" >/dev/null; done
waits='["/bin/sh", "-c", "trap \"exit 0\" TERM; while :; do sleep 1; done"]'
manifest box "$waits"
with old box '.restart = true'
manifest postgres "$waits"
with data postgres '.restart = true'
begin old box >/dev/null
begin data postgres >/dev/null

echo "Looking for weaknesses and newer versions"
check "nothing is known yet" cares old "^Checked   not yet"
refuses "nonsense is no time" 1 qf image check --daily 25:00
check "another time is chosen" qf image check --daily 03:30
check "all images are checked" qf image check
check "the newer version is found" slowly cares old "^Newer     there is a newer version"
check "a system without packages is called that" cares old "weaknesses unknown: the image has no package list"
check "the other image has weaknesses" slowly cares data "^  NEW .* in .*solved in"
check "the work is done" slowly idle
check "nothing is cut off" says data "State     running"
refuses "nothing but the known reactions" 1 qf cube care data --weakness explode
check "somebody decides about it" qf cube care data --severity low --weakness limit
check "the preview says so" grep -q "^Weakness  if every weakness becomes known: .*no new connections" "$work/check"
check "the next check" qf image check
check "cuts it off" slowly says data "^Cut off   limited since .* by the check of its image: a weakness"
qf role activate incidents >/dev/null
check "it is released" qf cube release data
refuses "then all of them are known" 1 cares data "^  NEW"
check "the work is done" slowly idle
qf image check >/dev/null
check "the work is done" slowly idle
refuses "it is not cut off again" 1 says data "^Cut off"

echo "Installing the newer version"
check "somebody wants it" qf cube newest old
check "it runs" slowly run_of old 2
refuses "then there is no newer one" 1 qf cube newest old
check "it is another image" sh -c "! grep -q '$(digest box)' '$data/old/state.json'"
# The first seconds of the new version decide whether it stays.
installed() {
    qf audit --last 60 >"$work/seen" 2>&1
    grep -q "server  install-newest  cube old  done" "$work/seen"
}
check "the audit names the version" slowly installed
check "the work is done" slowly idle
check "and the reaction" grep -q "server  confine-cube  cube data  done" "$work/seen"
check "the way back stays" qf cube back old
check "it is the former version" slowly run_of old 3

echo "Strange behavior"
check "somebody decides about that" qf cube care data --behavior isolate
qf role activate commands >/dev/null
# A program from elsewhere. Everything a Cube can write to is closed for programs, so
# this one gets in from outside. It needs no libraries.
echo '#include <unistd.h>
int main(void) { return sleep(500); }' | gcc -static -x c -o /dev/shm/hidden -
hidden() { # hidden <name> <folder of its group> [<program>]: runs it in this Cube
    python3 -c '
import os, sys
program = os.open("/dev/shm/" + sys.argv[3], os.O_RDONLY)
open(sys.argv[2] + "/cgroup.procs", "w").write(str(os.getpid()))
os.chroot("/proc/" + sys.argv[1] + "/root")
os.chdir("/")
os.execve(program, ["hidden"], {})' "$(pid "$1")" "$groups/$2" "${3-hidden}"
}
hidden data data-1 &
check "a program from nowhere isolates it" patiently says data "^Cut off   isolated since .* by the watch over its behavior: it runs a program"
check "it is frozen" grep -q "^frozen 1" "$groups/data-1/cgroup.events"
check "it is named" cares data "^NOTICED   .*does not come from its image: /dev/shm/hidden"
check "somebody knows about it" qf cube known data
refuses "nobody hears of it any more" 1 cares data "^NOTICED"
check "it is released" qf cube release data
sleep 6
refuses "the same is no surprise again" 1 says data "^Cut off"
qf cube run old --seconds 50 -- sh -c 'for i in $(seq 35); do nc -w 1 198.51.100.7 80 </dev/null; done' >/dev/null
check "many refused connections are noticed" patiently cares old "^NOTICED   .*connections within a minute"
refuses "it is not cut off for that" 1 says old "^Cut off"

echo "An attack"
# The image of this Cube has weaknesses, and nothing strange of it is known by now.
cp /dev/shm/hidden /dev/shm/other
check "every weakness of this Cube matters" qf cube care data --severity low --behavior tell
check "it is said what happens then" grep -q "can be reached from the internet" "$work/check"
qf role activate internet >/dev/null
check "it can be reached from the internet" qf port open 7300 --to data:80
hidden data data-1 other &
check "something strange isolates it at once" patiently says data "^Cut off   isolated since .* by the watch over its behavior: it runs a program"
check "the reason is named" says data "it can be reached from the internet, and .* is known"
qf port close 7300 >/dev/null
qf cube release data >/dev/null
qf cube stop old >/dev/null
qf cube stop data >/dev/null
rm /dev/shm/hidden /dev/shm/other
