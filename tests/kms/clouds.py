"""Small imitations of the KMS of AWS, Azure, Google Cloud and OVHcloud for tests.

They check what the real ones check: signature, secret, statement, key and purpose.
Whether the real ones accept the same requests, this cannot show.

Usage: clouds.py <folder with kms.pem, kms.key and google.pub>
"""

import base64
import calendar
import hashlib
import hmac
import http.server
import json
import os
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse

HOME = sys.argv[1]
AWS, AZURE, GOOGLE, OVH = 8211, 8212, 8213, 8214
AWS_KEY, AWS_SECRET = "AKIATEST", "aws secret/+="
AZURE_SECRET = "azure secret&=+"
OVH_SECRET = "ovh secret&=+"
GOOGLE_KEY = "projects/one/locations/here/keyRings/ring/cryptoKeys/server-1"
MAIL = "server@one.iam.gserviceaccount.com"
# What was wrapped: the text that was handed out, then key, data and purpose.
wrapped = {}


class Refused(Exception):
    def __init__(self, status, body):
        super().__init__(status)
        self.status, self.body = status, body


def keep(*content):
    text = base64.b64encode(os.urandom(24)).decode()
    wrapped[text] = content
    return text


def web_bytes(text):
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def web_text(data):
    return base64.urlsafe_b64encode(data).decode().rstrip("=")


def aws(path, headers, body):
    def refuse(kind, words=""):
        raise Refused(400, {"__type": kind, "message": words})

    def mark(key, text):
        return hmac.new(key, text.encode(), hashlib.sha256).digest()

    names = ["content-type", "host", "x-amz-date", "x-amz-target"]
    moment = headers["x-amz-date"]
    sent = calendar.timegm(time.strptime(moment, "%Y%m%dT%H%M%SZ"))
    if abs(time.time() - sent) > 300:
        refuse("SignatureDoesNotMatch", "the time is wrong")
    lines = "".join(f"{name}:{headers[name]}\n" for name in names)
    request = f"POST\n{path}\n\n{lines}\n{';'.join(names)}\n{hashlib.sha256(body).hexdigest()}"
    scope = f"{moment[:8]}/eu-test-1/kms/aws4_request"
    text = f"AWS4-HMAC-SHA256\n{moment}\n{scope}\n{hashlib.sha256(request.encode()).hexdigest()}"
    key = ("AWS4" + AWS_SECRET).encode()
    for part in scope.split("/"):
        key = mark(key, part)
    wanted = (
        f"AWS4-HMAC-SHA256 Credential={AWS_KEY}/{scope}, SignedHeaders={';'.join(names)}, "
        f"Signature={mark(key, text).hex()}"
    )
    if headers["authorization"] != wanted:
        refuse("InvalidSignatureException", "the signature does not match")
    order = json.loads(body)
    if order["KeyId"] != "alias/server-1":
        refuse("NotFoundException", "there is no such alias")
    if headers["x-amz-target"] == "TrentService.Encrypt":
        text = keep(order["KeyId"], order["Plaintext"], order["EncryptionContext"])
        return {"CiphertextBlob": text, "KeyId": "arn:one"}
    _, data, purpose = wrapped.get(order["CiphertextBlob"], (None, None, None))
    if data is None or purpose != order["EncryptionContext"]:
        refuse("InvalidCiphertextException")
    return {"Plaintext": data, "KeyId": "arn:one"}


def azure(path, headers, body):
    if path == "/tenant-1/oauth2/v2.0/token":
        fields = dict(urllib.parse.parse_qsl(body.decode(), strict_parsing=True))
        if fields["client_id"] != "app-1" or fields["client_secret"] != AZURE_SECRET:
            words = "AADSTS7000215: Invalid client secret provided"
            raise Refused(401, {"error": "invalid_client", "error_description": words})
        return {"token_type": "Bearer", "expires_in": 3599, "access_token": "azure-token"}
    if headers["authorization"] != "Bearer azure-token":
        raise Refused(401, {"error": {"code": "Unauthorized", "message": "no token"}})
    path, _, query = path.partition("?")
    order = json.loads(body)
    assert query == "api-version=7.4" and order["alg"] == "RSA-OAEP-256"
    if path == "/keys/server-1/wrapkey":
        text = web_text(base64.b64decode(keep("v1", order["value"])))
        return {"kid": "https://127.0.0.1/keys/server-1/v1", "value": text}
    if path == "/keys/server-1/v1/unwrapkey":
        text = base64.b64encode(web_bytes(order["value"])).decode()
        if text in wrapped:
            return {"kid": "https://127.0.0.1/keys/server-1/v1", "value": wrapped[text][1]}
        raise Refused(400, {"error": {"code": "BadParameter", "message": "cannot be opened"}})
    raise Refused(404, {"error": {"code": "KeyNotFound", "message": "there is no such key"}})


