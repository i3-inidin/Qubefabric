# Websites with certificates. Continues where internet.sh has ended.
# shellcheck shell=sh disable=SC2154

ca() { # ca <file> <days> <names...>: a certificate from an authority made for these tests
    file=$work/$1
    days=$2
    shift 2
    names=$(for name in "$@"; do printf 'DNS:%s,' "$name"; done)
    openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/CN=$1" \
        -addext "subjectAltName=${names%,}" -keyout "$file.key" -out "$file.csr" 2>/dev/null
    openssl x509 -req -in "$file.csr" -CA "$work/ca.pem" -CAkey "$work/ca.key" -days "$days" \
        -copy_extensions copyall -out "$file.pem" 2>/dev/null
    chmod 644 "$file.key"
}
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/O=Authority for tests" \
    -days 30 -keyout "$work/ca.key" -out "$work/ca.pem" 2>/dev/null
ca www 80 www.example.org
ca blog 80 "*.example.org"
ca next 90 www.example.org
site() { # site <name> <curl arguments...>: a visitor of this website
    name=$1
    shift
    visit --cacert "$work/ca.pem" --resolve "$name:443:$here_is" --resolve "$name:80:$here_is" "$@"
}
serves() { site "$1" "https://$1/" | grep -q "$2"; }
serial() { # serial <name>: number of the certificate a visitor gets
    outside openssl s_client -connect "$here_is:443" -servername "$1" </dev/null 2>/dev/null |
        openssl x509 -noout -serial
}
of_file() { openssl x509 -noout -serial -in "$work/$1.pem"; }
sites() { qf site list 2>&1 | grep -q -- "$1"; }

echo "A website"
manifest web null
check "the pages are there" start web web
accept envoy "$work/operator.pem" --offline >/dev/null
manifest envoy null
jq '.memoryMib = 256' "$work/envoy.json" >"$work/ingress.json"
refuses "a certificate for another name is refused" 1 qf site add shop.example.net --to web:8080 \
    --certificate "$work/www.pem" --key "$work/www.key"
check "the reason is named" grep -q "not made for shop.example.net" "$work/answer"
refuses "a key that does not belong to it as well" 1 qf site add www.example.org --to web:8080 \
    --certificate "$work/www.pem" --key "$work/blog.key"
check "it is published" qf site add www.example.org --to web:8080 \
    --certificate "$work/www.pem" --key "$work/www.key"
