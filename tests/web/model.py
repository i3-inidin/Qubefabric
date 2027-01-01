"""Plays a language model for tests. It does not think, but answers in the right form.

Usage: model.py <certificate> <key> <folder>

The file `asked` in the folder contains the latest request.
"""

import http.server
import json
import pathlib
import ssl
import sys

CERTIFICATE, KEY, FOLDER = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3])
ANSWERS = {
    "backup": 'There is no backup.\nPROPOSAL: {"order":"backUp"}',
    "check": 'Nobody has looked for a while.\nPROPOSAL: {"order":"checkImages"}',
    "rid": 'I would delete it.\nPROPOSAL: {"order":"removeCube","cube":"page"}',
}


class Model(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        (FOLDER / "asked").write_bytes(body)
        question = json.loads(body)["messages"][-1]["content"].rsplit("</state>", 1)[-1]
        if self.path != "/v1/chat/completions":
            self.answer(404, {})
        elif self.headers["Authorization"] != "Bearer open-sesame":
            self.answer(401, {"error": {"message": "this key is wrong"}})
        else:
            known = [text for word, text in ANSWERS.items() if word in question]
            message = {"role": "assistant", "content": (known or ["<b>Nothing</b> to say."])[0]}
            self.answer(200, {"choices": [{"message": message}]})

    def answer(self, status, content):
        body = json.dumps(content).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 9445), Model)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(CERTIFICATE, KEY)
server.socket = context.wrap_socket(server.socket, server_side=True)
server.serve_forever()
