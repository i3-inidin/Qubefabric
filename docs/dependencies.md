# Dependencies

Every external building block has a reason. Versions are fixed in `Cargo.lock`,
builds refuse to deviate from it.

## Used directly

| Package | Version | License | Purpose |
|---|---|---|---|
| `flate2` | 1.2.0 | MIT OR Apache-2.0 | Unpacks gzip layers of images, and packs what has changed on the screen of a virtual machine. Only the `miniz_oxide` backend in safe Rust. |
| `nix` | 0.31.4 | MIT | Safe access to two kernel functions for UDP that `rustix` does not have: the address a parcel was sent to, and sockets that receive parcels for other addresses. |
| `openssl` | 0.10.83 | Apache-2.0 | Safe access to the OpenSSL library of the system: ML-DSA signatures, TLS 1.3 between endpoints and to the key management service, and AES-256-GCM with Argon2id for the personal key. |
| `rustix` | 1.1.7 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Safe access to kernel functions: process handles, waiting, sessions, the caller of a local connection, giving up rights, entering the network of a Cube, and a hidden passphrase at the terminal. |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | Reads typed documents and refuses unknown fields. |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | JSON for image documents, manifests and the runtime configuration. |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 | SHA-256 checksums. |
| `tar` | 0.4.47 | MIT OR Apache-2.0 | Reads the archive format of image layers. Writing files is our own code. |

## Used indirectly

`adler2` 2.0.1 (0BSD OR MIT OR Apache-2.0), `autocfg` 1.5.2 (Apache-2.0 OR MIT), `bitflags` 2.13.3 (MIT OR
Apache-2.0), `block-buffer` 0.10.4 (MIT OR Apache-2.0), `cc` 1.16.0 (MIT OR
Apache-2.0), `cfg-if` 1.0.5 (MIT OR Apache-2.0), `cfg_aliases` 0.2.2 (MIT), `cpufeatures` 0.2.17 (MIT OR Apache-2.0), `crc32fast` 1.5.6 (MIT OR
Apache-2.0), `crypto-common` 0.1.7 (MIT OR Apache-2.0), `digest` 0.10.7 (MIT OR
Apache-2.0), `errno` 0.3.15 (MIT OR Apache-2.0), `filetime` 0.2.30
(MIT/Apache-2.0), `find-msvc-tools` 0.1.18 (MIT OR Apache-2.0), `foreign-types`
0.3.2 (MIT/Apache-2.0), `foreign-types-shared` 0.1.1 (MIT/Apache-2.0),
`generic-array` 0.14.7 (MIT), `itoa` 1.0.19 (MIT OR
Apache-2.0), `libc` 0.2.192 (MIT OR Apache-2.0), `linux-raw-sys` 0.12.1
(Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT), `memchr` 2.8.4 (Unlicense
OR MIT), `memoffset` 0.9.1 (MIT), `miniz_oxide` 0.9.1 (MIT OR Zlib OR Apache-2.0), `openssl-macros`
0.1.2 (MIT OR Apache-2.0), `openssl-sys` 0.9.119 (MIT), `pkg-config` 0.3.34 (MIT
OR Apache-2.0), `proc-macro2` 1.0.113
(MIT OR Apache-2.0), `quote` 1.0.47 (MIT OR Apache-2.0), `serde_core` 1.0.230
(MIT OR Apache-2.0), `serde_derive` 1.0.230 (MIT OR Apache-2.0), `shlex` 2.0.1
(MIT OR Apache-2.0), `simd-adler32`
0.3.10 (MIT), `syn` 3.0.12 (MIT OR Apache-2.0), `typenum` 1.20.1 (MIT OR
Apache-2.0), `unicode-ident` 1.0.27 ((MIT OR Apache-2.0) AND Unicode-3.0),
`vcpkg` 0.2.15 (MIT/Apache-2.0), `version_check` 0.9.5 (MIT/Apache-2.0), `zmij` 1.0.23 (MIT).

Packages for Windows appear in `Cargo.lock` but are never built.

## Separate programs

| Program | License | Purpose |
|---|---|---|
| OpenSSL 3.5 or newer | Apache-2.0 | Signatures that withstand quantum computers. Taken from the distribution, which also delivers its security updates. |
| `runc` | Apache-2.0 | Creates the isolated process. Taken from the distribution. |
| `runsc` (gVisor) | Apache-2.0 | The same with a kernel in user space, for the label L2. Optional, installed by the administrator from its makers. |
| `ip` (iproute2) | GPL-2.0-or-later | Gives a Cube its internal addresses. Taken from the distribution, called as a program. |
| `nft` (nftables) | GPL-2.0-only | Leads connections of a Cube to its endpoint. Taken from the distribution, called as a program. |
| `setpriv` (util-linux) | GPL-2.0-or-later | Starts the gateway to the internet with the single right to open low ports. Taken from the distribution, called as a program. |
| `cryptsetup` | GPL-2.0-or-later WITH cryptsetup-OpenSSL-exception | Encrypts volumes. Taken from the distribution, called as a program. |
| `mkfs.ext4` (e2fsprogs) | GPL-2.0-only | Creates the file system of a volume. Taken from the distribution, called as a program. |
| `lvm2` | GPL-2.0-only | Divides disks into partitions that can grow and lie on two disks at once. Taken from the distribution, called as a program. |
| `lsblk`, `sfdisk`, `partx`, `wipefs` (util-linux) | GPL-2.0-or-later | Show disks, and make a partition of a free part of one. Taken from the distribution, called as programs. |
| `curl` | curl | Fetches images and asks osv.dev for known weaknesses. Taken from the distribution, called as a program. |

## For tests only

| Program | License | Purpose |
|---|---|---|
| OpenBao 2.7.4 | MPL-2.0 | Plays the key management service on another computer. |
| Envoy 1.40.2 | Apache-2.0 | Receives the visitors of websites in a Cube. Administrators fetch and accept it themselves, it is not part of Qubefabric. |
| Chrome and Node.js | BSD-3-Clause and others, MIT | Use the web interface like a person does. |

## For developers only

| Program | License | Purpose |
|---|---|---|
| TypeScript 7.0.2 | Apache-2.0 | Checks the web interface and removes the types. The result lies in `clients/web/dist`, so building and running Qubefabric does not need it. The web interface uses no foreign package. |

## Not used on purpose

`systemd-creds` could bind the access to the key management service to the security
chip. It needs further libraries and leaves an object of its own in the chip. The few
commands needed are written out in `crates/chip` instead.

`flate2` offers the backends `zlib-rs` and `sirocco`. They are switched off: one
backend is enough, and `sirocco` was only a few weeks old when this was decided.
