#!/bin/sh
# One part of the test inside the virtual machine. Called by vm.sh as root.
set -u
home=/home/admin
cd "$home/test" || exit 1
. ./lib.sh

case $1 in
chip)
    . ./chip.sh
    ;;
install)
    echo "== Installation"
    refuses "an ordinary user cannot install" runuser -u admin -- ./qf-setup install anna "$public"
    refuses "nothing happens without a confirmation" setup no install anna "$public"
    check "the preview names the entry in systemd" names qubefabric-prototype.service
    check "the preview names the security chip" names "counter in the security chip"
    check "the preview knows the system" names "Debian GNU/Linux 13"
    check "nothing was changed so far" unchanged

    echo "# something else" >"$unit"
    refuses "a foreign service of the same name is in the way" setup yes install anna "$public"
    check "it is named" names "$unit"
    check "it was not touched" grep -qx "# something else" "$unit"
    refuses "removal does not touch it either" setup yes remove
    check "it is still there" test -f "$unit"
    rm "$unit"

    mv /usr/sbin/runc /usr/sbin/runc.away
    refuses "a missing package is noticed" setup yes install anna "$public"
    check "it is named" names "apt install runc"
    mv /usr/sbin/runc.away /usr/sbin/runc

    foreign="/var/lib/qubefabric-prototype /run/qubefabric-prototype"
    for folder in $foreign; do
        mkdir "$folder"
        echo "not ours" >"$folder/file"
    done
    refuses "foreign folders are in the way" setup yes install anna "$public"
    refuses "removal does not take them for an installation" setup yes remove
    for folder in $foreign; do
        check "$folder is untouched" grep -qx "not ours" "$folder/file"
        rm -r "$folder"
    done

    # Fails in the middle: this service ends at once.
    mv qf-local /var/tmp/qf-local
    printf '#!/bin/sh\nexit 1\n' >qf-local
    chmod 755 qf-local
    refuses "a failed installation is reported" setup yes install anna "$public"
    check "it was removed again" names "Everything was removed again"
    check "nothing is left of it" unchanged
    check "not even in the security chip" chip absent

    # Its last file does not fit on the disk any more.
    mount -t tmpfs -o size=4k none /etc/systemd/system
    dd if=/dev/zero of=/etc/systemd/system/filler bs=4096 count=1 2>/dev/null
    refuses "a full disk is reported" setup yes install anna "$public"
    check "it was removed again" names "Everything was removed again"
    check "no half entry stays in systemd" test ! -e "$unit"
    umount /etc/systemd/system
    check "nothing is left of it" unchanged

    # The preview promised a protection that the service does not get.
    printf '#!/bin/sh\nexec /var/tmp/qf-local\n' >qf-local
    refuses "a missing protection is no success" setup yes install anna "$public"
    check "the reason is named" names "promised protection is missing"
    check "it was removed again" names "Everything was removed again"
    mv /var/tmp/qf-local qf-local
    mv /dev/tpmrm0 /dev/away
    refuses "without a security chip it needs a decision" setup yes install anna "$public"
    check "the way is named" names "--without-chip"
    mv /dev/away /dev/tpmrm0

    check "one command installs" setup yes install anna "$public"
    refuses "installing twice is refused" setup yes install anna "$public"
    check "all services are running" eventually all_services
    check "nobody else can sign in with their numbers" sh -c "! grep -q 21474 /etc/passwd"
    check "no port was opened to the network" \
        sh -c "! ss -Hlntup | grep qf- | grep -vE '(127.0.0.1|\[::1\]):7480 '"
    check "the administrator signs in without root rights" login
    check "the server notices a reset" server "a counter in the security chip"
    qf audit >/tmp/output 2>&1
    check "the audit names the installation and the administrator" names "root  install  account anna  done"
    ;;
