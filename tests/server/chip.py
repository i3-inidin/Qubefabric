"""Asks the security chip directly whether the counter is gone."""

import struct

INDEX = 0x01805146
UNKNOWN_INDEX = 0x18B

with open("/dev/tpmrm0", "r+b", buffering=0) as chip:
    chip.write(struct.pack(">HIII", 0x8001, 14, 0x169, INDEX))
    code = struct.unpack(">I", chip.read(4096)[6:10])[0]
print(hex(code))
raise SystemExit(code != UNKNOWN_INDEX)
