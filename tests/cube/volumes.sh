# PostgreSQL keeps its data in an encrypted volume. Included by run.sh.
# shellcheck shell=sh disable=SC2154

. "$here/../kms/bao.sh"
kms=$work/kms
volumes=/var/lib/qubefabric-prototype/volumes
password="only for tests"
marker=remember-this-line

database() { # database <size in MiB>: starts PostgreSQL with a volume
    manifest postgres "$(jq -n --arg script "POSTGRES_PASSWORD='$password' exec docker-entrypoint.sh postgres" \
        '["/bin/sh", "-c", $script]')"
    jq --argjson size "$1" '.user = "postgres" | .memoryMib = 256 | .restart = true
        | .stopTimeoutSeconds = 20
        | .writable += [{ path: "/var/run/postgresql", sizeMib: 1 }]
        | .volumes = [{ name: "data", path: "/var/lib/postgresql", sizeMib: $size }]' \
        "$work/postgres.json" >"$work/db.json"
    qf cube start db --manifest "$work/db.json" --images "$images/postgres"
}
ask() {
    nsenter --target "$(pid db)" --all --setuid 70 --setgid 70 env PGPASSWORD="$password" \
        PGCONNECT_TIMEOUT=5 psql -h 127.0.0.1 -U postgres -tAc "$1"
}
ready() { ask "select 1" >/dev/null 2>&1; }
remembers() { [ "$(ask 'select text from notes')" = "$marker" ]; }
connect() { qf kms set --address "$1" --certificate "$2" --key "$3"; }
closed() { # nothing of any volume is open
    ! ls /dev/mapper/qubefabric* 2>/dev/null && ! grep qubefabric-prototype/volumes /proc/self/mountinfo
}
patiently() { eventually "$@" || eventually "$@" || eventually "$@" || eventually "$@" || eventually "$@"; }
file=$volumes/db/data/data.luks
address=https://127.0.0.1:8200

echo "Without a KMS"
for role in operation keys data-deletion; do qf role activate "$role" >/dev/null; done
accept postgres "$work/operator.pem" --offline >/dev/null
accept box "$work/operator.pem" --offline >/dev/null
qf kms status >"$work/check" 2>&1
check "it is not connected" grep -q "not connected to a KMS" "$work/check"
refuses "no Cube with a volume is started" 1 database 512
check "the reason is named" grep -q "not connected to a KMS" "$work/answer"
refuses "nothing is connected that does not answer" 1 connect https://127.0.0.1:8201 "$work/operator.pub.pem" one

echo "Connecting the server to a KMS"
kms_start
kms_key one
kms_key two
refuses "without the certificate of the KMS it is not trusted" 1 connect "$address" "$work/operator.pub.pem" one
refuses "the KMS refuses an unknown server" 1 connect "$address" "$kms/ca.pem" one
check "the way is named" grep -q "qf kms certificate" "$work/answer"
qf kms certificate >"$work/server.pem"
check "its certificate holds no secret" sh -c "grep -q 'BEGIN CERTIFICATE' '$work/server.pem' && ! grep -q PRIVATE '$work/server.pem'"
kms_accept "$work/server.pem" one
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 3 -subj "/CN=other" \
    -keyout "$work/other.key" -out "$work/other.pem" 2>/dev/null
refuses "a KMS with a foreign certificate is refused" 1 connect "$address" "$work/other.pem" one
refuses "a key it may not use is refused" 1 connect "$address" "$kms/ca.pem" two
check "it is connected" connect "$address" "$kms/ca.pem" one
check "the preview names what is not protected" grep -q "The certificates of both sides do not" "$work/check"
qf kms status >"$work/check" 2>&1
check "it works" grep -q "^State     works" "$work/check"

echo "A database with a volume"
check "it starts" database 512
check "the preview names the volume" grep -q 'Volume    data at "/var/lib/postgresql", 512 MiB, encrypted, new' "$work/check"
check "it is ready" patiently ready
ask "create table notes (text text); insert into notes values ('$marker'); checkpoint" >/dev/null
check "it remembers something" remembers
sync
check "inside the volume the text can be found" grep -rqa "$marker" /run/qubefabric-prototype/volumes
refuses "on the disk it cannot" 1 grep -qa "$marker" "$file"
check "the file is encrypted" cryptsetup isLuks "$file"
check "its key lies there wrapped only" grep -q '"text": "vault:v1:' "$volumes/db/data/volume.json"
check "only root can read it" sh -c "[ \$(stat -c %a '$file') = 600 ]"
qf volume list >"$work/check" 2>&1
check "it is listed" grep -q "^db  *data  *512 MiB  in use  key one in $address" "$work/check"
refuses "it cannot be deleted while it is needed" 1 qf volume delete db data

echo "The data stays"
check "it stops" qf cube stop db
check "its volume is closed" closed
check "it starts again" database 512
check "the preview says so" grep -q "keeps its data from before" "$work/check"
check "it still remembers" patiently remembers
kill -KILL "$(pid db)"
check "after a crash as well" patiently remembers
check "that is another run" says db "Instance  db-3"

