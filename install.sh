#!/bin/sh
# Installs Qubefabric on a new Debian 13 and leads you to it in your browser.
#
#   curl -fsSLO https://raw.githubusercontent.com/i3-inidin/Qubefabric/area-6/install.sh
#   sh install.sh
#
# All questions come first, then it works alone. Call it again to update Qubefabric,
# to connect another browser or to remove everything.
#
# Everything is a function, so half a download does nothing.
set -u

branch=${QF_BRANCH:-area-6}
origin=https://github.com/i3-inidin/Qubefabric.git
installed=/opt/qubefabric-prototype

passphrase=''
session=''
ticker=''
awake=''

# --- Talking to the person ---

say() { printf '%s\n' "$*"; }
title() { printf '\n\033[1m%s\033[0m\n\n' "$*"; }
good() { printf '\r\033[K  \033[32mok\033[0m    %s\n' "$*"; }
bad() { printf '\r\033[K  \033[31mFAIL\033[0m  %s\n' "$*"; }
stop() {
    printf '\n\033[31m%s\033[0m\n\n' "$*"
    exit 1
}
ask() { # ask <question> <usual answer>: the answer is in $reply
    printf '%s [%s]: ' "$1" "$2"
    IFS= read -r reply <&3 || stop "No answer was given."
    [ -n "$reply" ] || reply=$2
}
agrees() { # agrees <question> <Y or N>
    if [ "$2" = Y ]; then choice='Y/n'; else choice='y/N'; fi
    printf '%s [%s]: ' "$1" "$choice"
    IFS= read -r reply <&3 || stop "No answer was given."
    case ${reply:-$2} in [Yy]*) return 0 ;; *) return 1 ;; esac
}
ask_hidden() {
    printf '%s: ' "$1"
    stty -echo <&3
    IFS= read -r reply <&3
    answered=$?
    stty echo <&3
    echo
    [ "$answered" = 0 ] || stop "No answer was given."
}
is_name() {
    printf '%s' "$1" | LC_ALL=C grep -Eqx '[a-z0-9]([a-z0-9-]{0,30}[a-z0-9])?'
}
ask_name() { # ask_name <question> <usual answer>
    while :; do
        ask "$1" "$2"
        is_name "$reply" && return
        say "  Please use small letters, digits and hyphens only."
    done
}

# --- Working ---

still() { # still <text>: shows that something is going on, until calm is called
    (
        seconds=0
        while :; do
            printf '\r\033[K  ...   %s (%s s)' "$1" "$seconds"
            sleep 1
            seconds=$((seconds + 1))
        done
    ) &
    ticker=$!
}
calm() {
    [ -z "$ticker" ] || kill "$ticker" 2>/dev/null
    [ -z "$ticker" ] || wait "$ticker" 2>/dev/null
    ticker=''
}
try() { # try <text> <command...>: its output goes to the log
    text=$1
    shift
    printf '\n== %s\n' "$text" >>"$log"
    still "$text"
    "$@" >>"$log" 2>&1 </dev/null
    result=$?
    calm
    if [ "$result" = 0 ]; then good "$text"; else bad "$text"; fi
    return "$result"
}
must() { # the same for everything that cannot be left out
    try "$@" && return
    say
    say "The last lines of $log:"
    say
    tail -n 15 "$log" | sed 's/^/    /'
    stop "This did not work. Once the reason is solved, start this script again. It continues with what is there."
}
as_root() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi; }
qf() { XDG_RUNTIME_DIR=$session /usr/local/bin/qf "$@"; }
# The person has agreed to all of it at the beginning. What needs no answer ignores it.
order() { printf 'yes\n%s\n' "$passphrase" | qf "$@"; }

leave() {
    calm
    [ -z "$awake" ] || kill "$awake" 2>/dev/null
    stty echo <&3 2>/dev/null
    if [ -n "$session" ]; then
        qf logout >/dev/null 2>&1
        rm -rf "$session"
    fi
}
interrupted() {
    printf '\n\nInterrupted. Start this script again to continue.\n'
    exit 130
}

# --- The folder for source code, key and log ---

