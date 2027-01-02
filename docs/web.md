# The web interface

It offers the same functions as the command line and follows the same rules:
preview, role, confirmation, audit.

## Opening it

There are two ways. Both can be used at the same time.

### From the internet

The server gets a name and a certificate for it. Role `internet`:

```
qf address set qubefabric.example.org
```

The web interface is then at `https://qubefabric.example.org:7443`, for everybody who can
reach the server. The server fetches the certificate from Let's Encrypt and renews it in
time, exactly as for [websites](internet.md). `qf server` shows how far it is. With a
certificate of your own, add `--certificate <file> --key <file>`.

| Needed | Why |
|---|---|
| A name that leads to this server | Certificates and passkeys are made for names, not for IP addresses |
| Port 7443 open for TCP | The web interface |
| Port 80 open for TCP | The authority looks for a proof there, now and about every two months. Not needed with a certificate of your own |

**No name of your own?** `<IP address with hyphens>.sslip.io` leads to this address, for
example `203-0-113-7.sslip.io`. sslip.io is a free service of others. Whoever runs it could
lead the name somewhere else, so take a name of your own for more than a test.

**Firewalls:** Qubefabric opens its ports but changes no firewall. The
[installer](installation.md) adds the rules on the server. Many providers have another
firewall in front of the server, which is set in their customer area.

A passkey belongs to the name under which it was added. If you change the name, add new
ones. `qf address clear` closes this way again. The name is not part of a backup.

The page **Ingress**, **This interface** offers the same.

### Through a tunnel

At `http://localhost:7480` the web interface always answers, but only on the server
itself. From another computer, a tunnel brings you there:

```
ssh -L 7480:localhost:7480 <server>
```

As long as this runs, open `http://localhost:7480` in a browser on your computer.
No port is opened to the network, and no certificate is needed. This also helps if the
certificate has expired. Passkeys for this way are separate ones.

## Finding your way

Every page is divided into short ones. On a wide screen, they are listed in the navigation
below the page that is open. On a narrow one, they are in a row above the content.

| Page | Below it |
|---|---|
| New Cube | Templates, Docker, Compose or Kubernetes, Image of your own |
| A Cube | State, Usage, Output, Commands, Connections, Storage, Versions, Cut off |
| Images | On this server, Fetch an image, Daily checks, Trusted keys |
| Storage | Partitions, Disks, What goes where, Volumes, Secrets, Key management, Backup folder |
| Backups | Schedule, Restore, Export and import |
| Connections | Allowed, What happened |
| Ingress | State, Websites, Open ports, This interface, Usage, Visits |
| Egress | Permissions, Gateway, Usage, What happened |
| Firewall | Access, Stricter settings |
| Alerts | Current issues, Receivers, Limits |
| Updates | Under way, Qubefabric, Packages, Daily check, Maintenance |
| Logs | Audit, Orders, Folder and time, Forwarding |
| Assistant | Questions, Language model |
| User management | People, Roles, Identity service |
| Account | You, Sign-in |

Each of them has an address of its own, such as `#storage/secrets`, for a bookmark.

## The first sign-in

People sign in with a *passkey*: the browser asks for a finger, a face, a PIN or a
hardware key. The first one is added on the command line, with the personal key:

```
qf login admin --key admin.key
qf role activate accounts
qf passkey add laptop
```

The answer contains an address. It works once and for ten minutes. Open it in the
browser that is to have the passkey. If the server has a name on the internet, the
address begins with it.

Every device can have one of its own. `qf passkey remove <name>` ends sessions that
were opened with it at once. Whoever is signed in can also do this on the page
**Account**, **Sign-in**. Your name at the bottom of the navigation opens a menu that leads there.

## What a passkey can do

| | Personal key | Passkey |
|---|---|---|
| Sign in | command line | web interface |
| Fresh proof for critical orders | yes | yes |
| Withstands quantum computers | yes | not yet, browsers do not offer it |
| Can be copied | whoever has file and passphrase | only by its provider, if it is a synced one |

A signature only counts at the moment it is made, so a recording does not help
anybody later. The account shows whether a passkey stays on one device or whether its
provider copies it to others.

## How it works

`qf-web` hands out the pages and passes messages on to `qf-api`. It has no rights and
knows no keys. Every request is signed in the browser with the key of the session,
which can be used there but not read. `qf-api` checks it exactly like a request of the
command line.

A confirmation covers the order and the text that was shown. The browser and the
server calculate its checksum independently of each other.