echo "The KMS is not available"
kms_seal
check "the database does not notice" remembers
qf kms status >"$work/check" 2>&1
check "the status says so" grep -q "sealed or not ready" "$work/check"
kill -KILL "$(pid db)"
check "without it the volume stays closed" patiently says db "Waiting   .*sealed or not ready"
check "nothing is open" closed
shell free 'trap "exit 0" TERM; while :; do sleep 1; done' >"$work/check" 2>&1
check "a Cube without a volume starts all the same" says free "State     running"
qf cube stop free >/dev/null
refuses "starting it by hand does not help either" 1 database 512
check "but it still waits as before" grep -q "As before, cube db is started by itself" "$work/answer"
kms_unseal
check "it starts by itself once the KMS is back" patiently remembers

echo "The KMS locks the server out"
kms_block
kill -KILL "$(pid db)"
check "the volume stays closed" patiently says db "Waiting   the KMS refuses this server"
kms_accept "$work/server.pem" one,two
check "let in again, it starts by itself" patiently remembers

echo "Another key"
check "the running database is switched over" connect "$address" "$kms/ca.pem" two
check "that is said" grep -q "1 switched over" "$work/check"
kms_accept "$work/server.pem" two
check "it stops" qf cube stop db
check "it starts without the old key" database 512
check "it still remembers" patiently remembers

echo "The KMS gets a certificate from another authority"
cp "$kms/ca.pem" "$work/earlier.pem"
kms_renew
renewed() { ! qf kms status 2>&1 | grep -q "^State     works"; }
check "the server does not trust it" eventually renewed
check "the running database is switched over" connect "$address" "$kms/ca.pem" two
check "that is said" grep -q "1 switched over" "$work/check"
kill -KILL "$(pid db)"
check "its volume can be opened" patiently remembers

echo "Other providers"
echo "        They are imitated here. Nobody has tried the real ones."
openssl genrsa -out "$kms/google.key" 2048 2>/dev/null
openssl rsa -in "$kms/google.key" -pubout -out "$kms/google.pub" 2>/dev/null
jq -n --rawfile key "$kms/google.key" '{ type: "service_account", private_key: $key,
    client_email: "server@one.iam.gserviceaccount.com",
    token_uri: "https://127.0.0.1:8213/token" }' >"$kms/account.json"
