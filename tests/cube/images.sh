#!/bin/sh
# Fetches the two test images in a fixed version into the given folder.
set -eu
folder=$1

fetch() {
    skopeo copy --quiet "docker://docker.io/$2" "oci:$folder/$1:test"
}
fetch web "nginxinc/nginx-unprivileged@sha256:f5116ed4606f3eb015dd4a8e28cb9b351476dc0ad4bc6e9f93b19cec130cdf03"
fetch box "library/busybox@sha256:3c6ae8008e2c2eedd141725c30b20d9c36b026eb796688f88205845ef17aa213"
