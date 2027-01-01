# What install.sh does with an installed Qubefabric. Included by it.
# shellcheck shell=sh disable=SC2034,SC2154

update() {
    title "Updating"
    must "packages from Debian" get_packages
    must "source code" get_source
    must "build, the longest step" build
    say
    as_root "$source/target/release/qf-setup" update <&3 || stop "The update was not carried out."
    try "updates in the web interface" remember_source
    # The source code may have brought newer ones.
    load_tools
    offer_address
}
offer_address() {
    has_address && return
    say
    say "The web interface is only reached through a tunnel at the moment."
    agrees "Open it to the internet now?" Y || return 0
    ask_address
    [ -z "$address" ] || change_address
}
enter() { # signs in later than at the installation
    ask_name "Name of your account" admin
    account=$reply
    ask "File with your personal key" "$base/$account.key"
    key=$reply
    [ -r "$key" ] || stop "There is no file $key."
    ask_hidden "Its passphrase"
    passphrase=$reply
    sign_in
}
another_browser() {
    enter
    present_address
    connect_browser
}
change_address() {
    enter
    open_address
    # Passkeys belong to one name, so a new one needs a new passkey.
    [ -z "$address" ] || connect_browser
}
remove() {
    say
    as_root /usr/local/sbin/qf-setup remove <&3 || stop "Qubefabric was not removed."
    [ ! -s "$base/firewall" ] || try "firewall as it was before" close_firewall
    say
    say "Still there: the packages, and $base with your personal key."
    if [ "$(id -u)" = 0 ]; then sudo=''; else sudo='sudo '; fi
    say "If you do not need that folder any more: ${sudo}rm -rf $base"
}