chmod a+r "$kms/account.json"
python3 "$here/../kms/clouds.py" "$kms" >"$work/clouds" 2>&1 &
clouds=$!
eventually grep -q ready "$work/clouds"
cloud() { # cloud <secret> <options...>: answers the question for the secret, and the others
    secret=$1
    shift
    printf '%s\nyes\n%s\n' "$secret" "$passphrase" | person kms set --certificate "$kms/ca.pem" "$@"
}
aws() { cloud "$1" --provider aws --address https://127.0.0.1:8211 --region eu-test-1 --account AKIATEST --key "$2"; }
azure() { cloud "$1" --provider azure --address https://127.0.0.1:8212 --tenant https://127.0.0.1:8212/tenant-1 --account app-1 --key "$2"; }
google() { qf kms set --certificate "$kms/ca.pem" --provider google --address https://127.0.0.1:8213 --account-file "$1" --key "$2"; }
ovh() { # ovh <secret> <key> [<account>]
    cloud "$1" --provider ovh --address https://127.0.0.1:8214 --domain domain-1 --key "$2" ${3:+--account "$3"}
}
google_key=projects/one/locations/here/keyRings/ring/cryptoKeys/server-1
works() { qf kms status 2>&1 | grep -q "^State     works"; }
again() { # the volume is opened with the key from this KMS
    kill -KILL "$(pid db)"
    # After several ends in a row, the next start comes later.
    patiently remembers || patiently remembers || patiently remembers
}
refuses "AWS: a wrong secret is refused" 1 aws wrong alias/server-1
check "the reason is named" grep -q "InvalidSignatureException" "$work/answer"
refuses "so is a key that does not exist" 1 aws "aws secret/+=" alias/other
check "it is connected" aws "aws secret/+=" alias/server-1
check "the running database is switched over" grep -q "1 switched over" "$work/check"
check "it works" works
check "its volume can be opened" again
qf audit --last 300 >"$work/seen" 2>&1
check "the audit names the connection, but no secret" sh -c \
    "grep -q 'connection to the KMS' '$work/seen' && ! grep -q 'aws secret' '$work/seen'"
refuses "Azure: a wrong secret is refused" 1 azure wrong server-1
check "the reason is named" grep -q "AADSTS7000215" "$work/answer"
check "it is connected" azure "azure secret&=+" server-1
cp "$work/check" "$work/shown"
check "the preview names the limit of RSA" grep -q "keys are wrapped with RSA" "$work/shown"
check "the running database is switched over" grep -q "1 switched over" "$work/shown"
check "its volume can be opened" again
refuses "Google: a key without permission is refused" 1 google "$kms/account.json" "$google_key-other"
check "it is connected" google "$kms/account.json" "$google_key"
check "the running database is switched over" grep -q "1 switched over" "$work/check"
check "its volume can be opened" again
refuses "OVHcloud: a wrong secret is refused" 1 ovh wrong key-1 127.0.0.1:8214/EU.app-1
check "the reason is named" grep -q "invalid_client" "$work/answer"
refuses "so is a wrong token" 1 ovh wrong key-1
check "the reason is named" grep -q "Unauthorized access" "$work/answer"
refuses "and a key that does not exist" 1 ovh token.of.a-user other
check "a token is enough" ovh token.of.a-user key-1
check "the running database is switched over" grep -q "1 switched over" "$work/check"
check "a service account signs in" ovh "ovh secret&=+" key-1 127.0.0.1:8214/EU.app-1
check "the running database is switched over" grep -q "1 switched over" "$work/check"
check "it works" works
check "its volume can be opened" again
qf audit --last 300 >"$work/seen" 2>&1
check "no secret is in the audit" sh -c \
    "grep -q 'connection to the KMS' '$work/seen' && ! grep -q 'ovh secret\|of.a-user' '$work/seen'"
check "back to the first one" connect "$address" "$kms/ca.pem" two
check "the running database is switched over" grep -q "1 switched over" "$work/check"
check "its volume can be opened" again
kill "$clouds"

echo "Stopping while it is being started"
docker pause kms >/dev/null
kill -KILL "$(pid db)"
starting() { ! flock --nonblock --shared "$data/db/start.lock" true; }
# After several ends in a row, this comes later.
soon() { patiently starting || patiently starting || patiently starting; }
check "it is being started again" soon
(sleep 2 && docker unpause kms >/dev/null) &
check "it stops all the same" qf cube stop db
sleep 5
check "and stays that way" says db "State     ended"
check "its program never ran again" sh -c "! pgrep -f '[q]f-runtime supervise db'"
check "nothing is open" closed
check "it is not wanted any more" test ! -e "$data/db/wanted.json"
check "it can be started again" database 512
check "it still remembers" patiently remembers

. "$here/backup.sh"

echo "A volume of a Cube with a kernel of its own"
gvisor
keeps() { # keeps <text>: an L2 Cube adds it to its volume and shows everything in there
    manifest box "$(jq -n --arg script "echo $1 >>/data/notes && sync && echo have \$(cat /data/notes)" \
        '["/bin/sh", "-c", $script]')"
    internal box
    jq '.volumes = [{ name: "data", path: "/data", sizeMib: 64 }]' "$work/box.json" >"$work/inner.json"
    qf cube start inner --manifest "$work/inner.json" --images "$images/box"
}
check "it starts" keeps one
check "it can write" eventually grep -q "^have one$" "$data/inner/output.log"
eventually says inner "State     ended" >/dev/null
check "it starts again" keeps two
check "its data is still there" eventually grep -q "^have one two$" "$data/inner/output.log"
check "its volume can be deleted" eventually qf volume delete inner data

. "$here/extension.sh"

echo "Limits"
check "it stops" qf cube stop db
room() { df -m --output=size "/run/qubefabric-prototype/volumes/"* | tail -n 1 | tr -d ' '; }
check "it starts with more room" database 1024
check "the preview says so" grep -q "1024 MiB, encrypted, keeps its data from before, grows from 512 MiB" "$work/check"
check "its data is still there" patiently remembers
check "there is more room in it" test "$(room)" -gt 900
check "it stops" qf cube stop db
check "a smaller size changes nothing" database 512
check "the preview says so" grep -q "1024 MiB, encrypted, .* volumes never get smaller" "$work/check"
check "its data is still there" patiently remembers
check "it stops" qf cube stop db
manifest box '["/bin/true"]'
jq '.volumes = [{ name: "big", path: "/big", sizeMib: 16000000 }]' "$work/box.json" >"$work/big.json"
refuses "a volume that does not fit is refused" 1 qf cube start big --manifest "$work/big.json" --images "$images/box"
check "the reason is named" grep -q "there is no room" "$work/answer"
check "nothing is open" closed
mkdir -p "$volumes/left/data"
rest=$(($(df --output=avail -B1M "$volumes" | tail -n 1) - 2048))
fallocate -l "${rest}M" "$volumes/left/data/data.luks"
jq '.volumes = [{ name: "data", path: "/data", sizeMib: 3000 }]' "$work/box.json" >"$work/left.json"
check "the rest of an earlier attempt is not in the way" qf cube start left --manifest "$work/left.json" --images "$images/box"
qf cube stop left >/dev/null 2>&1
check "its volume is deleted" eventually qf volume delete left data

echo "Deleting"
check "the volume is deleted" qf volume delete db data
check "the preview names the loss" grep -q "all its data is lost for good" "$work/check"
check "nothing is left of it" test ! -e "$volumes/db"
refuses "it is gone" 1 qf volume delete db data
qf audit --last 300 >"$work/check" 2>&1
check "the audit names the deletion" grep -q "delete-volume  cube db  done" "$work/check"
docker rm -f kms >/dev/null
