# Free parts of disks become partitions, and partitions are used. Files play the disks.
# Included by run.sh.
# shellcheck shell=sh disable=SC2154

. "$here/../kms/bao.sh"
kms=$work/kms
volumes=/var/lib/qubefabric-prototype/volumes
base=/mnt/qubefabric

disk() { # disk <name>: a disk of 3 GiB. Prints its path
    truncate --size 3G "$work/$1.img"
    losetup --find --show --partscan "$work/$1.img"
}
free_part() { # free_part <disk>: what an order calls its free part
    qf storage list 2>/dev/null | grep -o "$1@[0-9]*" | head -n 1
}
state() { # state <path> <words>: how the list describes it
    qf storage list 2>/dev/null | grep -Eq "^ +$1 .* GiB  $2"
}
partition() { # partition <name> <words>: how the list describes it
    qf partition list 2>/dev/null | grep -A 1 "^Partition $1," | grep -q -- "$2"
}
copied() { ! qf partition list 2>/dev/null | grep -q "are copied"; }
mib_of() { echo $(($(blockdev --getsize64 "/dev/qubefabric/p-$1") / 1048576)); }
slowly() { # the same for two minutes
    patiently "$@" || patiently "$@" || patiently "$@" || patiently "$@"
}
moved() { # moved <partition>: the volume has arrived there
    qf volume list 2>/dev/null | grep -q "^keeper  *data .*partition $1"
}
file_on() { find "$1/volumes" -name data.luks 2>/dev/null | grep -q .; }

echo "Disks of the server"
for role in operation keys logs data-deletion; do qf role activate "$role" >/dev/null; done
first=$(disk first)
second=$(disk second)
third=$(disk third)
for one in "$first" "$second"; do
    # A system fills the beginning, as after an installation with room left.
    printf 'label: gpt\nsize=512M\n' | sfdisk --quiet "$one"
    partx --update "$one" 2>/dev/null
done
udevadm settle
mkfs.ext4 -q -L system "${first}p1"
mkdir "$work/system"
mount "${first}p1" "$work/system"
echo "still here" >"$work/system/note"
mkfs.ext4 -q -L old "$third"
check "they are listed" qf storage list
check "what is in use is named" state "${first}p1" "in use ext4 \"system\""
check "so is an old file system" state "$third" "not in use ext4 \"old\""
check "the free part is found" test -n "$(free_part "$first")"
refuses "nothing is taken that is in use" 1 qf storage take "${first}p1"
refuses "nor the disk that it belongs to" 1 qf storage take "$first"
refuses "nor a disk that does not exist" 1 qf storage take /dev/nothing
refuses "without space there are no partitions" 1 qf partition create data --size 512

echo "Qubefabric takes the free parts"
check "the one of the first disk" qf storage take "$(free_part "$first")"
check "the preview says what stays" grep -q "partitions of this disk stay as they are" "$work/check"
check "it is a partition of its own" state "${first}p2" "space for partitions"
check "the system next to it goes on" grep -q "still here" "$work/system/note"
check "the earlier table is kept" sh -c "ls /var/lib/qubefabric-prototype/partition-tables | grep -q ."
check "the one of the second disk" qf storage take "$(free_part "$second")"
check "a partition that lies on both is created" qf partition create safe --size 512 --mirror
check "the preview says what that is good for" grep -q "If one fails, nothing is lost" "$work/check"
check "it is open" mountpoint -q "$base/safe"
check "programs on it do not run" sh -c "findmnt -no OPTIONS '$base/safe' | grep -q noexec"
check "it lies on two disks" partition safe "mirrored on .* and "
refuses "a name is given once" 1 qf partition create safe --size 512
refuses "more than there is cannot be had" 1 qf partition create large --size 9000
check "one on the first disk alone is created" qf partition create data --size 512 --disk "$(basename "$first")"
check "it grows" qf partition grow data --size 768
check "it has its new size" test "$(mib_of data)" = 768
check "its file system as well" sh -c "[ \$(df -m --output=size '$base/data' | tail -n 1) -gt 600 ]"
refuses "it does not shrink" 1 qf partition grow data --size 300
check "it gets a second side" qf partition mirror data
check "that is made while it is in use" slowly copied
check "both are mirrored now" partition data "mirrored on"

echo "A whole disk"
check "it is taken" qf storage take "$third"
check "the preview names what is lost" grep -q 'EVERYTHING ON IT: .*ext4 "old"' "$work/check"
check "a partition is created on it" qf partition create spare --size 512 --disk "$(basename "$third")"
refuses "it cannot be given back meanwhile" 1 qf storage return "$third"
check "the reason is named" grep -q "spare" "$work/answer"
check "the partition is deleted" qf partition delete spare
check "then the disk is given back" qf storage return "$third"
check "nobody uses it any more" state "$third" "not in use"