cp "$work/check" "$work/shown"
check "the preview names the authority" grep -q "certificate from Authority for tests, valid until 20" "$work/shown"
check "that nobody receives the visitors yet is said" grep -q "a Cube with the name ingress, which receives the visitors" "$work/shown"
check "the Cube that receives them starts" qf cube start ingress --manifest "$work/ingress.json" --images "$images/envoy"
check "a visitor gets the pages" patiently serves www.example.org nginx
check "over HTTP/2" test "$(site www.example.org -o /dev/null -w '%{http_version}' https://www.example.org/)" = 2
pq() { site www.example.org --curves X25519MLKEM768 -o /dev/null https://www.example.org/; }
check "with a key exchange that withstands quantum computers" pq
older() { site www.example.org --tls-max 1.2 -o /dev/null https://www.example.org/; }
refuses "older encryption is refused" 35 older
check "without encryption they are sent on" test \
    "$(site www.example.org -o /dev/null -w '%{http_code} %{redirect_url}' http://www.example.org/x)" = "301 https://www.example.org/x"
stranger() { ! site other.example.org -o /dev/null https://other.example.org/; }
check "another name gets nothing" stranger
site www.example.org -o /dev/null -H "X-Forwarded-For: 192.0.2.77" https://www.example.org/
forged() { qf cube log web 2>&1 | grep -q "192.0.2.77"; }
known() { qf cube log web 2>&1 | grep -q "\"$shop\""; }
check "the pages learn the address of the visitor" eventually known
refuses "a visitor cannot bring another one along" 1 forged
# As browsers do if one certificate is valid for both names.
check "for another name a new connection is needed" test \
    "$(site www.example.org -o /dev/null -w '%{http_code}' -H 'Host: blog.example.org' https://www.example.org/)" = 421
recorded() { qf cube log ingress 2>&1 | grep -q "$shop 200 GET www.example.org /"; }
check "the visit is recorded" patiently recorded
check "it is listed" sites "https://www.example.org -> web:8080  certificate valid for 79 more days"
check "the status names it" says web "shows https://www.example.org, reachable for ingress on port 8080"

echo "Changes without an interruption"
check "a second website starts" shell box "mkdir /tmp/pages; echo another page >/tmp/pages/index.html; httpd -p 8000 -h /tmp/pages; trap 'exit 0' TERM; while :; do sleep 1; done"
outside curl -s --cacert "$work/ca.pem" --resolve "www.example.org:443:$here_is" --max-time 60 \
    --limit-rate 20k -o "$work/large" "https://www.example.org/?[1-400]" &
visitor=$!
check "it is published" qf site add blog.example.org --to box:8000 \
    --certificate "$work/blog.pem" --key "$work/blog.key"
check "it works" patiently serves blog.example.org "another page"
check "the first one still does" serves www.example.org nginx
check "the certificate is replaced" qf site certificate www.example.org \
    --certificate "$work/next.pem" --key "$work/next.key"
renewed() { [ "$(serial www.example.org)" = "$(of_file next)" ]; }
check "new visitors get the new one" patiently renewed
check "the other website keeps its own" test "$(serial blog.example.org)" = "$(of_file blog)"
check "a visitor of the first one noticed nothing" wait "$visitor"
private_key() { grep -rlF "$(sed -n 2p "$work/next.key")" /var/lib/qubefabric-prototype /run/qubefabric-prototype; }
private_key >"$work/places" 2>/dev/null
check "its private key lies in no Cube" sh -c "! grep '/cubes/' '$work/places'"
check "the Cube that receives visitors stops" qf cube stop ingress
check "it starts again" qf cube start ingress --manifest "$work/ingress.json" --images "$images/envoy"
check "both websites are there" patiently serves www.example.org nginx
check "the second one as well" patiently serves blog.example.org "another page"

echo "How a website treats its visitors"
answers() { # answers <code> <curl arguments...>: what a visitor of the first website gets
    want=$1
    shift
    got=$(site www.example.org -o /dev/null -w '%{http_code}' "$@")
    echo "the answer was $got"
    [ "$got" = "$want" ]
}
change() { qf site change www.example.org "$@"; }
first=https://www.example.org
check "a path comes from another Cube" change --paths /other=box:8000/
check "the preview names both ways" grep -q "^Paths     /other=box:8000/" "$work/check"
from_box() { site www.example.org "$first$1" | grep -q "another page"; }
check "its pages are there" patiently from_box /other/index.html
check "also without a slash" from_box /other
check "the other pages stay" serves www.example.org nginx
check "a similar path is no part of it" answers 404 "$first/others"
check "somebody from elsewhere is kept out" change --from 198.51.100.0/24
check "they are" patiently answers 403 "$first/"
check "their network gets in" change --from "$shop/24" --login on
check "without a password nobody does" patiently answers 403 "$first/"
visitor_gets_in() { printf 'correct horse\nyes\n%s\n' "$passphrase" | person site visitor www.example.org anna; }
refuses "a short password is refused" 1 sh -c "printf 'short\n' | runuser -u tester -- env XDG_RUNTIME_DIR='$work/session' '$bin/qf' site visitor www.example.org anna"
check "somebody gets one" visitor_gets_in
check "the others are asked for it" patiently answers 401 "$first/"
check "a wrong one does not help" answers 401 -u anna:wrong "$first/"
check "the right one does" answers 200 -u "anna:correct horse" "$first/"
check "the password lies in no Cube with pages" sh -c "! grep -rqs 'correct horse' /var/lib/qubefabric-prototype"
check "they are removed" qf site visitor www.example.org anna --remove
check "and do not get in any more" patiently answers 403 -u "anna:correct horse" "$first/"
check "everybody gets in again, with small uploads" change --from "" --login off --upload 1 --paths ""
check "they do" patiently answers 200 "$first/"
head -c 2000000 /dev/zero >"$work/upload"
check "a large upload is refused" answers 413 --data-binary "@$work/upload" "$first/"
check "one without a size as well" answers 411 --http1.1 -H "Transfer-Encoding: chunked" --data-binary "@$here/run.sh" "$first/"
check "a small one is not" answers 405 --data-binary "@$here/run.sh" "$first/"
check "browsers are told to stay encrypted" change --upload any --strict on
strict() { site www.example.org -D - -o /dev/null "$first/" | grep -qi "^strict-transport-security: max-age=31536000"; }
check "they are" patiently strict
check "everybody is sent on" change --onward blog.example.org
sent_on() { [ "$(site www.example.org -o /dev/null -w '%{redirect_url}' "$first/x?y")" = "https://blog.example.org/x?y" ]; }
check "they are" patiently sent_on
check "the pages are shown again" change --onward none --strict off
check "everything is as before" patiently serves www.example.org nginx
refuses "then there is nothing to change" 1 change --strict off

. "$here/certificates.sh"

echo "The end of a website"
check "it is removed" qf site remove www.example.org
gone() { ! site www.example.org -o /dev/null https://www.example.org/; }
check "nobody gets it any more" patiently gone
check "the other one still works" serves blog.example.org "another page"
check "the last one is removed" qf site remove blog.example.org
check "the ports are closed" sh -c "! ss -Hltn 'sport = 443 or sport = 80' | grep ."
check "no certificate is left" sh -c "! ls /var/lib/qubefabric-prototype/sites | grep -v lock"
for name in ingress web box; do
    check "$name stops" qf cube stop "$name"
done
