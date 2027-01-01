# A Cube that belongs to another one and works on its volume. Included by volumes.sh.
# shellcheck shell=sh disable=SC2154

shop() { # a Cube that writes into its volume, as root of its own image
    manifest box "$(jq -n '["/bin/sh", "-c",
        "echo harmless >/data/first; chmod 600 /data/first; trap \"exit 0\" TERM; while :; do sleep 1; done"]')"
    jq '.volumes = [{ name: "files", path: "/data", sizeMib: 64 }] | .restart = true' \
        "$work/box.json" >"$work/shop.json"
    qf cube start shop --manifest "$work/shop.json" --images "$images/box"
}
helper() { # helper <name> <script> <writable> <changes for jq>
    manifest box "$(jq -n --arg script "$2" '["/bin/sh", "-c", $script]')"
    jq --argjson writable "$3" '.extends = { cube: "shop",
        volumes: [{ name: "files", path: "/scan", writable: $writable }] }' "$work/box.json" |
        jq "${4:-.}" >"$work/$1.json"
    qf cube start "$1" --manifest "$work/$1.json" --images "$images/box"
}
wrote() { qf cube log "$1" 2>&1 | grep -q -- "$2"; }
# It reads, tries to write, and looks for the programs of the other Cube.
look='cat /scan/first; echo more >/scan/second || echo "cannot write"
    ps | grep -q "[/]data/first" || echo "sees nobody"; id -u
    trap "exit 0" TERM; while :; do sleep 1; done'

echo "Extensions"
qf role activate operation >/dev/null
qf role activate forced-end >/dev/null
refuses "an extension of nobody is refused" 1 helper scanner "$look" false
check "the other Cube starts" shop
refuses "it cannot use a volume that does not exist" 1 helper scanner "$look" false '.extends.volumes[0].name = "other"'
refuses "nor have volumes of its own" 1 helper scanner "$look" false '.volumes = [{ name: "a", path: "/a", sizeMib: 64 }]'
check "the extension starts" helper scanner "$look" false '.restart = true'
cp "$work/check" "$work/seen"
check "the preview names the other Cube" grep -q "^Belongs   to cube shop, starts after it and ends with it" "$work/seen"
check "and what it may do" grep -q '^Shared    volume files at "/scan", only reads' "$work/seen"
check "it reads files that only the other Cube can read" eventually wrote scanner "^harmless"
check "it cannot write" eventually wrote scanner "^cannot write"
check "it does not see the other programs" eventually wrote scanner "^sees nobody"
check "it does not run as root" eventually wrote scanner "^1$"
identity() { jq -r .identity "$data/$1/state.json"; }
check "it has an identity of its own" test "$(identity scanner)" != "$(identity shop)"
check "another one may write" helper tidier "$look" true '.restart = true'
check "the other Cube finds the file" eventually nsenter -t "$(pid shop)" --all cat /data/second
refuses "the other Cube cannot be deleted now" 1 qf cube remove shop

echo "Together"
check "the other Cube stops, and its extensions with it" qf cube stop shop
closed_files() { ! grep -q volumes/shop /proc/self/mountinfo; }
check "its volume is closed" closed_files
check "the extension waits" patiently says scanner "Waiting   it belongs to cube shop, which is not running"
refuses "by hand it does not start either" 1 helper scanner "$look" false '.restart = true'
check "the reason is named" grep -q "it belongs to cube shop, which is not running" "$work/answer"
check "the other Cube starts again" shop
check "its extension comes back by itself" patiently says scanner "State     running"
kill -KILL "$(pid shop)"
check "after a crash, both come back" patiently says shop "Instance  shop-3"
check "the extension as well" patiently says scanner "State     running"

echo "An extension with a kernel of its own"
check "it starts" helper inner "$look" false '.label = "L2" | .memoryMib = 128'
check "it reads the same files" patiently wrote inner "^harmless"
check "it cannot write" patiently wrote inner "^cannot write"
for cube in inner tidier scanner; do
    check "$cube stops" qf cube stop "$cube" --force
done
check "the other Cube still runs" says shop "State     running"
check "it stops" qf cube stop shop
check "its volume can be deleted" eventually qf volume delete shop files
