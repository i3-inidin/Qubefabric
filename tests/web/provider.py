"""Plays an identity service for tests, as far as signing in needs one.

Usage: provider.py <certificate> <key> <folder>

The file `person` in the folder says as JSON who signs in. While the file `forgetful`
exists there, nobody is asked again who has signed in before.
"""

import base64
import hashlib
import http.server
import json
import pathlib
import secrets
import ssl
import sys
import time
import urllib.parse

CERTIFICATE, KEY, FOLDER = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3])
PORT = 9444
ISSUER = f"https://localhost:{PORT}"
CLIENT, SECRET = "server-1", "sword fish"
BACK = "http://localhost:7480/external"
codes = {}


def text(data):
    return base64.urlsafe_b64encode(data).decode().rstrip("=")


class Service(http.server.BaseHTTPRequestHandler):
    def answer(self, status, content, *headers):
        body = json.dumps(content).encode()
        self.send_response(status)
        for name, value in headers:
            self.send_header(name, value)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        path, _, query = self.path.partition("?")
        if path == "/.well-known/openid-configuration":
            self.answer(200, {
                "issuer": ISSUER,
                "authorization_endpoint": f"{ISSUER}/authorize",
                "token_endpoint": f"{ISSUER}/token",
                "response_types_supported": ["code"],
                "code_challenge_methods_supported": ["S256"],
                "token_endpoint_auth_methods_supported": ["client_secret_basic"],
            })
        elif path == "/authorize":
            self.authorize(dict(urllib.parse.parse_qsl(query)))
        else:
            self.answer(404, {})

    def authorize(self, asked):
        right = {
            "client_id": CLIENT,
            "redirect_uri": BACK,
            "response_type": "code",
            "code_challenge_method": "S256",
        }
        if any(asked.get(name) != value for name, value in right.items()):
            self.answer(400, {"error": "invalid_request"})
            return
        again = asked.get("prompt") == "login" and not (FOLDER / "forgetful").exists()
        code = secrets.token_urlsafe(16)
        codes[code] = {
            "challenge": asked["code_challenge"],
            "claims": {
                "iss": ISSUER,
                "aud": CLIENT,
                "nonce": asked["nonce"],
                "auth_time": int(time.time()) - (0 if again else 3600),
                **json.loads((FOLDER / "person").read_text()),
            },
        }
        back = urllib.parse.urlencode({"code": code, "state": asked["state"]})
        self.answer(302, {}, ("Location", f"{BACK}?{back}"))

    def do_POST(self):
        length = int(self.headers["Content-Length"])
        sent = dict(urllib.parse.parse_qsl(self.rfile.read(length).decode()))
        pair = (self.headers["Authorization"] or "").removeprefix("Basic ")
        pair = base64.b64decode(pair).decode().split(":")
        if [urllib.parse.unquote_plus(part) for part in pair] != [CLIENT, SECRET]:
            self.answer(401, {"error": "invalid_client"})
            return
        found = codes.pop(sent.get("code"), None)
        proof = hashlib.sha256(sent.get("code_verifier", "").encode()).digest()
        if not found or text(proof) != found["challenge"] or sent["redirect_uri"] != BACK:
            self.answer(400, {"error": "invalid_grant"})
            return
        claims = {**found["claims"], "exp": int(time.time()) + 300}
        token = ".".join([text(b"{}"), text(json.dumps(claims).encode()), ""])
        self.answer(200, {"token_type": "Bearer", "access_token": "unused", "id_token": token})

    def log_message(self, *_):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Service)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(CERTIFICATE, KEY)
server.socket = context.wrap_socket(server.socket, server_side=True)
server.serve_forever()
