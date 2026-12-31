#!/bin/sh
# Fetches the test images in a fixed version into the given folder. With the word
# "tests" after it also a program that plays an authority for certificates, and gVisor.
set -eu
folder=$1

fetch() {
    skopeo copy --quiet "docker://docker.io/$2" "oci:$folder/$1:test"
}
fetch web "nginxinc/nginx-unprivileged@sha256:f5116ed4606f3eb015dd4a8e28cb9b351476dc0ad4bc6e9f93b19cec130cdf03"
fetch box "library/busybox@sha256:3c6ae8008e2c2eedd141725c30b20d9c36b026eb796688f88205845ef17aa213"
fetch postgres "library/postgres@sha256:8b91ad9fee480dd9c050dd82285299bd6922db2a7cf19afb00fdb936ec561ce5"
fetch envoy "envoyproxy/envoy@sha256:09ca6f2140a61ad8df11779a4a30d52b48433d444466328494f9188c9c35eded"
# Everything else is only needed by tests/cube/run.sh.
[ "${2:-}" = tests ] || exit 0
mkdir "$folder/authority"
curl -fsSL --proto '=https' --retry 3 -o "$folder/authority/pebble.tar.gz" \
    https://github.com/letsencrypt/pebble/releases/download/v2.8.0/pebble-linux-amd64.tar.gz
echo "34595d915bbc2fc827affb3f58593034824df57e95353b031c8d5185724485ce  $folder/authority/pebble.tar.gz" |
    sha256sum --check --quiet
tar -xzf "$folder/authority/pebble.tar.gz" -C "$folder/authority" --strip-components 3 \
    pebble-linux-amd64/linux/amd64/pebble
mkdir "$folder/kernel"
curl -fsSL --proto '=https' --retry 3 -o "$folder/kernel/runsc.deb" \
    https://storage.googleapis.com/gvisor/releases/pool/20261229.0/binary-amd64/runsc.deb
echo "8055d070336022be770d6a24916b0528c381ca7a1210f7bfb23912384e274ae5  $folder/kernel/runsc.deb" |
    sha256sum --check --quiet
dpkg-deb -x "$folder/kernel/runsc.deb" "$folder/kernel"
chmod 755 "$folder/authority/pebble" "$folder/kernel/usr/bin/runsc"
