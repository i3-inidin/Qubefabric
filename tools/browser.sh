# Leads a person to the web interface in their browser, with a new passkey.
# Included by install.sh, which signs in before.
# shellcheck shell=sh disable=SC2154

page=http://localhost:7480

tunnel() { # the command that leads from another computer to the web interface
    user=$(logname 2>/dev/null) || user=$(id -un)
    # shellcheck disable=SC2086
    set -- ${SSH_CONNECTION:-}
    address=${3:-$(hostname -I | cut -d ' ' -f 1)}
    port=''
    [ "${4:-22}" = 22 ] || port=" -p $4"
    printf 'ssh%s -L 7480:localhost:7480 %s@%s' "$port" "$user" "$address"
}
has_passkey() { qf whoami 2>/dev/null | awk -v name="$1" '$1 == "Passkey" && $2 == name { found = 1 } END { exit !found }'; }
connect_browser() {
    title "Your browser"
    ask_name "Name of the device with your browser, for example laptop" laptop
    device=$reply
    while has_passkey "$device"; do
        ask_name "There is a passkey of this name already. Another one" "$device-2"
        device=$reply
    done
    while :; do
        order role activate accounts >>"$log" 2>&1
        # The address is a secret and does not belong into the log.
        answer=$(order passkey add "$device" 2>&1)
        invitation=$(printf '%s' "$answer" | grep -o "$page/#invite=[0-9a-f]*")
        [ -n "$invitation" ] || stop "No passkey can be added: $answer"
        title "Now open Qubefabric in your browser"
        say "  1. On your own computer, open a second terminal, on Windows the PowerShell."
        say "     Enter this and leave the window open:"
        say
        say "       $(tunnel)"
        say
        say "     It is your usual SSH command with -L 7480:localhost:7480 added. If you sign in"
        say "     with another address or a key file, use those here as well."
        if as_root sshd -T 2>/dev/null | grep -qi '^allowtcpforwarding no'; then
            say
            say "     Your SSH server does not permit this yet. Set AllowTcpForwarding to local in"
            say "     /etc/ssh/sshd_config and reload it: systemctl reload ssh"
        fi
        say
        say "  2. Open this address in the browser there. It works once, for ten minutes:"
        say
        say "       $invitation"
        say
        say "  3. Choose \"Create passkey\" and confirm with your finger, face or PIN."
        say
        still "waiting for your passkey"
        attempts=0
        while [ "$attempts" -lt 300 ]; do
            if has_passkey "$device"; then
                calm
                good "the passkey $device works"
                return
            fi
            attempts=$((attempts + 1))
            sleep 2
        done
        calm
        say
        agrees "The address is not valid any more. Show a new one?" Y || return
    done
}
farewell() {
    title "Qubefabric is ready"
    say "  Open it      $page"
    say "               as long as this runs on your computer:"
    say "               $(tunnel)"
    if [ "$example" = yes ]; then
        say
        say "  Try this     Cubes, guest: its output says \"no answer\", because nobody has"
        say "               allowed the visit. Connections: allow guest to reach web at port"
        say "               8080. Look at guest again: now it gets the page."
    fi
    say
    say "  Your key     $key"
    say "               Copy it to a safe place. With its passphrase it lets you in if you"
    say "               lose your passkey."
    say
    say "  Later        sh $source/install.sh"
    say "               updates Qubefabric, connects another browser or removes everything"
    say
    say "  Guides       $source/docs"
    say
}
