# Qubefabric

**A platform that runs containers and virtual machines on your own servers and
controls every connection between them.**

> [!WARNING]
> **Prototype in development.** Not released for operation. Do not use it with
> real data. Much of what this page describes is planned and not built yet.

[Where we are](#where-we-are) · [Try it](#try-it) · [Why](#why) · [How it works](#how-it-works) ·
[Functions](#functions) · [Protection levels](#protection-levels) ·
[What it does not do](#what-it-does-not-do) · [Technology](#technology)

<br>

## Where we are

**Last updated: 1 January 2027**

The first goal is a prototype for a single server running Debian 13. All of its parts
are built. Next comes a complete test on a real server, before work on several servers
begins.

| Area | What you can do afterwards | State |
|---|---|---|
| **1 · A Cube runs** | Install Qubefabric, start a verified container image, look at its state, stop it | 🟢 Finished |
| **2 · Protected connection** | Let an application use a database over an encrypted connection, while a third Cube is kept out | 🟢 Finished |
| **3 · Lasting operation** | Keep data on encrypted volumes, and find everything running again after a restart | 🟡 In review |
| **4 · Web interface** | Sign in, create Cubes, allow connections, read logs in the browser | 🟡 In review |
| **5 · Reachable from outside** | Publish a website, allow or block access to the internet | 🟡 In review |
| **6 · Updates** | Update Cubes and the server itself | 🟡 In review |
| **7 · Complete single server** | Do everything in the browser: fetch images, change Cubes, run virtual machines, back up and bring back, manage accounts, get certificates and alerts, react to incidents | 🟡 In review |
| **Several servers** | Run everything above across servers and providers | ⚪ After the test of the single server |
| **30-day test** | Test the complete system on real machines before any release | ⚪ At the end |

🟢 finished · 🟡 in progress or in review · ⚪ planned

Every change is tested on GitHub with real containers and a complete Debian 13 server.

<br>

## Try it

You need a new server or virtual machine **without real data**: Debian 13, a 64-bit PC
processor, 2 GB of memory (4 GB are better) and 10 GB of free disk. Sign in with SSH, as
root or as a user who may use `sudo`, and enter:

```sh
curl -fsSLO https://raw.githubusercontent.com/i3-inidin/Qubefabric/area-6/install.sh
sh install.sh
```

The script asks a few questions, then installs everything by itself in a few minutes. At
the end it leads you to the web interface in your browser, with two small Cubes to try
things out. Call it again to update or to remove everything.

What it does in detail: [installation](docs/installation.md). Every step by hand:
[try a Cube](docs/try-a-cube.md).

<br>

## Why

Running a service on one server is easy. It gets hard when the database moves to a
second server, the entrance stays with another provider, and the same access rules
should still apply everywhere.

Today this usually takes Kubernetes and a collection of additional products for
network rules, encryption, identities, secrets and auditing. Each has its own
configuration, and a small team has to keep all of them working together.

Qubefabric is meant to bring these tasks into one platform:

- **Closed by default.** No Cube can reach another one until somebody allows it.
- **Encrypted everywhere.** Connections between Cubes are protected against today's
  attackers and against future quantum computers.
- **One person is enough.** No task requires a second administrator when you run
  your own installation.
- **No dependency on a cloud.** It runs on your own machines, on rented ones, or on
  both together.

Qubefabric is a platform of its own. It is not a Kubernetes distribution and does
not offer the Kubernetes interface.

<br>

## How it works

The unit of Qubefabric is the **Cube**: an application together with its own
protective boundary. The application inside stays unchanged. Identity, encryption
and access rules are enforced at the boundary.

```mermaid
flowchart LR
    I["Internet"] --> G["Entrance"]
    subgraph Q["Qubefabric"]
        G ==>|"allowed, encrypted"| W["Cube<br/>Web server"]
        W ==>|"allowed, encrypted"| D["Cube<br/>Database"]
        X["Cube<br/>Another application"] --x|"not allowed"| D
    end
```

For every connection, Qubefabric asks three separate questions:

1. **Who is it?** Every start of a Cube gets a new identity. Neither a name nor a
   network address is enough.
2. **Is it allowed?** A signed permission names both sides, the direction and the
   port.
3. **Is it protected?** Both ends check the connection themselves. If a permission is
   withdrawn, connections that are already open end as well.

<br>

## Functions

This is the complete picture. The right column shows when a function arrives.
**Later** means that it is designed, but follows after the prototype.

### Running applications

| Function | What it means | When |
|---|---|---|
| Cubes from container images | Runs ordinary container images without changing them | 🟢 Area 1 |
| Approved software only | An image starts only if you have accepted and signed exactly this content. You see its packages and their known weaknesses first | 🟢 Area 1 |
| Profiles | One place per Cube for protection, limits, storage, backup and updates. Each setting does exactly one thing | 🟡 Area 7 |
| Groups | Several Cubes act as one service, sharing the load or with one active member | Several servers |
| [Virtual machines](docs/machines.md) | A complete operating system in a Cube, under the same rules. With screen and keyboard in the browser | 🟡 Area 7 |
| Graphics cards | Assigns a card to one tenant, for example for an AI model server | Later |
| Health, times and commands | See whether a Cube really works, let it run at certain times, and run a command in it with a record | 🟡 Area 7 |
| Coming from Docker, Compose or Kubernetes | Reads existing files and fills in the settings for each service. It names what needs a decision | 🟡 Area 7 |
| Newer versions | Looks every day whether there is a newer version of an image. Shows it, tells you, or installs it | 🟡 Area 7 |
| [Extensions](docs/extensions.md) | Helpers with rights of their own that work on the volumes of a Cube, such as a virus scanner | 🟡 Area 7 |

### Connections

| Function | What it means | When |
|---|---|---|
| Encrypted connections | Between all Cubes, even on the same server | 🟢 Area 2 |
| Rules between services | By service, direction and port, not by network address | 🟢 Area 2 |
| Entrance and exit | Publish a service. Outgoing internet access is off until you allow it | 🟡 Area 5 |
| Certificates | Fetched from Let's Encrypt or another authority and renewed in time, or brought by you | 🟡 Area 7 |
| Several locations | Servers of different providers without a shared private network | Several servers |

### Data

| Function | What it means | When |
|---|---|---|
| Encrypted volumes | The keys are kept in a key management service of your choice, never on the same server: OpenBao, AWS, Azure, Google or OVHcloud. A stolen server is locked out there | 🟡 Area 3 |
| [Disks and partitions](docs/storage.md) | Divides free room of the disks into partitions for volumes, machines, backups, logs or S3 storage. Mirrored on two disks if you like | 🟡 Area 7 |
| Automatic start | Everything that is supposed to run starts again after a crash or a restart of the server | 🟡 Area 3 |
| Copies on several servers | A volume survives the loss of a server | Several servers |
| Databases with failover | The database decides which member writes. Qubefabric follows and directs the connections | Several servers |
| Backup and restore | Several times a day to a folder on another disk, kept for days, weeks and months. One Cube comes back, or everything that is missing. A backup can be tried out next to the running Cube | 🟡 Area 7 |
| Move a Cube | Export it with its data, protected by a passphrase, and import it on another server | 🟡 Area 7 |
| Export and import | A tenant can take data and configuration to another installation | Later |

### Administration

| Function | What it means | When |
|---|---|---|
| Command line | Starting, stopping and trusting a key show a preview first and are only carried out after confirmation | 🟢 Area 1 |
| Temporary rights | After signing in, you can always look. Rights to change something are activated for a limited time | 🟢 Area 1 |
| Audit | Records who did what. A server that cannot write it stops all Cubes, and warns long before that | 🟡 Area 3 |
| Web interface | The same functions and the same rules as the command line | 🟡 Area 4 |
| Accounts and roles | Several people with the rights they need | 🟡 Area 7 |
| Sign in with an account from elsewhere | Connect Microsoft Entra ID, Keycloak or another service with OpenID Connect. Let single people in, or groups with roles | 🟡 Area 7 |
| Alerts | A mail or a message when something is wrong, and when that is over | 🟡 Area 7 |
| [Assistant](docs/assistant.md) | A language model of your choice explains what is going on, and suggests changes that you decide about. Optional | 🟡 Area 7 |
| Passkeys and hardware keys | Signing in without a password | 🟡 Area 4 |
| Updates without cut connections | Waits until a Cube is idle. An administrator can still decide to go ahead | 🟡 Area 6 |
| Own use or for customers | Run it for yourself, or as a provider with strictly separated tenants | Later |

### Security incidents

| Function | What it means | When |
|---|---|---|
| Known weakness | Images in use are checked every day. A weakness is reported, and stops no service unless you have decided that | 🟡 Area 7 |
| Strange behavior | Notices programs that do not come from the image, and attempts to reach what is not permitted | 🟡 Area 7 |
| Attack on a vulnerable service | If it is reachable from the internet, it is isolated at once. This can be configured | 🟡 Area 7 |
| Graded reaction | From an alert to complete isolation, by a person or by the server. An isolated Cube is kept for investigation | 🟡 Area 7 |
| Several voting servers | Four servers decide together. One of them may fail or lie without gaining control | Several servers |

<br>

## Protection levels

Every Cube carries a label. It says how much protection the data needs, and nothing
else. Availability, backup and maintenance are set separately.

| Label | Meant for |
|---|---|
| **L1 · Basic** | Public or uncritical data |
| **L2 · Internal** | Internal data, limited damage |
| **L3 · Confidential** | Data whose loss would cause considerable damage |
| **L4 · Strictly confidential** | Especially sensitive data that could threaten the existence of an organization |

A higher label requires stronger isolation and a server that can prove it. L0 is
reserved for replaceable parts of the platform itself, such as the entrance.

The prototype accepts L1 and L2 so far, and only for trying things out. What separates
them is explained in [labels](docs/labels.md).

<br>

## What it does not do

- **It does not look into applications.** Users, tables and content inside a Cube are
  the business of the application. Qubefabric does not rebuild functions that a
  product already has.
- **It does not make legal promises.** Whether an installation meets a law or a
  standard is judged by its operator.
- **It cannot stop authorized people from abusing their rights.** It makes taking over
  an account harder and records what happens.
- **It does not bring its own operating system.** It runs on an existing Linux, which
  it can harden if the server is reachable from the internet.
- **It does not protect a server from itself.** Whoever fully controls a server can
  change what runs there.

<br>

## Technology

| Part | Choice |
|---|---|
| Own code | Rust, the web interface in TypeScript |
| Signatures | ML-DSA-65, made to withstand quantum computers |
| Connections | TLS 1.3 with X25519MLKEM768, ML-DSA-65 and AES-256-GCM |
| Volumes | LUKS2 with AES-256-XTS, keys wrapped by an external key management service |
| Containers | OCI images, started with `runc`, or with gVisor for L2 |
| Server | Debian 13 for the prototype, Ubuntu 24.04 is planned as well |

Tests run on GitHub with every change, including a complete virtual machine that is
installed, restarted and cleaned up again.

### Layout of the repository

| Folder | Content |
|---|---|
| `crates/<module>/` | Library per module: public interface, rules, adapters |
| `apps/<program>/` | Start and wiring of a program, no decisions |
| `clients/cli/` | Command line |
| `kernel/` | Kernel programs |
| `tests/` | Tests across modules |
| `tools/` | Build and quality checks |
| `docs/` | Technical documentation |

Folders appear once they have content. All quality checks run with one command:

```sh
sh tools/check.sh
```

<br>

## License

AGPL-3.0-only, see [LICENSE](LICENSE). The folder `kernel/` will be GPL-2.0-only and
gets its own license text together with its first content.
