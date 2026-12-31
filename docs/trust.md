# Trust: approved images and identities

Two questions are answered before a program runs: **may this image run here?**
and **which run is this?** If either answer is missing, no process is created.

## Approved images

The operator accepts an image and signs that with their own key (ML-DSA-65). The
server only knows public keys. It refuses an image if

- no trusted key has signed its acceptance,
- the acceptance belongs to another image or was changed,
- its component list is missing or was changed,
- any byte of the image differs from the signed digest.

One person and one key are enough.

```sh
qf image sign images/web --key operator.pem --source docker.io/library/nginx:1.29
```

The command reads the complete image and shows what is known about it. Nothing is
signed without your `yes`, and nothing that is damaged or ambiguous.

| Shown and signed | Where it comes from |
|---|---|
| Origin | Your own words. It is marked as stated, not proven |
| Claims | What the image says about itself. Anybody could write that |
| Packages | The package lists of Debian or Alpine inside the image |
| Known weaknesses | The public database osv.dev, on this day |

**What the signature proves:** the operator has accepted exactly this content with
this knowledge. It does not prove who built the image.

**What the list cannot know:** programs that were copied into the image without a
package. If there is no package list at all, that is said clearly.

**Known weaknesses never prevent a start by themselves.** You see them before you
sign and before every start.

**What is sent:** names and versions of the packages go to osv.dev, nothing else.
With `--offline` nothing is sent, and the acceptance says that nobody has looked. The
same is said if the database does not know the release of the system in the image.

The command needs neither root rights nor a server, but `curl`. It is best used on a
computer that runs no Cubes. Next to the image it stores the component list as
`components.cdx.json` in the CycloneDX format.

Accepting a key needs the role `image-trust` and a fresh proof.

`qf image distrust` prevents new starts. This includes a start that is under way and
still unpacking the image. Running Cubes continue.

## Images that the server fetches

```sh
qf image fetch docker.io/library/nginx:1.29
qf image list
qf image accept <digest>
```

`qf-images`, a program without any rights, fetches the image and looks at its content.
It takes the image for this kind of computer and compares every part with its checksum.
Then you see the same as with `qf image sign` and decide. The [web interface](web.md)
offers the same.

Helm charts are packages for Kubernetes and do not run here. The server recognises them
and refuses them. Fetch the image that the chart would install.

| | Accepted on the server | Signed elsewhere |
|---|---|---|
| Key | Belongs to the server, created with the first image | Yours, never on the server |
| Protection of the key | Encrypted by the security chip, if there is one | Your care |
| Who decides | The role `image-trust` with a fresh proof | Whoever has the key |
| Somebody with root rights on the server | Can accept images as well | Can do that too, by trusting a key |

If you only want images that were signed elsewhere, distrust the key of the server.
Accepting an image on the server trusts it again, and says so before.

For an image that is not public, name your account and the secret with its password:
`--account <name> --secret <secret>`. Both go to the registry, nowhere else.

Removing a fetched image does not concern Cubes. Each keeps a copy of the image it was
started with.

**Not possible yet:** images whose parts are packed with zstd.

## Identity of a run

Every start creates a new key. The issuer of the server signs what the key belongs
to:

| Bound to | Meaning |
|---|---|
| Server and epoch | Under whose authority it runs, see [installation](installation.md) |
| Start of the server | Nothing of it fits any more after a restart |
| Service | The name of the Cube |
| Instance | A random name that no other run on any server ever has |
| Generation | Number of the run, it only increases |
| Image | The digest that was approved |

Before it signs, the issuer asks the local authority which state is in force.

- Each run gets at most one identity. The number of the run only increases.
- The private key stays in the memory of the program that watches the Cube. It
  is not stored in a file, and neither the program inside the Cube nor its endpoint can
  reach it.
- After a restart, nothing of the old identity fits any more.

`qf cube status` shows the short name of the identity and of the signing key.

An identity permits nothing by itself. What people may do is explained in
[permission](permission.md). How two runs prove themselves to each other is explained
in [connections](connections.md).

## Not covered yet

| Missing | Planned with |
|---|---|
| Withdrawing a single identity while its Cube runs. Today the Cube is stopped or its connections are withdrawn | after the prototype |
| Looking for new weaknesses of images in use | after the prototype |
| Proof of origin by the maker of an image, more than one database for weaknesses | after the prototype |
