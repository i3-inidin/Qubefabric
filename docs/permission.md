# Permission: who may do what

Every change takes the same path, whoever orders it:

1. **Sign in.** Looking is possible from here on.
2. **Activate a role** for a limited time. Changes need one.
3. **Preview.** The server shows what would happen. Nothing changes yet.
4. **Confirm.** The confirmation is bound to exactly what was shown.
5. **Effect.** It is written to the audit first and then carried out once.

One person is enough for all of this. A second one is never required.

## Signing in

The first administrator is local and needs no external service. They have a
personal key in a file, protected by a passphrase. The server only knows the
public part and never sees the passphrase.

With it, they can add passkeys for the [web interface](web.md) and let further people
in. They can also connect an [identity service](external.md), so people sign in with an
account they have elsewhere. All of this is optional.

A session lasts eight hours at most. It has a key of its own that stays on the
computer where the person signed in. Every request is signed with it.

## Roles

An account *holds* roles. Holding one changes nothing until it is activated, for
60 minutes unless stated otherwise and for eight hours at most.

| Role | Allows | Fresh proof |
|---|---|---|
| `operation` | Start, [update](updates.md) or ask a Cube to stop, restart the server, update it, [protect it](protection.md) | yes, for another version of Qubefabric, the firewall and stricter settings |
| `forced-end` | End a Cube that does not stop in time, cut off connections for an update | yes |
| `commands` | [Run commands](cubes.md#a-command-in-a-running-cube) in a running Cube, and so see and change everything in it | yes |
| `incidents` | [Cut a Cube off](incidents.md) if something is wrong with it, and take that back | yes, for taking it back |
| `image-trust` | Decide whose signatures count for images, accept and replace them, import Cubes, decide about the [care](care.md) for Cubes | yes, for a new key |
| `connections` | Decide which Cubes may reach each other | yes, for a new permission |
| `internet` | Decide what Cubes may reach on the internet and in your own network, what can be reached from there, and [who sees a website](internet.md) | yes, for anything new |
| `keys` | Connect the server to a key management service, and export Cubes with their keys | yes |
| `data-deletion` | Delete Cubes, volumes, secrets and exports for good, and replace data from a backup | yes |
| `logs` | Move the [logs](logs.md), decide how long they are kept, send them to another server. Decide about the [assistant](assistant.md) | yes |
| `accounts` | Decide who may sign in, with which passkeys, and which [identity service](external.md) vouches for people | yes, for letting somebody in |

*Fresh proof* means that the passphrase or the passkey is asked for again, or the identity
service, for this very order.

With a new version, a role can be added that nobody holds yet. Whoever holds `accounts` gives
it, in the browser on the page **User management**, **People** under **Change roles**. For yourself, press
**Take it** under **User management**, **Roles**. The web interface also offers it where a role is missing.

An order that was confirmed while the role was active remains valid.

## Preview and confirmation

If anything changes between preview and confirmation, for example because the
Cube was restarted, the order is refused and the person looks again. This is also
the case if everything reads the same afterwards, for example because a key was
withdrawn and accepted again.

Every preview names its order. If the answer gets lost, `qf order <name>` shows what
became of it. This question never carries anything out. After a restart of the
service, the audit still knows the answer. If the result was never recorded, it is
shown as unclear.

## Ending by force

`qf cube stop <name> --force` asks the program first and gives it the time from its
manifest. Only then it is ended. If an earlier stop has already asked, the time counts
from then. The preview says which of the two applies.

If it is unclear whether a process still belongs to a Cube, nothing is ended and
nothing is reported as ended.

## The audit

`qf audit` shows who did what, when and with which result. Refused orders and
failed sign-ins are listed as well.

Every entry contains the checksum of the one before it. A change or a gap is
shown as a warning.

**What cannot be recorded does not happen.** If the disk is full, no Cube
starts. An orderly stop, withdrawing trust from a key and signing out remain
possible, with a warning about the gap.

Running Cubes are stopped then as well. The server warns long before that, see
[logs](logs.md).

**Limit:** whoever is root on a single server can replace the complete audit and
can also start programs without Qubefabric. Protection against that needs a
separate log server, which can receive a [copy](logs.md#send-logs-to-another-server).

## If something is lost

| Lost | What to do |
|---|---|
| Session, or the computer it was on | Sign in again. The old session ends after eight hours, or at once when the service restarts. |
| Personal key or passphrase | Create a new key. As root, run `qf-setup start-over <account> <public key>`. It forgets all accounts, trusted image keys, permitted connections and websites with their keys. Cubes keep running without connections and the audit continues. |

Old sessions of a replaced key end at once.