cube)
    echo "== A web server as a Cube"
    digest=$(jq -r '.manifests[0].digest' images/web/index.json)
    jq -n --arg image "$digest" '{ version: 1, label: "L1", image: $image, command: null,
        memoryMib: 64, cpuPercent: 100, processes: 64,
        writable: [{ path: "/tmp", sizeMib: 32 }], stopTimeoutSeconds: 5 }' >web.json
    chmod -R a+rX "$home" .
    check "a key for images is created" qf image key "$home/images.pem"
    check "a role is activated" qf role activate image-trust
    check "another one as well" qf role activate operation
    refuses "without a trusted key nothing starts" \
        qf cube start web --manifest "$PWD/web.json" --images "$PWD/images/web"
    check "the key is trusted" qf image trust "$home/images.pub.pem"
    chown -R admin images
    check "the image is signed" qf image sign "$PWD/images/web" --key "$home/images.pem" \
        --source "docker.io, test image" --offline
    check "the Cube starts" qf cube start web --manifest "$PWD/web.json" --images "$PWD/images/web"
    check "it is running" says web "State     running"
    pid=$(jq -r .phase.pid /var/lib/qubefabric-prototype/cubes/web/state.json)
    answers() { nsenter -t "$pid" -n curl -fsS -o /dev/null http://127.0.0.1:8080/; }
    check "it answers" eventually answers
    limit() { [ "$(cat /sys/fs/cgroup/qubefabric-prototype/web-1/memory.max)" = 67108864 ]; }
    check "its memory is limited" limit
    systemctl daemon-reload
    check "the limit survives a change of other services" limit

    check "a role for connections is activated" qf role activate connections
    check "a connection is allowed" qf connection allow --from web --to late --port 8080
    check "its preview says that the other Cube does not exist yet" names "no Cube late has ever been started"

    qf kms certificate >"$home/server.pem"
    check "the access to the KMS is bound to the chip" grep -q sealed /var/lib/qubefabric-prototype/kms/server.json

    echo "== The services fail"
    pkill -KILL -x qf-audit
    check "a service that ends is started again" eventually all_services
    pkill -KILL -x qf-host
    check "all of them are started again" eventually all_services
    check "the Cube has not noticed" answers
    check "the administrator signs in again" login
    qf cube status web >/tmp/output 2>&1
    check "the Cube is still watched" missing nobody
    qf audit >/tmp/output 2>&1
    check "the audit has no gap" names "entries, complete"
    ;;
database)
    echo "== A database with a volume"
    qf role activate keys >/dev/null
    qf role activate operation >/dev/null
    check "the server is connected to a KMS" qf kms set --address https://10.0.2.2:8200 \
        --certificate "$home/ca.pem" --key server
    check "the preview says that the access is bound to the chip" names "bound to the security chip"
    check "the image is signed" qf image sign "$PWD/images/postgres" --key "$home/images.pem" \
        --source "docker.io, test image" --offline
    digest=$(jq -r '.manifests[0].digest' images/postgres/index.json)
    jq -n --arg image "$digest" '{ version: 1, label: "L1", image: $image, user: "postgres",
        command: ["/bin/sh", "-c", "POSTGRES_PASSWORD=test exec docker-entrypoint.sh postgres"],
        memoryMib: 256, cpuPercent: 100, processes: 64, stopTimeoutSeconds: 30,
        writable: [{ path: "/tmp", sizeMib: 32 }, { path: "/var/run/postgresql", sizeMib: 1 }],
        volumes: [{ name: "data", path: "/var/lib/postgresql", sizeMib: 512 }] }' >db.json
    chmod a+r db.json
    check "it starts" qf cube start db --manifest "$PWD/db.json" --images "$PWD/images/postgres"
    check "it is ready" patiently ask "select 1"
    check "it remembers something" ask "create table notes (text text); insert into notes values ('kept')"
    ;;
continued)
    check "once the KMS is ready, the database starts by itself" patiently remembers
    check "it is a new run" says db "Instance  db-2"
    qf cube log db --last 1000 >/tmp/output 2>&1
    check "it had finished its work before the restart" names "database system is shut down"
    check "a role is activated" qf role activate operation
    check "it stops" qf cube stop db
    check "its volume is closed" sh -c "! ls /dev/mapper/qubefabric* 2>/dev/null"
    ;;
restarted)
    check "all services are running" eventually all_services
    check "the administrator signs in" login
    check "the Cube runs again, without anybody ordering it" eventually says web "State     running"
    check "it is a new run" says web "Instance  web-2"
    check "the database waits for the KMS" eventually says db "Waiting   .*sealed or not ready"
    qf cube log web >/tmp/output 2>&1
    check "its earlier output is still there" names "^--- web-1, "
    check "its program had finished in order" names "exiting"
    qf audit >/tmp/output 2>&1
    check "the audit names the start" names "server  start-again  cube web  done  as web-2"
    qf image trusted >/tmp/output 2>&1
    check "the trusted key is still known" missing "no key is trusted"
    qf connection list >/tmp/output 2>&1
    check "the permitted connection as well" names "web -> late:8080"
    check "a role is activated" qf role activate operation

    echo "== Another Cube starts while a removal waits for its confirmation"
    mkfifo /var/tmp/answer
    ./qf-setup remove </var/tmp/answer >/var/tmp/removal 2>&1 &
    removal=$!
    exec 9>/var/tmp/answer
    check "the removal waits" eventually grep -q "Type yes" /var/tmp/removal
    check "another Cube starts" qf cube start late --manifest "$PWD/web.json" --images "$PWD/images/web"
    echo yes >&9
    exec 9>&-
    refuses "the removal is refused" wait "$removal"
    check "the new Cube is named" grep -q "late-1 has started since" /var/tmp/removal
    check "nothing was deleted" grep -q "Nothing was deleted" /var/tmp/removal
    rm /var/tmp/answer /var/tmp/removal
    check "the services are running again" eventually all_services
    check "the administrator signs in" login
    check "the first Cube continues" says web "State     running"
    check "the new Cube continues" says late "State     running"
    check "a role is activated" qf role activate operation
    check "the new Cube stops" qf cube stop late

    echo "== A Cube ends while nobody watches it"
    jq ".restart = false" web.json >once.json
    chmod a+r once.json
    check "it starts" qf cube start lost --manifest "$PWD/once.json" --images "$PWD/images/web"
    pkill -KILL -f 'qf-runtime supervise lost'
    kill -KILL "$(jq -r .phase.pid /var/lib/qubefabric-prototype/cubes/lost/state.json)"
    check "its end is not made up" eventually says lost "the reason was not observed"
    check "its resource group stays behind" test -d /sys/fs/cgroup/qubefabric-prototype/lost-1
    ;;