echo "What partitions are used for"
kms_start
kms_key one
qf kms certificate >"$work/server.pem"
kms_accept "$work/server.pem" one
check "the KMS is connected" qf kms set --address https://127.0.0.1:8200 --certificate "$kms/ca.pem" --key one
check "new volumes of Cubes go to one" qf partition use data --for cubes
accept box "$work/operator.pem" --offline >/dev/null
manifest box '["/bin/sh", "-c", "trap \"exit 0\" TERM; [ -e /data/note ] || echo kept >/data/note; while :; do sleep 1; done"]'
jq '.volumes = [{ name: "data", path: "/data", sizeMib: 64 }]' "$work/box.json" >"$work/keeper.json"
keeper() { qf cube start keeper --manifest "$work/keeper.json" --images "$images/box"; }
remembers() { grep -q kept "/proc/$(pid keeper)/root/data/note"; }
check "a Cube with a volume starts" keeper
check "the preview names the partition" grep -q "on partition data" "$work/check"
check "its volume lies there" file_on "$base/data"
check "and not on the disk of the server" sh -c "! [ -e '$volumes/keeper/data/data.luks' ]"
check "it is encrypted there" sh -c "cryptsetup isLuks \"\$(find '$base/data/volumes' -name data.luks)\""
check "it remembers something" eventually remembers
check "the list names the use" partition data "volume data of cube keeper"
refuses "a partition in use is not deleted" 1 qf partition delete data
check "what needs it is named" grep -q "volume data of cube keeper" "$work/answer"
refuses "a volume in use does not move" 1 qf volume move keeper data --to safe
qf cube stop keeper >/dev/null 2>&1
check "after the stop it moves" qf volume move keeper data --to safe
check "it arrives" patiently moved safe
check "its file is there" file_on "$base/safe"
check "and gone from the former place" sh -c "! find '$base/data/volumes' -name data.luks | grep -q ."
check "the Cube starts with it" keeper
check "it still remembers" eventually remembers
check "backups go to a partition" qf partition use safe --for backups
check "a backup plan is made" qf backup set daily --keep 2
check "one is made" qf backup now
check "it arrives there" patiently test -d "$base/safe/daily/qubefabric"
check "logs go to a partition" qf log move --to "$base/safe/logs"
check "they are there" sh -c "find '$base/safe/logs' -type f | grep -q ."
check "the list names all of it" sh -c "'$bin/qf-runtime' spaces | grep -A 1 '^Partition safe' | grep -q 'backups, logs'"

echo "Files for programs that speak S3"
word() { printf '%s\nyes\n%s\n' "$2" "$passphrase" | person secret set "$1"; }
s3() { # s3 <address> <words for curl...>: asks it as a program would do
    address=$1
    shift
    nsenter --target "$(pid s3)" --net curl -fsS --max-time 20 \
        --aws-sigv4 aws:amz:us-east-1:s3 --user "tester:$password" "$@" "http://127.0.0.1:9000/$address"
}
password="only for these tests"
word s3-access-key tester >/dev/null 2>&1
word s3-secret-key "$password" >/dev/null 2>&1
accept s3 "$work/operator.pem" --offline >/dev/null
check "a partition for it is created" qf partition create files --size 640 --mirror
node "$here/../web/s3.mjs" files 512 | jq --arg image "$(digest s3)" '.image = $image' >"$work/s3.json"
check "the template starts" qf cube start s3 --manifest "$work/s3.json" --images "$images/s3"
check "it is healthy" slowly says s3 healthy
check "a bucket is created" s3 pictures -X PUT
echo "a picture" >"$work/picture"
check "a file is stored" s3 pictures/one --upload-file "$work/picture"
check "it comes back" sh -c "[ \"\$(nsenter --target $(pid s3) --net curl -fsS --aws-sigv4 aws:amz:us-east-1:s3 \
    --user 'tester:$password' http://127.0.0.1:9000/pictures/one)\" = 'a picture' ]"
refuses "without the password nothing does" 22 nsenter --target "$(pid s3)" --net \
    curl -fsS http://127.0.0.1:9000/pictures/one
check "its data lies on the partition" file_on "$base/files"
qf cube stop s3 >/dev/null 2>&1
check "it starts again" qf cube start s3 --manifest "$work/s3.json" --images "$images/s3"
slowly says s3 healthy
check "the file is still there" s3 pictures/one
qf cube stop s3 >/dev/null 2>&1

echo "A side of a mirror fails"
damaged() { partition safe "DAMAGED"; }
whole() { copied && ! damaged; }
qf cube stop keeper >/dev/null 2>&1
# From now on, this side answers every question with an error, like a disk that breaks.
check "one side breaks" dmsetup wipe_table --noflush qubefabric-p--safe_rimage_1
check "writing goes on" dd if=/dev/zero of="$base/safe/filler" bs=1M count=32 conv=fsync status=none
check "the list warns" patiently damaged
check "the Cube works with the other side" keeper
check "it still remembers then" eventually remembers
check "the mirror is repaired" qf partition repair safe
check "both sides are the same again" slowly whole
refuses "then there is nothing to repair" 1 qf partition repair safe
qf cube stop keeper >/dev/null 2>&1

echo "After a restart"
check "a partition is closed, as if the server had just started" umount "$base/data"
check "it is not listed as open" sh -c "! mountpoint -q '$base/data'"
kill "$service"
wait "$service" 2>/dev/null
: >"$work/api.log"
serve
check "it opens with the service" mountpoint -q "$base/data"
login >/dev/null
qf role activate operation >/dev/null
check "the Cube starts again" keeper
check "it still remembers after that" eventually remembers
qf cube stop keeper >/dev/null 2>&1
check "the system next to the partitions is as before" grep -q "still here" "$work/system/note"
