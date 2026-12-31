# Two Cubes to begin with: a web server, and a guest who is not allowed to visit it yet.
# Included by install.sh, which signs in before.
# shellcheck shell=sh disable=SC2154

# Fixed versions, the same that the tests use.
web_image=docker.io/nginxinc/nginx-unprivileged@sha256:f5116ed4606f3eb015dd4a8e28cb9b351476dc0ad4bc6e9f93b19cec130cdf03
guest_image=mirror.gcr.io/library/busybox@sha256:3c6ae8008e2c2eedd141725c30b20d9c36b026eb796688f88205845ef17aa213

fetch_image() { # fetch_image <name>: leaves $image and $folder
    order image fetch "$1" || return 1
    while qf image list | grep -q '^fetching'; do sleep 2; done
    qf image list >"$session/images" || return 1
    if grep -F "${1##*@} was not fetched" "$session/images"; then return 1; fi
    grep -F -A 3 "@${1##*@}" "$session/images" >"$session/image" || return 1
    image=$(sed -n 's/^  Image   //p' "$session/image")
    folder=$(sed -n 's/^  Folder  //p' "$session/image")
    order image accept "$image"
}
set_up_example() {
    mkdir -p "$base/example"
    order role activate operation && order role activate image-trust || return 1
    fetch_image "$web_image" || return 1
    cat >"$base/example/web.json" <<END
{
  "version": 1,
  "label": "L1",
  "image": "$image",
  "memoryMib": 64,
  "cpuPercent": 100,
  "processes": 64,
  "writable": [{ "path": "/tmp", "sizeMib": 32 }],
  "stopTimeoutSeconds": 10
}
END
    order cube start web --manifest "$base/example/web.json" --images "$folder" || return 1
    fetch_image "$guest_image" || return 1
    cat >"$base/example/guest.json" <<END
{
  "version": 1,
  "label": "L1",
  "image": "$image",
  "command": ["/bin/sh", "-c",
    "trap exit TERM; while true; do wget -T 3 -qO- http://web:8080/ | grep title || echo no answer; sleep 5; done"],
  "memoryMib": 32,
  "cpuPercent": 50,
  "processes": 16,
  "stopTimeoutSeconds": 15
}
END
    order cube start guest --manifest "$base/example/guest.json" --images "$folder"
}
