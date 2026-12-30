#!/bin/sh
# Fetches the test images in a fixed version into the given folder.
set -eu
folder=$1

fetch() {
    skopeo copy --quiet "docker://docker.io/$2" "oci:$folder/$1:test"
}
fetch web "nginxinc/nginx-unprivileged@sha256:f5116ed4606f3eb015dd4a8e28cb9b351476dc0ad4bc6e9f93b19cec130cdf03"
fetch box "library/busybox@sha256:3c6ae8008e2c2eedd141725c30b20d9c36b026eb796688f88205845ef17aa213"
fetch postgres "library/postgres@sha256:8b91ad9fee480dd9c050dd82285299bd6922db2a7cf19afb00fdb936ec561ce5"
fetch envoy "envoyproxy/envoy@sha256:09ca6f2140a61ad8df11779a4a30d52b48433d444466328494f9188c9c35eded"