reset)
    echo "== An older state is brought back"
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/CN=www.example.org" \
        -addext "subjectAltName=DNS:www.example.org" -days 30 -keyout "$home/site.key" -out "$home/site.pem" 2>/dev/null
    chmod a+r "$home/site.key"
    qf role activate internet >/dev/null
    check "a website is published" qf site add www.example.org --to web:8080 \
        --certificate "$home/site.pem" --key "$home/site.key"
    cp -p "$state" /root/backup.json
    qf role activate image-trust >/dev/null
    name=$(qf image trusted)
    check "a key is no longer trusted" qf image distrust "$name"
    systemctl stop qubefabric-prototype
    check "the Cube continues without the services" sh -c "pgrep -f '[q]f-runtime supervise web'"
    cp -p /root/backup.json "$state"
    systemctl start qubefabric-prototype
    refuses "nobody gets in with the older state" login
    check "the reason is named" names "not the last confirmed one"
    keys=/var/lib/qubefabric-prototype/sites
    check "the private key of the website is still there" sh -c "ls $keys | grep -v lock"
    refuses "without a confirmation nothing changes" setup no start-over anna "$home/anna.pub.pem"
    # As if it had been bound to a security chip that is gone.
    echo broken >/var/lib/qubefabric-prototype/kms/server.json
    check "root starts over" setup yes start-over anna "$home/anna.pub.pem"
    check "an access to the KMS that is lost is replaced" names "A new one was created"
    check "and the private key is gone" sh -c "! ls $keys | grep -v lock"
    check "the administrator signs in" login
    qf image trusted >/tmp/output 2>&1
    check "the old key does not come back" names "no key is trusted"
    qf connection list >/tmp/output 2>&1
    check "nor does the old permission" names "no connection is allowed"
    qf connection log web >/tmp/output 2>&1
    check "the running Cube has lost its rights" lost_rights
    check "the reset is still noticed" server "a counter in the security chip"
    rm /root/backup.json
    ;;
remove)
    echo "== Removal"
    refuses "nothing happens without a confirmation" setup no remove
    check "the preview names the running Cube" names "Cubes     web-"
    check "it is still running" says web "State     running"
    blind() { # sees everything except the start time of the running Cube
        pid=$(jq -r .phase.pid /var/lib/qubefabric-prototype/cubes/web/state.json)
        unshare --mount sh -c 'mount -t tmpfs none "/proc/$1" && echo yes | ./qf-setup remove' sh "$pid"
    }
    refuses "a Cube that cannot be recognized prevents the removal" blind
    check "nothing was deleted" names "Nothing was deleted"
    check "the services are running again" eventually all_services
    check "the administrator signs in" login
    check "the Cube continues" says web "State     running"

    # A foreign file next to the programs belongs to somebody else.
    echo "not ours" >/opt/qubefabric-prototype/file
    check "one command removes everything" sh -c "echo yes | /usr/local/sbin/qf-setup remove"
    check "no process is left" sh -c "! pgrep qf- && ! pgrep nginx"
    check "no resource group is left" sh -c "! ls -d /sys/fs/cgroup/qubefabric*"
    check "nothing is left in the memory of the server" sh -c "! ls -d /run/qubefabric*"
    check "a foreign file stays" grep -qx "not ours" /opt/qubefabric-prototype/file
    rm -r /opt/qubefabric-prototype
    check "the disk is as it was before" unchanged
    check "the place in the security chip is free" chip absent
    refuses "removing twice is refused" setup yes remove
    ;;
removed)
    echo "== After another restart"
    check "the disk is as it was before" unchanged
    check "nothing of Qubefabric is running" sh -c "! pgrep qf-"
    ;;
esac
exit "$failed"
