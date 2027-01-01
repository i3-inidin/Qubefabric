"""A small imitation of the internet for tests: name server, pages, a line that stays open.

Usage: outside.py <address> <second address> <private address> <IPv6 address>
"""

import http.server
import socket
import struct
import sys
import threading

FIRST, SECOND, INSIDE, LONG = sys.argv[1:5]
NAMES = {
    "shop.example.org": FIRST,
    "other.example.org": SECOND,
    # A network of one's own.
    "inside.example.org": INSIDE,
    # This server, and another one.
    "auto.example.org": "203.0.113.1",
    "panel.example.org": "203.0.113.1",
    "lost.example.org": SECOND,
}


def answer(message, whole):
    """The answer to a question. Without `whole`, a long one is cut short."""
    end = message.index(b"\0", 12) + 5
    question = message[12:end]
    labels, at = [], 0
    while question[at]:
        labels.append(question[at + 1 : at + 1 + question[at]].decode())
        at += 1 + question[at]
    name = ".".join(labels).lower()
    kind = struct.unpack("!H", question[-4:-2])[0]
    records = []
    if name in NAMES and kind == 1:
        records = [socket.inet_aton(NAMES[name])]
    elif name in ("six.example.org", "shop.example.org") and kind == 28:
        records = [socket.inet_pton(socket.AF_INET6, LONG)]
    elif name == "long.example.org" and kind == 16:
        records = [b"\xc8" + b"x" * 200] * 10
    known = name in NAMES or name in ("long.example.org", "six.example.org")
    cut = len(records) > 1 and not whole
    flags = 0x8180 | (0x0200 if cut else 0) | (0 if known else 3)
    head = message[:2] + struct.pack("!5H", flags, 1, 0 if cut else len(records), 0, 0)
    body = b"".join(
        b"\xc0\x0c" + struct.pack("!HHIH", kind, 1, 60, len(data)) + data for data in records
    )
    return head + question + (b"" if cut else body)


def names_in_packets():
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as server:
        server.bind((FIRST, 53))
        while True:
            message, sender = server.recvfrom(4096)
            server.sendto(answer(message, False), sender)


def names_in_lines(line):
    length = struct.unpack("!H", line.recv(2))[0]
    reply = answer(line.recv(length), True)
    line.sendall(struct.pack("!H", len(reply)) + reply)
    line.close()


def stay(line):
    """Greets and then waits until the other side goes."""
    line.sendall(b"hello\n")
    line.recv(1)
    line.close()


def parcels(address):
    """Answers every parcel with its sender."""
    family = socket.AF_INET6 if ":" in address else socket.AF_INET
    with socket.socket(family, socket.SOCK_DGRAM) as server:
        server.bind((address, 7001))
        while True:
            parcel, sender = server.recvfrom(65535)
            server.sendto(sender[0].encode() + b" " + parcel, sender)


def lines(port, serve):
    with socket.create_server((FIRST, port)) as server:
        while True:
            line, _ = server.accept()
            threading.Thread(target=serve, args=(line,), daemon=True).start()


class Page(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = f"page of {self.server.server_address[0]} for {self.client_address[0]}\n".encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


class LongServer(http.server.ThreadingHTTPServer):
    address_family = socket.AF_INET6


def pages(address, port):
    kind = LongServer if ":" in address else http.server.ThreadingHTTPServer
    kind((address, port), Page).serve_forever()


for work in [
    (names_in_packets,),
    (lines, 53, names_in_lines),
    (lines, 7000, stay),
    (parcels, FIRST),
    (parcels, LONG),
    (pages, FIRST, 80),
    (pages, FIRST, 81),
    (pages, SECOND, 80),
    (pages, INSIDE, 80),
    (pages, INSIDE, 81),
    (pages, LONG, 80),
]:
    threading.Thread(target=work[0], args=work[1:], daemon=True).start()
print("ready", flush=True)
threading.Event().wait()
