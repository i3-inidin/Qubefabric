# Ways to and from the internet. A second network on this computer plays the
# internet. Included by run.sh.
# shellcheck shell=sh disable=SC2154

here_is=203.0.113.1
shop=203.0.113.2
other_shop=203.0.113.3
six=fd00:113::1
near=10.77.0.2
long=2001:db8:113::2
ip netns add outside
ip link add qf-test type veth peer name eth0 netns outside
ip address add "$here_is/24" dev qf-test
ip address add "$six/64" dev qf-test nodad
ip address add 10.77.0.1/24 dev qf-test
ip address add 2001:db8:113::1/64 dev qf-test nodad
ip link set qf-test up
outside() { ip netns exec outside "$@"; }
outside ip address add "$shop/24" dev eth0
outside ip address add "$other_shop/24" dev eth0
outside ip address add fd00:113::2/64 dev eth0 nodad
outside ip address add "$near/24" dev eth0
outside ip address add "$long/64" dev eth0 nodad
outside ip link set eth0 up
outside ip link set lo up
outside python3 "$here/outside.py" "$shop" "$other_shop" "$near" "$long" >"$work/outside" 2>&1 &
eventually grep -q ready "$work/outside"
echo "nameserver $shop" >"$work/resolv.conf"
mount --bind "$work/resolv.conf" "$(readlink -f /etc/resolv.conf)"

within() { # within <name> <command...>: like a program in this Cube
    target=$(pid "$1")
    shift
    nsenter --target "$target" --all --setuid 0 --setgid 0 "$@"
}
fetch() { within "$1" wget -T 5 -q -O - "$2"; }
gets() { fetch "$1" "$2" | grep -q "$3"; }
noted() { qf internet log 2>&1 | grep -q -- "$1"; }
noted_in() { qf connection log "$1" 2>&1 | grep -q -- "$2"; }
visit() { outside curl -s --max-time 5 "$@"; }
gateway() { pgrep -x qf-gateway; }
no_visit() { ! visit -o /dev/null "http://$here_is:$1/"; }
qf role activate internet >/dev/null
waiting='trap "exit 0" TERM; while :; do sleep 1; done'

echo "The gateway"
check "it is running" eventually gateway
server_says() { qf server 2>&1 | grep -q "$1"; }
check "the server says so" server_says "the gateway is there"
check "it has a user number of its own" sh -c "[ \$(ps -o uid= -p \$(pgrep -x qf-gateway)) -gt 2000000000 ]"
check "and one right, to open low ports" grep -qx 'CapEff:	0000000000000400' "/proc/$(gateway)/status"
check "it cannot get more" grep -qx 'CapBnd:	0000000000000400' "/proc/$(gateway)/status"
check "no port is open at first" sh -c "[ -z \"\$(ss -Hltnp | grep qf-gateway)\" ]"
limited() { [ "$(cat "$groups/internet-endpoint/memory.max")" = "$1" ] && [ "$(cat "$groups/internet-endpoint/cpu.max")" = "$2 100000" ]; }
check "it may use a certain amount" limited 1073741824 max
refuses "too little is refused" 1 qf internet limit --memory 16 --processor none
check "a person changes that" qf internet limit --memory 512 --processor 200
check "it counts at once" limited 536870912 200000
for name in box web; do accept "$name" "$work/operator.pem" --offline >/dev/null; done
manifest box null
refuses "no Cube can take the name of the internet" 1 start internet box

echo "Without a permission"
check "an application starts" shell app "$waiting"
check "another one starts" shell other "$waiting"
refuses "no name is found" 1 fetch app http://shop.example.org/
check "the reason can be looked up" noted_in app 'asked for "shop.example.org"'
refuses "an address leads nowhere" 1 fetch app "http://$shop/"
check "the reason can be looked up" noted_in app "refused  "

echo "One place on the internet"
check "it is allowed" qf internet allow app --to shop.example.org:80
check "the preview names the limit" grep -q "this goes by the address behind the name" "$work/check"
refuses "not twice" 1 qf internet allow app --to shop.example.org:80
listed() { qf internet list 2>&1 | grep -qx "$1"; }
check "it is listed" listed "app -> internet, shop.example.org:80"
check "the status says so" says app "may reach shop.example.org:80 on the internet"
check "the page is there" gets app http://shop.example.org/ "page of $shop"
check "for the outside it comes from this server" gets app http://shop.example.org/ "for $here_is"
check "the log names the place" noted "opened   app -> shop.example.org ($shop:80)"
refuses "another port is closed" 1 fetch app http://shop.example.org:81/
check "that was noted" noted "refused  app -> shop.example.org ($shop:81): not allowed"
refuses "another name is not found" 1 fetch app http://other.example.org/
refuses "nor does its address help" 1 fetch app "http://$other_shop/"
refuses "the other application still gets nothing" 1 fetch other http://shop.example.org/
packet() { # packet <address> <port>: exit code 0 if the Cube is told at once that this is impossible
    nsenter -t "$(pid app)" -n python3 -c '
import socket, sys, time
began = time.monotonic()
with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as packet:
    packet.settimeout(5)
    try:
        packet.connect((sys.argv[1], int(sys.argv[2])))
        packet.send(b"x")
        packet.recv(1)
    except TimeoutError:
        sys.exit("no answer")
    except OSError as error:
        print(error)
sys.exit(time.monotonic() - began > 1)' "$1" "$2"
}
check "other protocols are refused at once" packet "$shop" 123

