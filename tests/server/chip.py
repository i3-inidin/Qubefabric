"""Talks to the security chip directly, past Qubefabric.

Usage: chip.py absent | foreign | occupy | free | lock | unlock
"""

import struct
import sys

INDEX = 0x01805146
OWNER = 0x40000001
UNKNOWN_INDEX = 0x18B
PASSWORD = b"somebody else's"
# An ordinary entry that only the owner reads and writes.
FOREIGN = 1 << 1 | 1 << 17


def send(tag, command, body):
    """Sends a command and returns the code of the chip and its answer."""
    with open("/dev/tpmrm0", "r+b", buffering=0) as chip:
        chip.write(struct.pack(">HII", tag, 10 + len(body), command) + body)
        reply = chip.read(4096)
    return struct.unpack(">I", reply[6:10])[0], reply[10:]


def order(command, handles, parameters, password=b""):
    """Sends a command that needs the password of the owner."""
    proof = struct.pack(">IHBH", 0x40000009, 0, 0, len(password)) + password
    body = b"".join(struct.pack(">I", handle) for handle in handles)
    code, _ = send(0x8002, command, body + struct.pack(">I", len(proof)) + proof + parameters)
    return code


def sized(data):
    return struct.pack(">H", len(data)) + data


what = sys.argv[1]
if what == "absent":
    code, _ = send(0x8001, 0x169, struct.pack(">I", INDEX))
    code = 0 if code == UNKNOWN_INDEX else code or 1
elif what == "foreign":
    code, public = send(0x8001, 0x169, struct.pack(">I", INDEX))
    code = code or struct.unpack(">I", public[8:12])[0] != FOREIGN
elif what == "occupy":
    entry = struct.pack(">IHIHH", INDEX, 0x0B, FOREIGN, 0, 8)
    code = order(0x12A, [OWNER], sized(b"") + sized(entry))
elif what == "free":
    code = order(0x122, [OWNER, INDEX], b"")
elif what == "lock":
    code = order(0x129, [OWNER], sized(PASSWORD))
elif what == "unlock":
    code = order(0x129, [OWNER], sized(b""), PASSWORD)
else:
    sys.exit(__doc__)
print(hex(code))
sys.exit(code != 0)
