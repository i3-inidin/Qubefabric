# Images that the server fetches itself. Included by run.sh.
# shellcheck shell=sh disable=SC2154

# The mirror does not count how often somebody asks.
name=mirror.gcr.io/library/busybox@sha256:3c6ae8008e2c2eedd141725c30b20d9c36b026eb796688f88205845ef17aa213
library=/var/lib/qubefabric-prototype/library
listed() { qf image list | grep -q -- "$1"; }
over() { ! listed "^fetching"; }

echo "Fetching images"
for role in operation image-trust data-deletion; do qf role activate "$role" >/dev/null; done
refuses "a wrong name is refused" 1 qf image fetch "../busybox"
refuses "an account needs its password" 1 qf image fetch example.org/app --account kim --secret missing
check "a fetch of something unknown begins" qf image fetch docker.io/library/qubefabric-does-not-exist:1
check "it says why it failed" patiently listed "was not fetched: docker.io has no public image\|was not fetched: there is no image"
check "an image is fetched" qf image fetch "$name"
for _ in $(seq 12); do eventually over && break; done
check "it is there, but not accepted" listed "State   NOT ACCEPTED"
folder=$(qf image list | sed -n 's/^  Folder  //p' | head -n 1)
image=$(qf image list | sed -n 's/^  Image   //p' | head -n 1)
manifest fetched '["/bin/sh", "-c", "trap \"exit 0\" TERM; while :; do sleep 1; done"]'
jq --arg image "$image" '.image = $image' "$work/box.json" >"$work/fetched.json"
run() { qf cube start fetched --manifest "$work/fetched.json" --images "$folder"; }
refuses "nothing runs before it is accepted" 1 run
check "the preview shows what is in it" qf image accept "$image"
check "it names the origin" grep -q "^Origin    $name" "$work/check"
check "it is accepted" listed "State   accepted"
check "now it runs" run
check "it is the same image as from another program" test "$image" = "$(digest box)"
check "nobody can read the key of this server" test "$(stat -c %a "$library/key.json")" = 600
check "no program for fetching is left" sh -c "! pgrep -x qf-images"
check "it is removed while the Cube runs" qf image remove "$image"
refuses "then it is gone" 1 qf image remove "$image"
check "the Cube has its own copy" qf cube update fetched --manifest "$work/fetched.json" \
    --images /var/lib/qubefabric-prototype/images
check "it starts again from that" eventually says fetched "Instance  fetched-2"
qf cube stop fetched >/dev/null
check "it can be deleted" qf cube remove fetched