Other web pages get nothing: requests must come from the page itself, under its own
name.

From the internet, only TLS 1.3 is accepted, with a key exchange that withstands quantum
computers if the browser knows it. The certificate itself does not yet. Whoever comes
without encryption is sent to the encrypted page. One address gets a limited share of all
connections, and those through a tunnel have places of their own.

## Further people

`qf account add <name> --key <public key> --roles <role,role>` lets another person
sign in. They create their key themselves with `qf account key <file>` and only
hand over the public part. This is always optional. Whoever removes accounts can
never remove the last one that decides about accounts.

**Change roles** on the page **User management**, **People** decides anew what somebody may do. A role that is
taken away does not count from that moment on, even if it was active. The same on the
command line: `qf account roles kim operation,logs`.

## Your roles and your key

Your name at the bottom of the navigation opens a menu: your account, how you sign in, and
which roles are active and for how long. You can end one role early, or all of them, and sign
out. **User management**, **Roles** shows all roles, who holds them, and activates yours.

Your personal key can be replaced, for example if somebody may have seen its file. Create
a new one with `qf account key new.key` and hand over its public part, on the page
**Account**, **Sign-in** or with `qf account replace-key new.pub.pem`. The former key is refused at once.
If you have lost your key, sign in with a passkey to do this. Without either of them,
see [installation](installation.md).

## Images

A Cube needs an image. On the page **Images**, **Fetch an image** you give its name, for example
`docker.io/library/nginx:1.29`. The server fetches it, lists its packages and asks for
their known weaknesses. **Look and accept** shows all of that. Only when you have
confirmed it with your passkey may the image run. **Use it** leads to a new Cube, with
the settings that the image needs.

For a new version of a Cube, fetch and accept the new image, press **Change** on the
page of the Cube and choose it there. For images that are not public, store the
password of your account at the registry under **Storage**, **Secrets** first.

