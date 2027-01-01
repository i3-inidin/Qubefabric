# Files of its own, health, times, limits and commands of a person. Included by
# run.sh.
# shellcheck shell=sh disable=SC2154

said() { qf cube log "$1" 2>&1 | grep -q -- "$2"; }
with() { # with <name> <image> <filter for jq>: writes a manifest from that of the image
    jq "$3" "$work/$2.json" >"$work/$1.json"
}
begin() { qf cube "$1" "$2" --manifest "$work/$3.json" --images "$images/${4:-box}"; }
recorded() { qf cube commands "$1" 2>&1 | grep -q -- "$2"; }
over() { qf update list 2>&1 | grep -q "no update is under way"; }
audited() { qf audit --last 60 2>&1 | grep -q -- "$1"; }
reaches() { # reaches <name> <number>: so many runs of this Cube have begun
    for _ in $(seq 100); do
        [ "$(jq -r .generation "$data/$1/state.json")" -ge "$2" ] && return 0
        sleep 1
    done
    return 1
}

accept box "$work/operator.pem" --offline >/dev/null
for role in operation commands connections; do qf role activate "$role" >/dev/null; done
waits='trap "exit 0" TERM; while :; do sleep 1; done'
manifest box "$(jq -n --arg script "echo \"it says \$(cat /etc/app/motd)\"; /opt/tool
    wc -c </opt/data; $waits" '["/bin/sh", "-c", $script]')"

echo "Files of its own"
with files box '.files = [
    { path: "/etc/app/motd", content: "hello\nfrom a file\n" },
    { path: "/opt/tool", content: "#!/bin/sh\necho the tool runs\n", executable: true },
    { path: "/opt/data", content: "AAECAw==", base64: true }]'
check "a Cube with files starts" begin start files files
check "the preview names them" grep -q "^File      /etc/app/motd, 18 bytes" "$work/check"
check "its program reads them" eventually said files "it says hello"
check "one of them is a program" eventually said files "the tool runs"
check "one of them is no text" eventually said files "^4$"
with wrong files '.files[0].path = "/run/secrets/x"'
refuses "secrets have a place of their own" 1 begin update files wrong

echo "A command in a running Cube"
check "it answers" qf cube run files -- cat /etc/app/motd
check "with what it says and how it ended" sh -c "grep -q 'from a file' '$work/check' && grep -q 'exit code 0' '$work/check'"
check "its exit code is told" qf cube run files -- sh -c "echo on purpose; exit 3"
check "as it is" grep -q "exit code 3" "$work/check"
check "it has the user of the Cube, and no more rights" qf cube run files -- sh -c \
    "grep CapEff /proc/self/status; touch /etc/app/x 2>&1; id -u"
check "so it cannot change the image" grep -q "Read-only file system\|Permission denied" "$work/check"
check "it ends when its time is over" qf cube run files --seconds 1 -- sleep 60
check "and that is said" grep -q "ended after 1 s" "$work/check"
check "a long one goes on by itself" qf cube run files --seconds 600 -- sh -c "echo begun; sleep 500"
check "that is said as well" grep -q "still running" "$work/check"
refuses "there is one at a time" 1 qf cube run files -- true
check "a person ends it" qf cube run files --cancel
check "the record says so" eventually recorded files "a person has ended it"
check "nothing of it is left" sh -c "! pgrep -f 'sleep [5]00'"
check "the record names who, where and what" recorded files "admin in files-1: cat /etc/app/motd"
check "what it said is not in the audit" sh -c "! grep -rqF 'from a file' '$audit'"
check "the order is" audited "run-command"
qf role end commands >/dev/null
refuses "without the role nothing is run" 1 qf cube run files -- true
qf role activate commands >/dev/null
check "the Cube still runs" says files "State     running"
qf cube stop files >/dev/null
refuses "nothing runs in a stopped Cube" 1 qf cube run files -- true

echo "Health"
# A page that is there as long as a file is.
manifest box "$(jq -n --arg script "trap 'exit 0' TERM; echo up >/tmp/index.html; echo begins
    httpd -p 8080 -h /tmp; while :; do sleep 1; done" '["/bin/sh", "-c", $script]')"