echo "Everything on the internet"
check "it is allowed" qf internet allow other
check "a name works" gets other http://other.example.org/ "page of $other_shop"
check "an address works" gets other "http://$shop:81/" "page of $shop"
python3 -m http.server --bind "$here_is" 8099 >/dev/null 2>&1 &
private=$!
eventually curl -s -o /dev/null "http://$here_is:8099/"
refuses "but not this server itself" 1 fetch other "http://$here_is:8099/"
check "that was noted" noted "this is the server itself"
refuses "nor a private network" 1 fetch other http://inside.example.org/
check "that was noted" noted "an address of a private network has to be allowed itself"
refuses "nor the place where clouds hand out secrets" 1 fetch other http://169.254.169.254/
refuses "nor can that place be allowed" 1 qf internet allow other --to 169.254.169.254
check "the way with IPv6 is there" gets other http://six.example.org/ "page of $long"
check "also to an address" gets other "http://[$long]/" "page of $long"
check "with a choice, programs take IPv4" gets other http://shop.example.org/ "page of $shop"
refuses "a private address of IPv6 is closed" 1 fetch other "http://[$six]:80/"
long() { # asks for an answer that does not fit into one packet, like a resolver does
    nsenter -t "$(pid other)" -n python3 -c '
import socket, struct
question = b"\x12\x34\x01\x00\x00\x01\0\0\0\0\0\0\x04long\x07example\x03org\0\0\x10\0\x01"
with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as packet:
    packet.settimeout(5)
    packet.connect(("198.19.0.53", 53))
    packet.send(question)
    reply = packet.recv(4096)
    assert reply[:2] == question[:2] and reply[2] & 2 and len(reply) <= 512, reply
with socket.create_connection(("198.19.0.53", 53), 5) as line:
    line.sendall(struct.pack("!H", len(question)) + question)
    file = line.makefile("rb")
    reply = file.read(struct.unpack("!H", file.read(2))[0])
    assert reply[:2] == question[:2] and len(reply) > 2000, reply'
}
check "a long answer about a name arrives completely" long

echo "Single parcels (UDP)"
# Sends two parcels and says what came back.
speaking='
import socket, sys
address, port = sys.argv[1], int(sys.argv[2])
family = socket.AF_INET6 if ":" in address else socket.AF_INET
with socket.socket(family, socket.SOCK_DGRAM) as client:
    client.settimeout(5)
    client.connect((address, port))
    for word in (b"one", b"two"):
        client.send(word)
        answer = client.recv(100)
        print(answer.decode())
        if not answer.endswith(b" " + word):
            sys.exit("a wrong answer")'
speak() { nsenter -t "$(pid "$1")" -n python3 -c "$speaking" "$2" "$3"; }
heard() { speak "$@" | grep -q "^$here_is two"; }
refuses "what is allowed for TCP is not for UDP" 1 speak other "$shop" 7001
check "UDP is allowed for one port" qf internet allow other --to "$shop:7001/udp"
check "the preview says so" grep -q "$shop:7001/udp" "$work/check"
check "parcels go out and answers come back" eventually heard other "$shop" 7001
check "that was noted" noted "opened   other -> .*$shop:7001.* (UDP)"
refuses "another port stays closed" 1 speak other "$shop" 7002
check "that was noted" noted "refused  other -> .*$shop:7002.* (UDP): not allowed"
check "IPv6 is allowed" qf internet allow other --to "[$long]:7001/udp"
check "it works the same way" eventually speak other "$long" 7001
check "the first is withdrawn" qf internet withdraw other --to "$shop:7001/udp"
refuses "then nothing comes back any more" 1 speak other "$shop" 7001
check "the second as well" qf internet withdraw other --to "[$long]:7001/udp"