def google(path, headers, body):
    if path == "/token":
        fields = dict(urllib.parse.parse_qsl(body.decode(), strict_parsing=True))
        text, _, signature = fields["assertion"].rpartition(".")
        content = json.loads(web_bytes(text.split(".")[1]))
        with tempfile.NamedTemporaryFile() as file:
            file.write(web_bytes(signature))
            file.flush()
            command = ["openssl", "dgst", "-sha256", "-verify", f"{HOME}/google.pub"]
            command += ["-signature", file.name]
            checked = subprocess.run(command, input=text.encode(), capture_output=True)
        right = content["iss"] == MAIL and content["iat"] <= time.time() + 5 < content["exp"]
        if checked.returncode or not right:
            words = "Invalid JWT Signature."
            raise Refused(400, {"error": "invalid_grant", "error_description": words})
        return {"access_token": "google-token", "expires_in": 3599, "token_type": "Bearer"}
    if headers["authorization"] != "Bearer google-token":
        raise Refused(401, {"error": {"code": 401, "message": "no token"}})
    order = json.loads(body)
    purpose = order["additionalAuthenticatedData"]
    if path == f"/v1/{GOOGLE_KEY}:encrypt":
        return {"name": GOOGLE_KEY, "ciphertext": keep("google", order["plaintext"], purpose)}
    if path == f"/v1/{GOOGLE_KEY}:decrypt":
        _, data, before = wrapped.get(order["ciphertext"], (None, None, None))
        if data is not None and before == purpose:
            return {"plaintext": data}
        raise Refused(400, {"error": {"code": 400, "message": "Decryption failed"}})
    raise Refused(403, {"error": {"code": 403, "message": "Permission denied on the key"}})


def ovh(path, headers, body):
    if path == "/auth/oauth2/token":
        fields = dict(urllib.parse.parse_qsl(body.decode(), strict_parsing=True))
        right = fields["client_id"] == "EU.app-1" and fields["client_secret"] == OVH_SECRET
        if not right or fields["scope"] != "all":
            raise Refused(400, {"error": "invalid_client"})
        return {"access_token": "ovh-token", "token_type": "Bearer", "expires_in": 3599}
    if headers["authorization"] not in ("Bearer ovh-token", "Bearer token.of.a-user"):
        raise Refused(401, {"error_code": 1, "errors": ["Unauthorized access"]})
    start, _, name = path.rpartition("/")
    if start != "/api/domain-1/v1/servicekey/key-1":
        raise Refused(404, {"error_code": 2, "errors": ["Service key not found"]})
    order = json.loads(body)
    assert 0 < len(order["context"]) <= 64
    if name == "encrypt":
        assert set(order) == {"plaintext", "context"} and base64.b64decode(order["plaintext"])
        return {"ciphertext": keep("ovh", order["plaintext"], order["context"])}
    assert name == "decrypt" and set(order) == {"ciphertext", "context"}
    _, data, before = wrapped.get(order["ciphertext"], (None, None, None))
    if data is None or before != order["context"]:
        raise Refused(400, {"error_code": 3, "errors": ["Decryption failed"]})
    return {"plaintext": data}


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_POST(self):
        body = self.rfile.read(int(self.headers["content-length"]))
        headers = {name.lower(): value for name, value in self.headers.items()}
        try:
            status, answer = 200, self.server.work(self.path, headers, body)
        except Refused as refused:
            status, answer = refused.status, refused.body
        answer = json.dumps(answer).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        if self.server.work is google:
            # In pieces, as the real one may do it.
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            for part in (answer[:10], answer[10:]):
                self.wfile.write(b"%x\r\n%s\r\n" % (len(part), part))
            self.wfile.write(b"0\r\n\r\n")
        else:
            self.send_header("Content-Length", str(len(answer)))
            self.end_headers()
            self.wfile.write(answer)

    def log_message(self, *_):
        pass


for port, work in ((AWS, aws), (AZURE, azure), (GOOGLE, google), (OVH, ovh)):
    server = http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(f"{HOME}/kms.pem", f"{HOME}/kms.key")
    server.socket = context.wrap_socket(server.socket, server_side=True)
    server.work = work
    threading.Thread(target=server.serve_forever, daemon=True).start()
print("ready", flush=True)
threading.Event().wait()
