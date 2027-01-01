# A Cube is tried out from a backup, and taken elsewhere. Included by volumes.sh.
# shellcheck shell=sh disable=SC2154

exports=$work/data/exports
long="only used in these tests"
asked() { # asked <cube>: what the database in it remembers
    nsenter --target "$(pid "$1")" --all --setuid 70 --setgid 70 env PGPASSWORD="$password" \
        PGCONNECT_TIMEOUT=5 psql -h 127.0.0.1 -U postgres -tAc 'select text from notes' 2>/dev/null
}
knows() { [ "$(asked "$1")" = "$marker" ]; }
locked() { # locked <passphrase> <words>: answers as well for a new passphrase
    words=$1
    shift
    printf '%s\n%s\nyes\n%s\n' "$words" "$words" "$passphrase" | person backup "$@"
}
import() { # import <passphrase>
    printf '%s\nyes\n%s\n' "$1" "$passphrase" | person backup import "$name" --as moved
}
gone() { # gone <cube>
    qf cube stop "$1" && eventually qf cube remove "$1"
}

echo "A trial"
refuses "a name that is taken is refused" 1 qf backup try "$first" db --as db
check "a Cube from a backup starts next to the present one" qf backup try "$first" db --as db-trial
check "the preview says that it has no connections" grep -q "without any connections" "$work/check"
check "it is complete" patiently backed_up "db-trial runs without connections"
check "it has the data of the backup" patiently knows db-trial
check "it is cut off" says db-trial "^Cut off   .*a trial of a backup"
check "its volume has a key of its own" sh -c \
    "! cmp -s '$volumes/db/data/volume.json' '$volumes/db-trial/data/volume.json'"
check "the present one runs on" remembers
check "it is removed again" gone db-trial

echo "What belongs into a backup"
check "only the settings of one Cube" qf backup scope db settings
check "the preview warns" grep -q "^WARNING   nobody can bring back the data" "$work/check"
refuses "nothing but the known words" 1 qf backup scope db some
qf backup now >/dev/null 2>&1
check "a backup is complete" patiently backed_up "[0-9] Cubes, [0-9]* MiB"
echo no | person backup try "$(latest)" db --as db-trial >"$work/check" 2>&1
check "the data is not in it, and that is said" grep -q "^WITHOUT   the data of its volumes" "$work/check"
check "everything again" qf backup scope db everything
check "several times and weeks are possible" qf backup set backup --at 02:30,14:30 --keep 2 --weeks 1
qf backup list >"$work/check" 2>&1
check "they are in the list" grep -q "^Made      every day at 02:30 and 14:30" "$work/check"

echo "To another server"
refuses "a short passphrase is refused" 1 locked short export db
check "a Cube is exported" locked "$long" export db
check "the preview warns" grep -q "^WARNING   whoever has the folder and the passphrase" "$work/check"
check "it is complete" patiently backed_up "cube db is in $exports/db-"
name=$(ls "$exports")
check "the data in it is encrypted" sh -c "! grep -rqa '$marker' '$exports'"
qf backup list >"$work/check" 2>&1
check "it is listed" grep -q "^Export    $name, cube db" "$work/check"
refuses "another passphrase does not open it" 1 import "something else, just as long"
check "the reason is named" grep -q "this is not the passphrase" "$work/answer"
check "it is imported under another name" import "$long"
check "it is complete" patiently backed_up "moved is here"
check "it runs with its data" patiently knows moved
check "its key was given to the KMS here" grep -q '"text": "vault:v1:' "$volumes/moved/data/volume.json"
check "it is removed again" gone moved
check "the export is deleted" qf backup delete-export "$name"
check "nothing is left of it" test ! -e "$exports/$name"