echo "A network of one's own"
refuses "a Cube does not get there" 1 fetch app "http://$near/"
check "one address and port is allowed" qf internet allow app --to "$near:80"
check "the preview calls it private" grep -q "lies in a private network" "$work/check"
check "the page is there" gets app "http://$near/" "page of $near"
refuses "another port is closed" 1 fetch app "http://$near:81/"
refuses "its name is not known without permission" 1 fetch app http://inside.example.org/
check "the name is allowed as well" qf internet allow app --to inside.example.org
check "then it can be used" gets app http://inside.example.org/ "page of $near"
check "both are withdrawn" qf internet withdraw app --to inside.example.org
check "both are withdrawn" qf internet withdraw app --to "$near:80"
python3 -m http.server --bind 10.77.0.1 8098 >/dev/null 2>&1 &
private=$!
eventually curl -s -o /dev/null http://10.77.0.1:8098/
check "a whole network is allowed" qf internet allow app --to 10.77.0.0/24
refuses "this server itself does not belong to it" 1 fetch app http://10.77.0.1:8098/
check "unless a rule names it exactly" qf internet allow app --to 10.77.0.1:8098
check "then a Cube gets there" fetch app http://10.77.0.1:8098/
kill "$private"
check "that ends" qf internet withdraw app --to 10.77.0.1:8098
check "and the network as well" qf internet withdraw app --to 10.77.0.0/24

echo "Withdrawal"
hold() { # hold <name> <file>: opens a line that stays, and says how it ended
    nsenter -t "$(pid "$1")" -n python3 -u -c '
import socket, sys
line = socket.create_connection((sys.argv[1], 7000), 5)
print(line.recv(6).decode(), end="")
try:
    print("data" if line.recv(1) else "a regular end")
except ConnectionResetError:
    print("an error")' "$shop" >"$2" 2>&1 &
    held=$!
    eventually grep -q hello "$2"
}
hold other "$work/held"
check "a connection is open" grep -q hello "$work/held"
check "a further permission does not disturb it" qf internet allow other --to "$shop"
check "the wide one is withdrawn" qf internet withdraw other
check "what is still allowed remains" grep -q "Ended     0 open connections" "$work/check"
check "it was not cut off" kill -0 "$held"
check "the narrow one is withdrawn" qf internet withdraw other --to "$shop"
check "the connection has ended" grep -qx "Ended     1 open connections, none is left" "$work/check"
wait "$held"
check "for the program that was an error" grep -qx "an error" "$work/held"
refuses "nothing is reachable any more" 1 fetch other "http://$shop/"

echo "Open ports"
manifest web null
check "a web server starts" start web web
check "nobody gets in" no_visit 80
refuses "a port in use is noticed" 1 qf port open 8099 --to web:8080
check "the reason is named" grep -q "another program of this server uses port 8099" "$work/answer"
kill "$private"
check "a port is opened" qf port open 80 --to web:8080
check "a visitor gets the page" eventually sh -c "ip netns exec outside curl -s --max-time 5 http://$here_is/ | grep -q nginx"
check "also with IPv6" sh -c "ip netns exec outside curl -g -s --max-time 5 'http://[$six]/' | grep -q nginx"
check "the log names the visitor" noted "opened   port 80 -> web:8080, visitor $shop"
check "the status says so" says web "reachable from the internet, port 80 of this server leads to its port 8080"
refuses "it cannot be opened twice" 1 qf port open 80 --to app:80
check "many visitors at once are served" sh -c "ip netns exec outside curl -s -Z --parallel-immediate --parallel-max 100 -o /dev/null -w '%{http_code}\n' 'http://$here_is/?[1-300]' | grep -c 200 | grep -qx 300"

echo "A port for single parcels (UDP)"
echoing web 5300 &
refuses "the PROXY protocol does not fit" 1 qf port open 7100/udp --to web:5300 --proxy-protocol
check "it is opened" qf port open 7100/udp --to web:5300
visitor() { outside python3 -c "$speaking" "$1" 7100; }
check "a visitor gets answers" eventually visitor "$here_is"
check "also with IPv6" visitor "$six"
check "the log names the visitor" noted "opened   port 7100/udp -> web:5300, visitor $shop"
check "the same port is free for TCP" qf port open 7100 --to web:8080
check "both can be closed" qf port close 7100
check "the other one still works" visitor "$here_is"
check "it is closed" qf port close 7100/udp
refuses "nobody gets answers any more" 1 visitor "$here_is"

echo "The address of a visitor"
check "a program that writes down what it gets" shell box \
    'trap "exit 0" TERM; nc -l -p 9000 | hexdump -C & while :; do sleep 1; done'
check "a port with the PROXY protocol is opened" qf port open 9000 --to box:9000 --proxy-protocol
# shellcheck disable=SC2016 # for the other shell
outside bash -c 'exec 3<>"/dev/tcp/$0/9000"; echo hi >&3; sleep 1' "$here_is"
visitor_known() { qf cube log box 2>&1 | grep -q "21 11 00 0c  *cb 00 71 02\|cb 00 71 02 cb 00 71 01"; }
check "the program knows the visitor" eventually visitor_known

