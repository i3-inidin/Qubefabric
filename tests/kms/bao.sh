# A key management service (OpenBao) in a container of its own, for tests. It
# stands for a KMS on another computer. Included by other scripts.
# shellcheck shell=sh disable=SC2154

# 2.7.4
bao_image=openbao/openbao@sha256:6e7c059d654591ae0bc342e9d86d7f8e8c63ecc3353d1b7ea9087da302969908

bao() { # bao <words...>: as administrator of the KMS
    docker exec -i -e BAO_ADDR=https://127.0.0.1:8200 -e BAO_CACERT=/kms/ca.pem \
        -e BAO_TOKEN="$(cat "$kms/token" 2>/dev/null)" kms bao "$@"
}
kms_certificate() { # kms_certificate: a new authority, and a certificate from it
    (
        cd "$kms" || exit 1
        openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 30 \
            -subj "/CN=test authority" -keyout ca.key -out ca.pem
        openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
            -subj "/CN=kms" -keyout kms.key -out kms.csr
        # 10.0.2.2 is this machine, as seen from the virtual one.
        printf 'subjectAltName=IP:127.0.0.1,IP:10.0.2.2,DNS:localhost\n' >names
        openssl x509 -req -in kms.csr -CA ca.pem -CAkey ca.key -days 30 -extfile names -out kms.pem
        chmod a+r kms.key
    ) >>"$kms/log" 2>&1
}
kms_renew() { # kms_renew: the running KMS uses a certificate from another authority
    kms_certificate
    docker kill -s HUP kms >>"$kms/log" 2>&1
}
kms_start() { # kms_start: listens on port 8200 of this machine
    mkdir -p "$kms"
    kms_certificate
    (
        cd "$kms" || exit 1
        cat >config.hcl <<END
storage "inmem" {}
listener "tcp" {
  address = "0.0.0.0:8200"
  tls_cert_file = "/kms/kms.pem"
  tls_key_file = "/kms/kms.key"
}
END
        chmod -R a+rX .
    ) >>"$kms/log" 2>&1
    docker run -d --name kms -p 127.0.0.1:8200:8200 -v "$kms:/kms:ro" --entrypoint bao \
        "$bao_image" server -config=/kms/config.hcl >>"$kms/log" 2>&1
    for _ in $(seq 50); do
        bao operator init -key-shares=1 -key-threshold=1 -format=json >"$kms/init" 2>>"$kms/log" && break
        sleep 0.2
    done
    jq -r .root_token "$kms/init" >"$kms/token"
    kms_unseal
    bao secrets enable transit >>"$kms/log" 2>&1
    bao auth enable cert >>"$kms/log" 2>&1
}
kms_key() { # kms_key <name>: a key, and the right to use nothing but this key
    bao write -f "transit/keys/$1" >>"$kms/log" 2>&1
    printf 'path "transit/encrypt/%s" { capabilities = ["update"] }
path "transit/decrypt/%s" { capabilities = ["update"] }\n' "$1" "$1" |
        bao policy write "$1" - >>"$kms/log" 2>&1
}
kms_accept() { # kms_accept <certificate file> <key names, separated by commas>
    bao write auth/cert/certs/server certificate="$(cat "$1")" token_policies="$2" \
        token_ttl=60s >>"$kms/log" 2>&1
}
kms_block() { bao delete auth/cert/certs/server >>"$kms/log" 2>&1; }
kms_seal() { bao operator seal >>"$kms/log" 2>&1; }
kms_unseal() { bao operator unseal "$(jq -r '.unseal_keys_b64[0]' "$kms/init")" >>"$kms/log" 2>&1; }