use_folder() {
    base=$1
    source=$base/source
    log=$base/install.log
}
is_ours() { [ -e "$1/install.log" ]; }
find_folder() { # what an earlier run has left, in the usual place or around this script
    for folder in "$(cd "$(dirname "$0")/.." && pwd)" /srv/qubefabric "$HOME/qubefabric"; do
        is_ours "$folder" && use_folder "$folder" && return
    done
    use_folder /srv/qubefabric
    return 1
}
choose_folder() {
    find_folder
    title "Folder"
    say "The source code, your personal key, the tools for building and a log go into one"
    say "folder of your choice. The installed programs and all data of Qubefabric have"
    say "fixed places: /opt/qubefabric-prototype and /var/lib/qubefabric-prototype."
    say
    while :; do
        ask "Folder" "$base"
        folder=${reply%/}
        if ! printf '%s' "$folder" | LC_ALL=C grep -Eqx '(/[A-Za-z0-9_-][A-Za-z0-9._-]*)+'; then
            say "  Please give a full path like /srv/qubefabric, without spaces."
            continue
        fi
        # A folder with other things, such as /srv, gets one of its own in it.
        [ ! -e "$folder" ] || is_ours "$folder" || folder=$folder/qubefabric
        if [ -e "$folder" ] && ! is_ours "$folder"; then
            say "  $folder is used for something else."
            continue
        fi
        use_folder "$folder"
        return
    done
}
make_folder() { # only for the person who runs this
    [ -d "$base" ] || as_root install -d -m 700 -o "$(id -u)" -g "$(id -g)" "$base" ||
        stop "The folder $base cannot be created."
    touch "$log" || stop "Nothing can be written to $base."
}

# --- Before anything is changed ---

look_at_server() {
    [ "$(uname -m)" = x86_64 ] || stop "Qubefabric needs a 64-bit PC processor. This one is $(uname -m)."
    system=$(. /etc/os-release && printf '%s %s' "$ID" "${VERSION_ID:-}")
    [ "$system" = "debian 13" ] || stop "Qubefabric needs Debian 13. This server runs $system."
    if systemd-detect-virt --container --quiet; then
        stop "This is a container. Qubefabric needs a server or a virtual machine of its own."
    fi
    if [ "$(id -u)" != 0 ]; then
        command -v sudo >/dev/null || stop "Please sign in as root, or install sudo and allow $(id -un) to use it."
        say "Some steps need root rights. sudo may ask for your password."
        sudo -v <&3 || stop "Without root rights, nothing can be installed."
        # Otherwise it would ask again in the middle of the work.
        (while sleep 50; do sudo -n -v; done) >/dev/null 2>&1 &
        awake=$!
    fi
}
look_at_room() {
    memory=$(awk '/^MemTotal/ { print int($2 / 1024) }' /proc/meminfo)
    [ "$memory" -ge 1700 ] || tight="$tight
  Memory: $memory MiB. 2 GB are needed, 4 GB are better."
    for folder in "$base" /var/lib; do
        while [ ! -d "$folder" ]; do folder=$(dirname "$folder"); done
        free=$(df -Pm "$folder" | awk 'NR == 2 { print $4 }')
        [ "$free" -ge 6000 ] || tight="$tight
  Disk: $free MiB free at $folder. 6 GB are needed."
    done
    if command -v ss >/dev/null && [ -n "$(ss -Hltn 'sport = :7480')" ]; then
        stop "Another program uses port 7480, which Qubefabric needs for its web interface."
    fi
    [ -z "$tight" ] && return
    say "This server is small:$tight"
    say
    agrees "Try it nevertheless?" N || stop "Nothing was changed."
}

# --- Questions ---

