# Area 2: a protected connection

**Goal.** One application uses PostgreSQL over an encrypted connection. A third
Cube stays out. Withdrawing the permission also ends the running connection.

## Steps

| Step | What works afterwards | State |
|---|---|---|
| 2.1 Rules | An administrator allows one Cube to reach another one on one port, and withdraws that again. Both with preview, role and audit. | built |
| 2.2 Endpoint | Every run has its own endpoint. The application uses the plain name of the other Cube and needs no change. | built |
| 2.3 Protection | Both endpoints prove themselves and check the permission independently before any data flows. | built |
| 2.4 Withdrawal | A withdrawn, expired or unconfirmed permission ends running connections. | built |
| 2.5 Proof | An application, PostgreSQL and an excluded third Cube on a real server. | built |
| 2.6 Isolation trial | The same three Cubes with a kernel in user space. | tried |

This is not a release. Use it on machines without real data only.

## How a connection comes about

```mermaid
sequenceDiagram
    participant A as Application
    participant EA as Endpoint of app
    participant EB as Endpoint of db
    participant B as PostgreSQL
    A->>EA: name db? port 5432
    Note over EA: Is app allowed to reach db on 5432?
    EA->>EB: encrypted channel, both sides show their keys
    EA->>EB: who I am, what I am allowed to do
    Note over EB: Checks both, and its own rules
    EB->>B: opens the connection
    EB->>EA: who I am, welcome
    A->>B: data, encrypted between the endpoints
```

## Decisions

| Question | Decision | Reason |
|---|---|---|
| Encryption | One TLS 1.3 connection per connection of the application. Key exchange X25519MLKEM768, signatures ML-DSA-65, AES-256-GCM. Nothing else is offered. | Makes the proof for each connection unambiguous. A shared tunnel can follow if this is too slow. |
| Where the endpoint runs | One process per run, outside of the Cube, with a user number of its own and no rights. | The application can neither change it nor reach its keys. |
| Where text is readable | In the application, on the internal loopback device of its Cube, and in its endpoint. | The Cube has no other network device, so nothing readable ever leaves it. |
| Between endpoints | A local socket. On several servers a network connection takes its place. | The channel on top stays the same. |
| Keys | The key of the run stays with its supervisor. The endpoint gets a key of its own that the run vouches for, for five minutes at a time. | A captured endpoint does not have the identity of the run. |
| How long a permission lasts | Five minutes, renewed every minute. | If the authority cannot be asked any more, connections end instead of continuing unchecked. |

## Isolation trial

The three Cubes also ran with gVisor (`runsc`, release 20261229.0) in place of `runc`:
each with a kernel of its own in user space, without access to the kernel of the
server. The test is `tests/isolation`, and its workflow runs when it changes.

| Question | Result |
|---|---|
| Do PostgreSQL and its client run without changes? | Yes |
| Do name, connection, refusal and withdrawal work? | Yes, with the same endpoint |
| Do the Cubes stop in order, and is nothing left? | Yes |

For this, gVisor uses the network of the Cube that the endpoint has prepared
(`--network=host` from its point of view). Its own network stack would not reach the
endpoint.

`runc` stays the default for now. Which one a protection label requires is decided
together with the labels L2 to L4. Until then only L1 is accepted.

## Boundaries

- TCP only. UDP follows when something needs it.
- Without a rule nothing is reachable, not even the name.
- A rule names services, not runs. It stays valid over restarts.
- No way to the internet and none from outside. That is area 5.
- The database keeps its data in memory. Volumes are area 3.
- The keys of a single connection are not renewed. It must not carry more than about
  380 GB.

How it is used and what happens on failure is described in
[connections](connections.md).
