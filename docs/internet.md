# To and from the internet

No Cube reaches the internet, and none is reached from there, until you allow it.
Everything below needs the role `internet`. Permitting needs a fresh proof as well,
withdrawing does not.

In the web interface, the page **Egress** shows the way out and the page **Ingress** the
way in. Everything below can be done there as well.

```
qf role activate internet
qf internet list
```

## Letting a Cube out

```
qf internet allow app
qf internet allow app --to api.example.org:443
qf internet withdraw app
```

Without a target, the Cube may reach everything on the internet. If you want it
narrower, name one or more targets:

| Target | Meaning |
|---|---|
| `*` | everything, the same as no target |
| `example.org` | this name |
| `*.example.org` | all names below it, not the name itself |
| `192.0.2.1`, `192.0.2.0/24`, `2001:db8::/32` | one address, or a range of them |
| `10.0.0.5:5432`, `192.168.1.0/24` | a service in your own network, see below |
| any of these with `:443` | the same, but only this port. With IPv6: `[2001:db8::1]:443` |

What a program sends to the internet, and whether it encrypts it, is up to the
program. The gateway carries the data without looking into it.

**Names go by their address.** A program asks for a name, gets an address and connects
to it. The gateway remembers which Cube got which address for which name. If a provider
serves other names at the same address, the Cube can reach these as well. The preview
says so.

A program may use an address for as long as it runs. If the gateway is replaced in the
meantime, it looks the permitted names up again. That does not help for `*.example.org`:
there, the program has to ask for the name again.

**IPv6.** A Cube has no address of its own on the internet, it goes out with the one of
the server. If the server has IPv6, so have the Cubes. Programs that find both kinds of
addresses for a name take IPv4.

**Services in your own network**, such as a database on another server, need a rule that
names their address or range. `*`, `0.0.0.0/0` or a name never open the way to a private
address. Otherwise whoever decides what a name means could lead a Cube into your network.
If the program uses a name, allow both:

```
qf internet allow app --to 10.0.0.5:5432
qf internet allow app --to db.example.org
```

**This server itself** is only reached through its open ports, and through a rule that
names exactly one address and one port of it, for example `10.0.0.1:5432` for a database
that runs on it without Qubefabric. Such a service must listen at this address.

**Never reached**, whatever is allowed: the addresses at which clouds hand out secrets, and
everything that only has a meaning within one computer or one line.

## Publishing a website

A website needs three things: a name that leads to this server, a certificate for it,
and one Cube that receives the visitors.

**1. Start the Cube `ingress`.** The page **Ingress** leads through it in three steps:
fetch the image, look at it and accept it, start it.