More about it is explained in [trust](trust.md#images-that-the-server-fetches).

Images in use are checked every day for new weaknesses and newer versions. The time can be
changed under **Daily checks**. On the page of a Cube, **Versions** shows what was found, installs
a newer version and decides what happens by itself, see [care](care.md).

## Websites and ports

Under **Ingress**, **Websites**, each website has **Settings**: which Cubes show which paths, who
gets in, how large an upload may be and how long an answer may take. Ports for other
programs are opened under **Open ports**, for TCP or UDP. **Egress** decides what Cubes may reach,
on the internet and in your own network. All of it is explained in
[to and from the internet](internet.md).

## From Docker

Under **New Cube**, **Docker** you give the name of an image, such as `redis:8`, or a complete
`docker run` line from its instructions. Qubefabric fetches the image and lets you look at
it and accept it. Then it shows the settings that it has found, and **Start it** starts the
Cube with them. **Change something first** opens them as a form.

| Setting | Where it comes from |
|---|---|
| User | The image. If it wants to begin as root, the user that was made for its program |
| Folders to write to | Those the image names, and empty ones that belong to its program |
| Password | Made up, if the start script of the image wants one. You see it once, before the start |
| Limits | 512 MiB memory, or 1024 MiB for a large image |
| Name, variables, user, memory, command | The `docker run` line, if there is one |

Images are made for platforms on which a program may do more, so these are good guesses and
no promises. If a Cube ends right after its start, its output usually names what is missing.

| Not taken over | What to do |
|---|---|
| Files from your computer (`-v ./site:/…`) | Add single files under **Files** in the form. For many, build an image that contains them |
| Ports (`-p`) | Publish a website or open the port on the page **Ingress** |
| Networks and links | Allow the connection on the page **Connections** |
| Helm charts | Let Helm write the files with `helm template` first |

A **Compose or Kubernetes** file can be read on the page beside it, together with the files that it
names. Each of its programs becomes a Cube, see
[settings](cubes.md#coming-from-docker-compose-or-kubernetes).

A folder whose content is to be kept needs a [volume](volumes.md), and so a KMS. Without one,
its content is lost at every stop. The page says so before the start.

On the command line, fetch and accept the image first:

```
qf image suggest <digest> > redis.json
qf cube start redis --manifest redis.json --images <folder>
```

`qf image list` shows digest and folder.

## Templates

**New Cube** also offers settings that are filled in already: a web server, the database
PostgreSQL and a tool box for trying things. Each one leads in three steps to a running
Cube: fetch the image, look at it and accept it, describe the Cube. You can change
everything before the start.

| Template | Image | Good to know |
|---|---|---|
| Web server | `nginxinc/nginx-unprivileged` | Port 8080 |
| PostgreSQL | `postgres` | Port 5432. Its data is only kept if the server is connected to a KMS |
| S3 storage | `rustfs/rustfs` | Port 9000. See [disks and partitions](storage.md#s3-storage) |
| Tool box | `busybox` | Waits and does nothing |
| Ingress | `envoyproxy/envoy` | On the page **Ingress** |

**Describe it yourself**, under **Image of your own**, begins with an empty form.

The form has several sheets: name and image, program, variables and files, data, health,
protection and limits. You can change between them as you like, nothing is lost. On the sheet
**Manifest** you can read the settings from a manifest file, or show what you have entered as
one.

## Ingress and egress

They belong to Qubefabric and serve all other Cubes. The first page shows them in a table
of their own.

| Page | What it is | What you decide there |
|---|---|---|
| Ingress | The Cube that receives the visitors of websites | Its settings, websites, certificates, open ports, the address of this interface |
| Egress | The gateway, a program of Qubefabric in the network of the server | What Cubes may reach, its limits, a restart |

More about both: [to and from the internet](internet.md).

## Working with a Cube

| Button | What it does |
|---|---|
| Start | Starts a stopped Cube with the settings and the image of its latest run |
| Restart | The same for a running one, once nobody is connected to it any more |
| Change | Opens its settings as a form. Another image can be chosen there as well |
| Delete | Deletes a stopped Cube with its volumes and everything permitted to it |
| Run it now | For a Cube with [times](cubes.md#times): does not wait for the next one |
| Run it, under **Commands** | Runs a [command](cubes.md#a-command-in-a-running-cube) in the Cube and keeps a record of it |

The form under **Change** contains all [settings](cubes.md): files, health check, times and
limits as well.

Passwords are stored under **Storage**, **Secrets**, or while a Cube is described. They are
never shown again.

## Backups

On the page **Backups** you decide once when they are made. Folders are created by themselves
inside of the one that you choose under **Storage**, **Backup folder**. **Restore** brings a
Cube back, or everything that is missing, and tries out a Cube from a backup without touching
the present one. **Export and import** takes a Cube to another server. What of a Cube belongs into backups is
decided on its own page, under **Storage**. More about it: [backups](backup.md).

## Alerts

Under **Alerts**, **Receivers** you decide who gets a mail or a message when something is wrong.
The number in the navigation counts Cubes marked red and receivers whose latest delivery
failed. Select an affected Cube under **Current issues** to see its details and output.
More about it: [alerts](alerts.md).

## What is going on

| Page | What it shows |
|---|---|
| Cubes | Host load above the list of Cubes and virtual machines, with Ingress and Egress below |
| Page of a Cube | Its state. **Usage** and **Output** are below it. New lines appear by themselves |
| Logs | Who did what, with a search over all entries |

Select a row or its arrow to see the current state without leaving the list. **View output**
shows the latest eight lines. The Cube name and **Details** both open the full page.
On a narrow screen, open the menu next to the logo to switch pages, and the type stands
below the name. A reading of the host above 80 percent is marked **high**.

## The server itself

| Page | What you decide there |
|---|---|
| Updates | Newer versions of Qubefabric and of the [packages of the system](updates.md) |
| Firewall | What gets [into the server](protection.md), and stricter settings of SSH and the kernel |
| Logs | How long [logs](logs.md) are kept, and which other server gets them |
| Alerts | Who is [told](alerts.md) about what, and from which limits on |

The charts show averages of one minute for up to 24 hours. They are kept in memory, so
they begin anew after a restart of the server. For a Cube, 100 % of the processor is one
core. The search in the output covers the latest 2 MiB that a Cube has written.

Pages renew themselves every few seconds, unless you are filling something in. Only what has
changed is replaced, so you can go on reading and pressing in the meantime.

## Limits

- The interface is as trustworthy as the computer it is opened on. For a tunnel, a program
  that uses port 7480 there first could show a page of its own. The same is true for
  somebody who may start programs on the server while Qubefabric is not running.
- Passkeys need a browser from 2023 or later.

## Working on it

The sources are in `clients/web/src`, written in TypeScript without any package. The
scripts in `clients/web/dist` are made from them and are part of the program `qf-web`,
so building Qubefabric needs no Node.js. After a change:

```
sh tools/check-web.sh write
```
