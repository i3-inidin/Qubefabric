# Trust: approved images and identities

Two questions are answered before a program runs: **may this image run here?**
and **which run is this?** If either answer is missing, no process is created.

## Approved images

The operator signs the digest of an image with their own key (ML-DSA-65). The
server only knows public keys. It refuses an image if

- no trusted key has signed it,
- the signature belongs to another image or is damaged,
- any byte of the image differs from the signed digest,
- somebody other than the owner could have changed the list of trusted keys.

One person and one key are enough.

`qf image sign` needs neither root rights nor a server. It is best used on a
computer that runs no Cubes. It reads the complete image first and signs nothing
that is damaged or ambiguous.

**What the signature proves:** the operator has accepted exactly this content.
It does not prove who built the image, nor that it is free of weaknesses.

Accepting a key needs the role `image-trust` and a fresh proof.

`qf image distrust` prevents new starts. Running Cubes continue.

## Identity of a run

Every start creates a new key. The issuer of the server signs which Cube, which
run, which image and which start of the server the key belongs to.

- Each run gets at most one identity. The number of the run only increases.
- The private key stays in the memory of the program that watches the Cube. It
  is not stored in a file, and the program inside the Cube cannot reach it.
- After a restart, nothing of the old identity fits any more.

`qf cube status` shows the short name of the identity and of the signing key.

An identity permits nothing by itself. What people may do is explained in
[permission](permission.md). Protected connections, which will use the identity,
follow in area 2.

## Not covered yet

| Missing | Planned with |
|---|---|
| Expiry of an identity, which needs trusted time | area 2 |
| Withdrawing an identity while its Cube runs | area 2 |
| Noticing that the whole server was reset to an older state, which needs a TPM | step 1.5 |
| A separate service for the issuer. For now its key is a file for root only. | step 1.5 |
| Proof of origin, component list and check for known weaknesses | not assigned to an area yet |