It is an ordinary Cube with this reserved name. The program is
[Envoy](https://www.envoyproxy.io). On the command line, fetch the image
`envoyproxy/envoy` in its variant `distroless`, look at it, accept it and start it like
[any other one](try-a-cube.md), for example with this manifest:

```json
{
  "version": 1,
  "label": "L1",
  "image": "sha256:...",
  "memoryMib": 256,
  "cpuPercent": 200,
  "processes": 64,
  "stopTimeoutSeconds": 30
}
```

It needs no further settings. Qubefabric writes them: names, certificates and where the
pages come from.

**2. Publish the website.**

```
qf site add www.example.org --to web:8080 --automatic
qf site list
```

`web` is the Cube with the pages, `8080` the port at which it listens, without
encryption of its own. The ports 80 and 443 of the server open with the first website and
close with the last one.

The server fetches the certificate from Let's Encrypt and renews it in time. You accept
the terms of that authority with the order. After a minute or two the website works.

### Certificates

| | Fetched by the server | Your own |
|---|---|---|
| Order | `--automatic` | `--certificate www.pem --key www.key` |
| Needs | The name leads to this server, and port 80 can be reached from the internet | Two files in PEM form: the certificate followed by those that vouch for it, and its private key |
| Renewal | When only a third of its time is left | By you. From 14 days before its end, `qf server` and the web interface warn |
| If it fails | The next attempts follow after 1, 2, 4, 8 and 16 hours. `qf site list` names the reason | |

Change a certificate, or from one way to the other, at any time:

```
qf site certificate www.example.org --automatic
qf site certificate www.example.org --certificate new.pem --key new.key
```

The first line also tries again at once. Visitors who are connected keep the former
certificate for up to ten minutes. What takes longer than that, such as a large download,
has to connect again.

**How the server proves that the name is its own.** The authority asks for a certain text
under the name, on port 80. The Cube `ingress` shows it, so it has to run. `qf-certificates`
talks to the authority. It has no rights and never learns the private key of the website.
The authority learns the name and the address of the server, and publishes every
certificate it issues.

**Another authority.** Every one that speaks ACME (RFC 8555) with a proof through port 80
is possible, also one of your own. A file is only needed if the server does not know it:

```
qf site authority https://ca.example.org/acme/directory --certificate ca.pem
qf site authority default
```

This choice is not part of a [backup](backup.md).

### Paths, access, sizes and times

Everything here can be changed while the website is published, and only what you name
changes. In the web interface, it is under **Settings** next to the website.

```
qf site change www.example.org --paths /api=api:8080,/docs=docs:8000/
qf site change www.example.org --from 203.0.113.0/24 --login on
qf site visitor www.example.org anna
qf site change www.example.org --upload 50 --answer 60
qf site change example.org --onward www.example.org
```

| Option | Effect | Without it |
|---|---|---|
| `--to web:8080` | Another Cube has the pages from now on | |
| `--paths /api=api:8080` | `/api` and everything below it comes from another Cube. It sees the whole path. With a slash at the end, `/api=api:8080/`, it sees `/users` for `/api/users`. The longest path that fits counts | All pages come from one Cube |
| `--from` | Only visitors from these networks get in, others get the answer 403 | Everybody |
| `--login on` | Browsers ask for a name and a password. `qf site visitor` lets somebody in, with `--remove` no longer. As long as nobody has a password, nobody gets in | Nobody is asked |
| `--upload 50` | Larger uploads are refused with the answer 413. Programs that do not say how much they send get 411 | Any size |
| `--answer 60` | Longest time in seconds until an answer is complete | As long as the pages need |
| `--silence 900` | So many seconds nothing may be heard of either side | 300 seconds |
| `--onward` | All visitors are sent on to another website | The pages are shown |
| `--strict on` | Browsers only use encrypted connections to this name for a year, also if you change your mind | Browsers decide |

`any`, `none` or an empty text takes an option back.

**What the password is good for.** It keeps strangers away from pages that have no
accounts of their own, such as a test version. The pages do not get to see it. Envoy stores
it in a weak form (SHA-1 without salt), on this server and in backups, so use one of its
own for each website. For programs with accounts, their own sign-in is the better one.

### What a visitor gets

- TLS 1.3 only, with HTTP/2 or HTTP/1.1. Port 80 only sends them on to port 443.
- A key exchange that withstands quantum computers (X25519MLKEM768). Browsers that do
  not know it yet use X25519. The certificate itself does not withstand them, no
  authority issues such ones for browsers yet.
- Whoever asks for a name that is not published gets no answer.
- If a website ends while another one shows the same pages, visitors who are connected
  already may continue for up to ten minutes.

The pages learn the address of the visitor from the header `X-Forwarded-For`. One that a
visitor brings along is replaced. Visits are
in `qf cube log ingress`.

## Opening a port for something else

For everything that is no website, a port of the server leads directly to a Cube:

```
qf port open 25 --to mail:2525
qf port close 25
```

With `/udp` behind the port, it is one for single parcels: `qf port open 53/udp --to
names:5300`. Parcels of the same visitor count as one connection until there was none for
two minutes. The PROXY protocol does not exist for them.

Whoever connects talks to the program itself, so it has to encrypt and to ask who is
there. It does not see the address of the visitor. If it needs that and understands the
PROXY protocol, version 2, add `--proxy-protocol`.

## Looking after the gateway

The gateway carries everything in both directions. It is there by itself, needs no image
and has limits of its own. The page **Egress** shows how it is doing. On the command line:

```
qf internet limit --memory 1024 --processor 200
qf internet limit --memory 1024 --processor none
qf internet restart
```

New limits take effect at once, and nobody is cut off. 100 % are one core. Without a
decision, it may use 1024 MiB and as much of the processor as there is.

A restart cuts off **all** connections with the internet, those of visitors as well, and
needs the role `forced-end`. It is only meant for the case that something hangs.

## What happened

```
qf internet log
```

It shows what was opened, ended and refused, in both directions.

## How it works

```mermaid
flowchart LR
    V[Visitor] --> G[Gateway]
    subgraph S[Server]
        G ==>|encrypted| I[Cube ingress]
        I ==>|encrypted| W[Cube web]
        A[Cube app] ==>|encrypted| G
    end
    G --> T[api.example.org]
```

The *gateway* is a program of Qubefabric in the network of the server. It has a user
number of its own and one single right, to open low ports. For Cubes it is a service
like any other: it has an identity, and each connection is encrypted and checked on both
sides, see [Connections between Cubes](connections.md).

Inside of a Cube the kernel leads every TCP connection and every question for a name to
the endpoint. Everything else that would leave the Cube is refused at once, so that no
program waits in vain.

| Event | Effect |
|---|---|
| A permission is withdrawn, a port is closed | Its open connections are cut off, then success is reported |
| The services of Qubefabric restart | Nobody notices |
| The gateway ends | All connections with the internet are cut off, a new one starts by itself |
| The local authority does not answer | Open connections continue for five minutes at most |

## Limits

- TCP and UDP, no other protocol. Websites are shown over TCP only, so without HTTP/3.
- Certificates for whole groups of names (`*.example.org`) are not fetched. Give your own.
- At most 2048 connections in each direction, 768 of them for one Cube, and 512 visitors
  from one address. The Cube `ingress` receives up to 450 visitors at once.
- Firewalls on this server and in front of it remain your matter. Qubefabric opens no port
  there. The same is true for the name servers that the server uses.