ask_everything() {
    title "Your account"
    say "You are the first administrator. You will sign in to the web interface with a"
    say "passkey. In addition there is a personal key for emergencies, in a file that a"
    say "passphrase protects."
    say
    ask_name "Name of your account" admin
    account=$reply
    key=$base/$account.key
    if [ -e "$key" ]; then
        say "Your key from an earlier attempt is used: $key"
        ask_hidden "Its passphrase"
    else
        while :; do
            ask_hidden "New passphrase, at least 12 characters"
            passphrase=$reply
            [ "${#reply}" -ge 12 ] || { say "  That is too short."; continue; }
            ask_hidden "The same again"
            [ "$reply" = "$passphrase" ] && break
            say "  The two differ. Please try again."
        done
    fi
    passphrase=$reply

    title "Extras"
    say "A Cube can get a kernel of its own, which separates it better from the server"
    say "(label L2). That needs gVisor, a free program by Google. It comes from their"
    say "package source, which is added to this server for that."
    say
    gvisor=no
    agrees "Install gVisor?" Y && gvisor=yes
    say
    say "Two small Cubes make a good start: a web server, and a guest who wants to visit it"
    say "but is not allowed to yet. Their images are fetched from docker.io and"
    say "mirror.gcr.io. osv.dev is asked for known weaknesses of what is in them."
    say
    example=no
    agrees "Set up this example?" Y && example=yes

    chip=--without-chip
    protection="not available, this server has no security chip (TPM 2.0).
            After you have restored a backup of the whole server, removed accounts
            would be valid again"
    if [ -e /dev/tpmrm0 ]; then
        chip=''
        protection="a counter in the security chip notices it"
    fi
    title "What happens now"
    say "  Packages  from Debian:"
    say "$packages" | fold -s -w 66 | sed 's/^/            /'
    [ "$gvisor" = no ] || say "            from Google: runsc"
    say "  Files     $base, for you only"
    say "  Programs  are built on this server, which takes a few minutes"
    say "  Services  one entry in systemd. Data in /var/lib/qubefabric-prototype"
    say "  Network   no port is opened. The web interface only answers on this server,"
    say "            and you reach it through your SSH connection"
    say "  Reset     $protection"
    [ "$example" = no ] || say "  Example   the Cubes web and guest"
    say
    agrees "Begin?" Y || stop "Nothing was changed."
}

# --- The steps ---

packages="git rustup gcc libc6-dev libssl-dev pkg-config runc iproute2 nftables cryptsetup-bin e2fsprogs curl ca-certificates"

refresh_packages() {
    attempts=0
    # A new server often updates itself in its first minutes.
    until as_root apt-get update -q; do
        attempts=$((attempts + 1))
        [ "$attempts" -lt 6 ] || return 1
        sleep 10
    done
}
add_packages() {
    as_root env DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=a apt-get install -y -q \
        --no-install-recommends -o DPkg::Lock::Timeout=600 "$@"
}
get_packages() {
    # shellcheck disable=SC2086
    refresh_packages && add_packages $packages
}
get_source() {
    if [ ! -d "$source/.git" ]; then
        git clone -q --depth 1 --branch "$branch" "$origin" "$source"
        return
    fi
    if [ -n "$(git -C "$source" status --porcelain)" ]; then
        echo "somebody has changed files in $source. Please move them away first"
        return 1
    fi
    git -C "$source" fetch -q --depth 1 origin "$branch" && git -C "$source" reset -q --hard FETCH_HEAD
}
build() {
    # One compiler needs about 1 GB.
    jobs=$(awk '/^MemTotal/ { print int($2 / 1000000) }' /proc/meminfo)
    cores=$(nproc)
    [ "$jobs" -ge 1 ] || jobs=1
    [ "$jobs" -le "$cores" ] || jobs=$cores
    (cd "$source" && \
        RUSTUP_HOME=$base/tools/rustup CARGO_HOME=$base/tools/cargo \
        cargo build --workspace --release --locked --jobs "$jobs")
}
create_key() {
    printf '%s\n%s\n' "$passphrase" "$passphrase" | "$source/target/release/qf" account key "$key"
}
install_programs() {
    # shellcheck disable=SC2086
    printf 'yes\n' | as_root "$source/target/release/qf-setup" install "$account" "$base/$account.pub.pem" $chip
}
install_gvisor() {
    as_root curl -fsSL --proto '=https' --retry 3 -o /usr/share/keyrings/gvisor.asc https://gvisor.dev/archive.key &&
        echo "deb [arch=amd64 signed-by=/usr/share/keyrings/gvisor.asc] https://storage.googleapis.com/gvisor/releases release main" |
        as_root tee /etc/apt/sources.list.d/gvisor.list && refresh_packages && add_packages runsc
}
sign_in() {
    # In memory, and gone at the end. A session of your own is not touched.
    [ -n "$session" ] || session=$(mktemp -d /dev/shm/qubefabric.XXXXXX) || stop "There is no room in /dev/shm."
    attempts=0
    until printf '%s\n' "$passphrase" | qf login "$account" --key "$key" >>"$log" 2>&1; do
        attempts=$((attempts + 1))
        bad "sign in as $account: $(tail -n 1 "$log")"
        [ "$attempts" -lt 5 ] || stop "Please start this script again later."
        ask_hidden "Passphrase of $key"
        passphrase=$reply
    done
    good "sign in as $account"
}

