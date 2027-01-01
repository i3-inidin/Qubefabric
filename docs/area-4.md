# Area 4: web interface

**Goal.** Sign in with a passkey, start Cubes, allow connections, and see their state
and their logs. Web interface and command line take the same path to every change.

## Steps

| Step | What works afterwards | State |
|---|---|---|
| 4.1 Passkeys | An account can have passkeys, for signing in and as a fresh proof. | built |
| 4.2 Web service | `qf-web` hands out the pages, on the server itself only. | built |
| 4.3 Pages | Cubes, connections, volumes, keys, logs, audit and the account. | built |
| 4.4 Accounts | Further people can be let in. One person remains enough. | built |

This is not a release. Use it on machines without real data only.

## Decisions

| Question | Decision | Reason |
|---|---|---|
| Who decides | Only `qf-api`. The web service passes messages on. | There is one place for all rules, and nothing to be gained by taking over `qf-web`. |
| Where it can be reached | On the server only, from elsewhere through a tunnel. Since the installer exists, also [from the internet](web.md#from-the-internet). | Browsers allow passkeys on `localhost` without a certificate, and nothing new is open to the network. |
| First passkey | An invitation created with the personal key. | A passkey never gives itself access. |
| Dependencies | None in the browser. | What decides about a server should be readable completely. |
| Quantum computers | Passkeys and the browser session do not withstand them yet. The page and the documents say so. | Browsers offer nothing else. Both are only valid at the moment they are used. |

## Documents

- [The web interface](web.md)
- [Permission](permission.md)

## Known limits

- An external [identity service](external.md) can only be connected since area 7.
- The page does not know an image that was not signed yet. Signing stays on the command
  line, because its key does not belong on the server.
