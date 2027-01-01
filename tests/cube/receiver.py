"""Receives alerts for tests: as a web address and as a mail server.

Usage: receiver.py <certificate> <key> <folder>

Messages are added to the files `web` and `mail` in the folder, logs to `logs`. While
the file `refuse` exists there, nothing is accepted.
"""

import base64
import http.server
import json
import pathlib
import socket
import ssl
import sys
import threading

CERTIFICATE, KEY, FOLDER = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3])
WEB, MAIL = 9443, 9465
ACCOUNT = base64.b64encode(b"\0server\0swordfish").decode()


def refuses():
    return (FOLDER / "refuse").exists()


def add(name, text):
    with open(FOLDER / name, "a", encoding="utf-8") as file:
        file.write(text + "\n")


class Hook(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        self.send_response(503 if refuses() else 200)
        self.send_header("Content-Length", "0")
        self.end_headers()
        if refuses():
            return
        if self.path == "/logs":
            add("logs", str(self.headers["Authorization"]))
            add("logs", body.decode())
        else:
            add("web", self.path + " " + json.loads(body)["text"])

    def log_message(self, *_):
        pass


def protected():
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(CERTIFICATE, KEY)
    return context


def hooks():
    server = http.server.ThreadingHTTPServer(("127.0.0.1", WEB), Hook)
    server.socket = protected().wrap_socket(server.socket, server_side=True)
    server.serve_forever()


def talk(line):
    """One mail, as RFC 5321 says."""
    file = line.makefile("rwb")

    def say(text):
        file.write(text.encode() + b"\r\n")
        file.flush()

    say("220 mail for tests")
    known = False
    while words := file.readline().decode().strip():
        order = words.split(" ")[0].upper()
        if order == "EHLO":
            say("250-tests")
            say("250 AUTH PLAIN")
        elif order == "AUTH":
            given = words.split(" ")[2] if words.count(" ") == 2 else None
            if given is None:
                say("334 ")
                given = file.readline().decode().strip()
            known = given == ACCOUNT
            say("235 welcome" if known else "535 wrong password")
        elif order in ("MAIL", "RCPT"):
            say("250 fine" if known else "530 who is there?")
            add("mail", words)
        elif order == "DATA":
            say("354 go on")
            while (text := file.readline().decode().rstrip("\r\n")) != ".":
                add("mail", text)
            say("250 taken")
        elif order == "QUIT":
            say("221 bye")
            break
        else:
            say("502 unknown")
    line.close()


def mails():
    with socket.create_server(("127.0.0.1", MAIL)) as server:
        while True:
            line, _ = server.accept()
            try:
                talk(protected().wrap_socket(line, server_side=True))
            except (OSError, ValueError) as error:
                print(error, flush=True)


for work in (hooks, mails):
    threading.Thread(target=work, daemon=True).start()
print("ready", flush=True)
threading.Event().wait()
