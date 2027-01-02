# Takes over disks and free room during the installation, and divides them into
# partitions. Included by install.sh, which fetches it before its questions.
# shellcheck shell=sh disable=SC2034,SC2154

# Names of partitions, and what each one is for.
uses="cubes machines backups logs s3"

# Room that nobody uses, as lines: its name for an order, its disk, GiB, and what is there.
# "-" means nothing. Nobody has to trust this: the order itself looks again.
room_of() { # reads what lsblk says
    awk '
    function gib(bytes) { return int(bytes / 1073741824) }
    function is_used(path,    all, count, i) {
        if (at[path] != "") return 1
        count = split(below[path], all, "\n")
        for (i = 2; i <= count; i++) if (kind[all[i]] != "part" || is_used(all[i])) return 1
        return 0
    }
    function gap(disk, from, to,    begin, end) {
        # Partitions begin at full MiB.
        begin = int((from + 2047) / 2048) * 2048
        end = int(to / 2048) * 2048
        if (end - begin >= 4194304)
            printf "%s@%.0f %s %d -\n", disk, begin, disk, gib((end - begin) * 512)
    }
    function look(disk,    all, count, i, j, one, busy, names, from, most, last) {
        count = split(below[disk], all, "\n")
        busy = at[disk] != ""
        names = ""
        for (i = 2; i <= count; i++) {
            if (kind[all[i]] != "part" || is_used(all[i])) busy = 1
            names = names " " all[i] (holds[all[i]] == "" ? "" : " (" holds[all[i]] ")")
        }
        if (!busy) {
            if (holds[disk] != "") names = " " holds[disk]
            printf "%s %s %d%s\n", disk, disk, gib(size[disk]), names == "" ? " -" : names
            return
        }
        if (count < 2 || (table[disk] != "gpt" && table[disk] != "dos")) return
        for (i = 3; i <= count; i++)
            for (j = i; j > 2 && start[all[j]] < start[all[j - 1]]; j--) {
                one = all[j]; all[j] = all[j - 1]; all[j - 1] = one
            }
        most = table[disk] == "gpt" ? 128 : 4
        from = 2048
        last = size[disk] / 512 - 40
        if (table[disk] == "dos" && last > 4294967295) last = 4294967295
        for (i = 2; i <= count; i++) {
            one = all[i]
            if (extended[one]) most = 0
        }
        for (i = 2; i <= count; i++) {
            one = all[i]
            if (count - 1 < most) gap(disk, from, start[one])
            if (start[one] + size[one] / 512 > from) from = start[one] + size[one] / 512
            # The one for starting the computer is never open, but needed.
            if (!is_used(one) && !boots[one] && gib(size[one]) >= 2)
                printf "%s %s %d %s\n", one, disk, gib(size[one]),
                    holds[one] == "" ? "something unknown, or nothing" : holds[one]
        }
        if (count - 1 < most) gap(disk, from, last)
    }
    {
        count = split($0, part, "\"")
        for (i = 1; i < count; i += 2) {
            key = part[i]
            gsub(/[ =]/, "", key)
            value[key] = part[i + 1]
        }
        path = value["PATH"]
        # Something joined from two disks is there twice.
        if (value["PKNAME"] != "") below[value["PKNAME"]] = below[value["PKNAME"]] "\n" path
        if (path in kind) next
        kind[path] = value["TYPE"]
        size[path] = value["SIZE"] + 0
        start[path] = value["START"] + 0
        table[path] = value["PTTYPE"]
        holds[path] = value["FSTYPE"]
        at[path] = value["MOUNTPOINTS"]
        boots[path] = tolower(value["PARTTYPE"]) ~ /^(c12a7328-|0xef$)/
        extended[path] = value["PARTTYPE"] ~ /^0x(5|f|85)$/
        if (value["TYPE"] == "disk" && value["RO"] == "0" && path !~ /^\/dev\/z?ram/ &&
            gib(value["SIZE"]) >= 2) disks[++all_disks] = path
    }
    END { for (one = 1; one <= all_disks; one++) look(disks[one]) }'
}
disks_now() {
    lsblk --bytes --pairs --paths --output PATH,PKNAME,TYPE,SIZE,START,RO,PTTYPE,PARTTYPE,FSTYPE,MOUNTPOINTS
}
earlier_partitions() { # those that an earlier installation has left
    lsblk --noheadings --raw --output NAME 2>/dev/null | sed -n 's/^qubefabric-p--\([a-z0-9-]*\)$/\1/p' |
        sed '/_r\(image\|meta\)_/d; s/--/-/g' | sort -u
}

# --- Questions ---

