# Connections between Cubes

By default a Cube is alone. It reaches no other Cube, not the server and not the
internet. An administrator allows single connections, and each one is encrypted.

## Try it

A database and an application, both as Cubes named `db` and `app`:

```sh
qf role activate connections
qf connection allow --from app --to db --port 5432
```

From this moment the application reaches the database as `db:5432`, as if both ran
next to each other. It needs no change and no restart.

```sh
qf connection list
qf connection log app
qf connection withdraw --from app --to db --port 5432
```

The withdrawal cuts off open connections and only then reports success.

## What a permission means

| | |
|---|---|
| **Allows** | Every run of `app` may open connections to `db` on TCP port 5432 and gets the answers |
| **Does not allow** | Connections from `db` to `app`, other ports, other Cubes |
| **Lasts** | Until it is withdrawn, also over restarts of both Cubes |

Allowing needs the role `connections` and a fresh proof. Withdrawing needs the role
only.

A permission opens the way. The database still asks for its own password.

## What the application sees

| Name or address | Meaning |
|---|---|
| `db` | A name exists only for services the Cube may reach. All others do not exist |
| `198.18.x.y` | Address of another service. It is only valid inside this one Cube |
| `198.19.0.1` | The Cube itself, under its own name |

An address stays the same for as long as the Cube runs.

A database sees each service that connects under an address of its own, but never as
`127.0.0.1`. Many programs trust that address without a password.

## How it is protected

Every run has an *endpoint*: a small process outside of the Cube, with a user number
of its own and no rights. The kernel leads every connection of the application to it.

```mermaid
flowchart LR
    subgraph A[Cube app]
        P1[Application]
    end
    subgraph B[Cube db]
        P2[PostgreSQL]
    end
    P1 -->|readable, inside the Cube| E1[Endpoint of app]
    E1 ==>|encrypted| E2[Endpoint of db]
    E2 -->|readable, inside the Cube| P2
```

For every connection, both endpoints

1. agree on fresh keys with TLS 1.3,
2. prove their own key,
3. show that a run of an approved image vouches for this key,
4. check the permission, each on its own.

Only then the first byte of the application is sent.

| Purpose | Method |
|---|---|
| Key exchange | X25519MLKEM768, secure as long as one of its two parts is |
| Proof of keys, identities and permissions | ML-DSA-65 |
| Encryption | AES-256-GCM |

There is no weaker choice to fall back to. If the application uses TLS itself, that
stays untouched inside.

## Parcels instead of connections (UDP)

Some programs send single parcels: name servers, telephony, games, monitoring. Write
`/udp` behind the port for them:

```
qf connection allow --from app --to names --port 5300/udp
```

A permission for TCP says nothing about UDP, and the other way round. UDP knows no
connections, so the endpoints treat parcels between the same two ports as one. It is
checked, encrypted and noted like any other connection, and ends when there was no parcel
for two minutes. As everywhere with UDP, a parcel may get lost.

## What happens if something fails

| Event | Effect |
|---|---|
| A permission is withdrawn | Open connections are cut off, both sides confirm |
| One side does not confirm | Its endpoint is ended, and with it all its connections |
| The local authority does not answer | Open connections continue for five minutes at most, then they end |
| An endpoint ends | Its connections are cut off, a new one starts by itself |
| The supervisor of a Cube ends | Its endpoint ends as well. The Cube has no connections until it is started again |
| The administrator starts over | All permissions are gone and all connections end. Running Cubes have none until they are started again |

An application always notices a cut-off as an error, never as a regular end.

## Limits

- TCP and UDP, no other protocol. The way to and from the internet is described in
  [To and from the internet](internet.md).
- One server only.
- At most 1024 connections at once for each Cube, and 256 of them with one other Cube
  in one direction.
- An endpoint may use 256 MiB of memory and as much processor time as its Cube, but at
  least half a core. This comes on top of the limits of the Cube.
- The log names 50 refused connections in ten seconds and counts the rest.
- Root on the server can read the memory of every process, and thus everything.
- All programs inside of one Cube share its permissions.
- A single connection must not carry more than about 380 GB. After that, its keys
  should be renewed, which is not built yet.
