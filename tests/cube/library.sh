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

# Images as they are on Docker Hub. All of them want to begin as root.
get() { # get <name> <image>: fetches it, accepts it and writes the suggested manifest
    qf image fetch "$2" >/dev/null 2>&1
    for _ in $(seq 18); do eventually over && break; done
    folder=$(qf image list | grep -A 4 -F "$2" | sed -n 's/^  Folder  //p')
    image=$(qf image list | grep -A 4 -F "$2" | sed -n 's/^  Image   //p')
    qf image accept "$image" >/dev/null 2>&1
    qf image suggest "$image" >"$work/$1.json" 2>"$work/$1.notes"
}
suggested() { # suggested <name> <expression for jq>
    check "$1: $2" jq -e "$2" "$work/$1.json"
}
launch() { qf cube start "$1" --manifest "$work/$1.json" --images "$folder"; }
shows() { qf cube log "$1" --last 1000 2>&1 | grep -q -- "$2"; }
finish() {
    [ "$failed" = 0 ] || qf cube log "$1" 2>&1 | tail -n 15
    qf cube stop "$1" >/dev/null 2>&1
    qf cube remove "$1" >/dev/null 2>&1
    qf image remove "$image" >/dev/null 2>&1
}

echo "Settings from an image"
get nginx mirror.gcr.io/library/nginx@sha256:83cc137be6094da4a311e2882a048eb15d463ff06250f4c05dd611d27468bdce
suggested nginx '.user == "nginx"'
suggested nginx '[.writable[].path] | contains(["/tmp", "/run", "/var/cache/nginx"])'
check "it is explained" grep -q "In a Cube it is nginx from the beginning" "$work/nginx.notes"
check "it starts like that" launch nginx
check "it answers on port 80" patiently nsenter -t "$(pid nginx)" -n curl -fsS -o /dev/null http://127.0.0.1/
finish nginx

get httpd mirror.gcr.io/library/httpd@sha256:5f1037c652aeef1cba075073b478cccb3427c3926acf939f838f3eba33425b34
suggested httpd '.user == "www-data"'
check "it starts like that" launch httpd
check "it answers on port 80" patiently nsenter -t "$(pid httpd)" -n curl -fsS -o /dev/null http://127.0.0.1/
finish httpd

get mariadb mirror.gcr.io/library/mariadb@sha256:b34e1f2b9d369e43e98f3345357ad009bbbe05ccba97c83f1ee616b6f614d021
suggested mariadb '.user == "mysql" and .secrets[0].name == "mariadb-password"'
suggested mariadb '.environment.MYSQL_ROOT_PASSWORD_FILE == "/run/secrets/mariadb-password"'
check "it says that the data is lost" grep -q "IS LOST AT EVERY STOP" "$work/mariadb.notes"
refuses "without its password it does not start" 1 launch mariadb
check "the password is stored" stores mariadb-password "$content"
check "it starts like that" launch mariadb
check "it is ready" patiently shows mariadb "port: 3306"
finish mariadb
qf secret remove mariadb-password >/dev/null