is_number() { case $1 in '' | *[!0-9]* | ?????????*) return 1 ;; esac; }
room_in() { # room_in <both or one>: GiB for partitions in everything in $taken
    printf '%s' "$taken" | awk -v how="$1" '
        NF { sum += $3; if ($3 > most[$2]) most[$2] = $3 }
        END {
            for (disk in most) {
                if (most[disk] > first) { second = first; first = most[disk] }
                else if (most[disk] > second) second = most[disk]
            }
            # A little is needed for keeping books.
            room = (how == "both" ? second : sum) - 1
            print (room > 0 ? int(room) : 0)
        }'
}
share() { # share <percent> <most>: a part of $room, at least 1
    part=$((room * $1 / 100))
    [ "$part" -le "$2" ] || part=$2
    [ "$part" -ge 1 ] || part=1
}
ask_size() { # ask_size <name> <what it is for> <proposed GiB>
    while :; do
        ask "  $2, GiB" "$3"
        is_number "$reply" || { say "    Please give a whole number. 0 means none."; continue; }
        [ "$reply" -le "$left" ] && break
        say "    Only $left GiB are left."
    done
    left=$((left - reply))
    [ "$reply" = 0 ] || sizes="$sizes$1 $reply
"
}
ask_sizes() {
    mirror=''
    room=$(room_in one)
    both=$(room_in both)
    if [ "$both" -ge 4 ]; then
        say
        say "Everything can be written to two disks at once. If one fails, nothing is lost."
        say "That leaves $both GiB instead of $room GiB."
        if agrees "Keep everything on two disks?" Y; then
            mirror=--mirror
            room=$both
        fi
    fi
    if [ "$room" -lt 4 ]; then
        say "That is too little to divide it now. The page Storage does it later."
        return
    fi
    say
    say "$room GiB can be divided. Partitions can grow later, but never shrink. So leave some"
    say "room. What gets 0 stays on the disk of the system, and can move later."
    say
    while :; do
        sizes=''
        left=$room
        share 30 100000
        ask_size cubes "Volumes of Cubes" "$part"
        ask_size machines "Disks of virtual machines" "$([ "$part" -le "$left" ] && echo "$part" || echo "$left")"
        share 25 100000
        ask_size backups "Backups" "$([ "$part" -le "$left" ] && echo "$part" || echo "$left")"
        share 5 20
        ask_size logs "Logs" "$([ "$part" -le "$left" ] && echo "$part" || echo "$left")"
        ask_size s3 "S3 storage, which you set up later" 0
        say "  $left GiB stay free."
        agrees "Divide it like this?" Y && return
    done
}
ask_storage() { # leaves $taken, $mirror and $sizes
    title "Disks"
    earlier=$(earlier_partitions)
    if [ -n "$earlier" ]; then
        say "These partitions of an earlier installation are used again, with the backups and logs"
        say "on them: $(printf '%s' "$earlier" | tr '\n' ' ')"
        return
    fi
    found=$(disks_now | room_of)
    if [ -z "$found" ]; then
        say "All disks are in use completely. So volumes, backups and logs lie on the disk of the"
        say "system. For partitions of their own, install the server with a smaller partition for"
        say "the system and leave the rest free, or connect a further disk later."
        return
    fi
    say "This room is not in use. Qubefabric can take it and make partitions of it: for"
    say "volumes, virtual machines, backups and logs. What the system uses is not touched."
    say
    while read -r name disk size holds <&4; do
        case $name in
        *@*) what="free part of $disk" ;;
        "$disk") what="whole disk $disk" ;;
        *) what="partition $name" ;;
        esac
        if [ "$holds" = - ]; then
            agrees "Use the $what, $size GiB?" Y || continue
        else
            say "  On the $what, $size GiB, there is: $holds"
            agrees "  Use it and DELETE EVERYTHING on it?" N || continue
        fi
        taken="$taken$name $disk $size
"
    done 4<<END
$found
END
    [ -z "$taken" ] || ask_sizes
}
tell_storage() { # for the summary
    [ -n "$taken" ] || return 0
    printf '%s' "$taken" | while read -r name disk size; do
        say "  Disks     $name, $size GiB, belongs to Qubefabric from then on"
    done
    [ -z "$sizes" ] || say "            divided into $(printf '%s' "$sizes" | sed 's/$/ GiB/' | paste -sd , | sed 's/,/, /g')"
    [ -z "$mirror" ] || say "            and written to two disks"
}

# --- Work, after somebody has signed in ---

use_partition() { # use_partition <name>: for what its name says
    case $1 in
    cubes | machines | backups) order partition use "$1" --for "$1" ;;
    logs) order log move --to /mnt/qubefabric/logs/logs ;;
    esac
}
take_room() { order storage take "$1"; }
create_partition() { # create_partition <name> <GiB>
    # shellcheck disable=SC2086
    order partition create "$1" --size $(($2 * 1024)) $mirror && use_partition "$1"
}
begin_storage() {
    order role activate operation && order role activate data-deletion && order role activate logs
}
later() {
    tail -n 3 "$log" | sed 's/^/        /'
    say "        Everything else works without it. The page Storage in the web interface does it."
}
set_up_storage() {
    [ -n "$taken$earlier" ] || return 0
    try "roles for the disks" begin_storage || { later; return 0; }
    while read -r name _ <&4; do
        [ -z "$name" ] || try "room on $name" take_room "$name" || { later; return 0; }
    done 4<<END
$taken
END
    while read -r name size <&4; do
        [ -z "$name" ] || try "partition $name with $size GiB" create_partition "$name" "$size" || later
    done 4<<END
$sizes
END
    for name in $earlier; do
        case " $uses " in
        *" $name "*) try "partition $name from before" use_partition "$name" || later ;;
        esac
    done
}