# --- What the script does ---

# Not named like a command of the system: as root, the function would take its place.
set_up() {
    tight=''
    choose_folder
    look_at_room
    ask_everything
    make_folder
    title "Installing. You can lean back"
    must "packages from Debian" get_packages
    must "source code" get_source
    must "build, the longest step" build
    [ -e "$key" ] || must "your personal key" create_key
    if [ -n "$chip" ]; then
        must "Qubefabric" install_programs
    elif ! try "Qubefabric, with the security chip" install_programs; then
        tail -n 5 "$log" | sed 's/^/    /'
        agrees "Try it without the security chip?" Y || stop "Qubefabric is not installed."
        chip=--without-chip
        must "Qubefabric, without the security chip" install_programs
    fi
    [ "$gvisor" = no ] || try "gVisor for the label L2" install_gvisor ||
        say "        Everything else works without it. See docs/labels.md and $log"
    sign_in
    # shellcheck source=tools/example.sh
    . "$source/tools/example.sh"
    # shellcheck source=tools/browser.sh
    . "$source/tools/browser.sh"
    if [ "$example" = yes ] && ! try "example with two Cubes" set_up_example; then
        example=no
        tail -n 3 "$log" | sed 's/^/        /'
        say "        Everything else works without it."
    fi
    connect_browser
    farewell
}
update() {
    find_folder || choose_folder
    make_folder
    title "Updating"
    must "packages from Debian" get_packages
    must "source code" get_source
    must "build, the longest step" build
    say
    as_root "$source/target/release/qf-setup" update <&3 || stop "The update was not carried out."
}
another_browser() {
    find_folder || choose_folder
    ask_name "Name of your account" admin
    account=$reply
    ask "File with your personal key" "$base/$account.key"
    key=$reply
    [ -r "$key" ] || stop "There is no file $key."
    ask_hidden "Its passphrase"
    passphrase=$reply
    make_folder
    [ -e "$source/tools/browser.sh" ] || must "source code" get_source
    # shellcheck source=tools/browser.sh
    . "$source/tools/browser.sh"
    sign_in
    connect_browser
}
remove() {
    find_folder
    say
    as_root /usr/local/sbin/qf-setup remove <&3 || stop "Qubefabric was not removed."
    say
    say "Still there: the packages, and $base with your personal key."
    if [ "$(id -u)" = 0 ]; then sudo=''; else sudo='sudo '; fi
    say "If you do not need that folder any more: ${sudo}rm -rf $base"
}

main() {
    (: </dev/tty) 2>/dev/null || stop "This script asks questions, so it needs a terminal."
    exec 3</dev/tty
    trap leave EXIT
    trap interrupted INT TERM HUP
    title "Qubefabric"
    say "Runs applications in Cubes, each with a boundary of its own, and controls every"
    say "connection between them."
    say
    say "This is a prototype. Only use it on a server WITHOUT REAL DATA."
    say
    look_at_server
    if [ ! -e "$installed/installed-by-qf-setup" ]; then
        set_up
        return
    fi
    title "Qubefabric is installed on this server"
    say "  1  Update it to the latest version"
    say "  2  Connect another browser"
    say "  3  Remove it with all its data"
    say "  4  Nothing"
    say
    ask "What shall happen?" 4
    case $reply in
    1) update ;;
    2) another_browser ;;
    3) remove ;;
    *) say "Nothing was changed." ;;
    esac
}

main "$@"
exit