echo "Failures"
hold_visit() { # a visitor who stays
    outside python3 -u -c '
import socket, sys
line = socket.create_connection((sys.argv[1], 80), 5)
line.sendall(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
print("hello" if line.recv(100000) else "nothing")
line.settimeout(60)
try:
    while line.recv(100000):
        pass
    print("a regular end")
except ConnectionResetError:
    print("an error")' "$here_is" >"$1" 2>&1 &
    held=$!
    eventually grep -q hello "$1"
}
hold_visit "$work/visit"
kill "$service"
wait "$service" 2>/dev/null
check "without the services visitors are still served" sh -c "ip netns exec outside curl -s --max-time 5 http://$here_is/ | grep -q nginx"
check "and nobody is cut off" kill -0 "$held"
serve
login >/dev/null
qf role activate internet >/dev/null
qf role activate operation >/dev/null
check "it is still the same gateway" kill -0 "$held"
kill -KILL "$(gateway)"
wait "$held"
check "if the gateway is lost, a visitor notices" grep -qE "an error" "$work/visit"
check "it is replaced" eventually sh -c "ip netns exec outside curl -s --max-time 5 http://$here_is/ | grep -q nginx"
check "a Cube reaches the internet again" eventually gets app http://shop.example.org/ "page of $shop"
check "even with an address from before" gets app "http://$shop/" "page of $shop"
pkill -KILL -f '[q]f-runtime gateway'
check "the same if its supervisor is lost" eventually sh -c "ip netns exec outside curl -s --max-time 5 http://$here_is/ | grep -q nginx"
check "a Cube reaches the internet again" eventually gets app http://shop.example.org/ "page of $shop"

before=$(gateway)
qf role activate forced-end >/dev/null
check "a person replaces it" qf internet restart
check "there is another one" eventually sh -c "[ \"\$(pgrep -x qf-gateway)\" != '$before' ] && pgrep -x qf-gateway"
check "with the same limits" limited 536870912 200000
check "a Cube reaches the internet again" eventually gets app http://shop.example.org/ "page of $shop"

echo "A port that is taken by somebody else"
check "a port is opened" qf port open 8101 --to web:8080
# Takes it as soon as the gateway is gone.
python3 -c '
import socket, time
while True:
    try:
        taken = socket.create_server(("", 8101), family=socket.AF_INET6, dualstack_ipv6=True)
        break
    except OSError:
        time.sleep(0.001)
print("taken", flush=True)
time.sleep(600)' >"$work/taken" 2>&1 &
thief=$!
sleep 1
kill -KILL "$(gateway)"
check "it was quicker" eventually grep -q taken "$work/taken"
check "the server says so" patiently server_says "WARNING   port 8101 of this server cannot be opened"
listed_problem() { qf internet list 2>&1 | grep -q "WARNING: port 8101"; }
check "so does the list" listed_problem
check "other orders are not affected" qf internet allow web --to 192.0.2.1
check "but they mention it" grep -q "Note      port 8101 of this server cannot be opened" "$work/check"
qf internet withdraw web --to 192.0.2.1 >/dev/null
kill "$thief"
check "the port is closed" qf port close 8101
problem_over() { ! server_says "cannot be opened"; }
check "nothing is left of the warning" eventually problem_over

echo "Closing"
hold_visit "$work/visit"
check "the port is closed" qf port close 80
check "the visitor was cut off" grep -qE "Ended     [1-9][0-9]* open connections, none is left" "$work/check"
wait "$held"
check "they noticed" grep -qE "an error" "$work/visit"
check "nobody gets in any more" no_visit 80
check "the port is free for others" sh -c "! ss -Hltn 'sport = 80' | grep ."
qf audit --last 100 >"$work/audit" 2>&1
check "opening is in the audit" grep -q "open-port  port 80  done" "$work/audit"
check "closing as well" grep -q "close-port  port 80  done" "$work/audit"
check "and the way out" grep -q "allow-internet  app -> internet, shop.example.org:80  done" "$work/audit"

echo "Speed on this machine, for information"
qf port open 80 --to web:8080 >/dev/null
from=$(date +%s%N)
visit -Z --parallel-max 20 -o /dev/null "http://$here_is/?[1-500]"
echo "        500 pages for 20 visitors: $((($(date +%s%N) - from) / 1000000)) ms"
qf port close 80 >/dev/null
qf port close 9000 >/dev/null
qf internet withdraw app --to shop.example.org:80 >/dev/null
for name in app other box web; do
    check "$name stops" qf cube stop "$name"
done

. "$here/sites.sh"

umount "$(readlink -f /etc/resolv.conf)"
ip link delete qf-test
ip netns pids outside | xargs -r kill
ip netns delete outside