check='{ port: 8080, path: "/index.html", everySeconds: 1, failures: 2, startSeconds: 20 }'
with sound box ".health = $check | .restart = true"
check "a Cube with a check starts" begin start sound sound
check "the preview describes it" grep -q "^Health    port 8080 answers with the page /index.html" "$work/check"
check "it is healthy" eventually says sound "^Health    healthy"
qf cube run sound -- rm /tmp/index.html >/dev/null
check "without its page it is not" eventually says sound "^Health    does not work: .*404"
check "it still runs" says sound "State     running"
qf cube run sound -- sh -c "echo up >/tmp/index.html" >/dev/null
check "it recovers" eventually says sound "^Health    healthy"
with strict box ".health = ($check | .restart = true) | .restart = true"
check "an update waits until it works" begin update sound strict
check "it is done" patiently over
check "the new version runs" says sound "Instance  sound-2"
qf cube run sound -- rm /tmp/index.html >/dev/null
check "now it is ended and starts again" patiently says sound "Instance  sound-3"
check "and works" eventually says sound "^Health    healthy"
with broken box '.health = { command: ["/bin/false"], everySeconds: 1, startSeconds: 3, failures: 2 } | .restart = true'
begin update sound broken >/dev/null
check "an update that does not work is called that" patiently audited "runs, but does not work"
check "the former version is one command away" qf cube back sound
check "it works again" patiently says sound "^Health    healthy"
with patient box '.needs = ["sound"] | .restart = true'
check "a Cube that needs it starts" begin start patient patient
qf cube stop patient >/dev/null
qf cube stop sound >/dev/null

echo "Times"
manifest box '["/bin/sh", "-c", "echo run"]'
with clock box '.schedule = { everyMinutes: 1 } | del(.restart)'
check "a Cube with times starts" begin start clock clock
check "the preview names them" grep -q "^Times     now, and every minute" "$work/check"
check "its first run is over" eventually says clock "^State     ended, exit code 0"
check "the next one is known" says clock "^Next      20"
with both clock '.restart = true'
refuses "always and at times exclude each other" 1 begin update clock both
manifest box '["/bin/sh", "-c", "echo fails; exit 1"]'
with fails box '.schedule = { at: ["00:00"], days: ["sun"], retries: 1 } | del(.restart)'
begin start fails fails >/dev/null
# The minute passes while the limits are looked at.

echo "Limits for disk and network"
manifest box "$(jq -n --arg script "trap 'exit 0' TERM; nc -ll -p 8000 -e dd if=/dev/zero bs=1000 count=3000 & while :; do sleep 1; done" \
    '["/bin/sh", "-c", $script]')"
with slow box '.networkMbitPerSecond = 8 | .diskMibPerSecond = 5'
check "a Cube with limits starts" begin start slow slow
check "the preview names them" grep -q "8 Mbit per second in and out" "$work/check"
check "the kernel knows the one for the disk" grep -q "rbps=5242880 wbps=5242880" "$groups/slow-1/io.max"
manifest box "$(jq -n --arg script "$waits" '["/bin/sh", "-c", $script]')"
begin start client box >/dev/null
qf connection allow --from client --to slow --port 8000 >/dev/null
# The server also sends what dd says about its work.
check "three megabytes get through" qf cube run client -- sh -c \
    'began=$(date +%s); nc -w 30 slow 8000 </dev/null | head -c 3000000 | wc -c
    echo "took $(($(date +%s) - began))"'
took=$(sed -n 's/^took //p' "$work/check")
# One megabyte per second. Without the limit it takes no second.
check "all of them" grep -q "3000000$" "$work/check"
check "but slowly" test "${took:-0}" -ge 2
qf cube stop client >/dev/null
qf cube stop slow >/dev/null

echo "The times go on"
check "it runs again by itself" reaches clock 2
check "a failed run is repeated once" reaches fails 2
check "it does not run any more" eventually says fails "^State     ended, exit code 1"
check "somebody can run it at once" begin start fails fails
check "a stop ends the plan" qf cube stop clock
refuses "then there is no next time" 1 says clock "^Next"
check "the other one stops as well" qf cube stop fails
