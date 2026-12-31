# The web interface

It offers the same functions as the command line and follows the same rules:
preview, role, confirmation, audit.

## Opening it

It is reachable at `http://localhost:7480`, but only on the server itself. From
another computer, a tunnel brings you there:

```
ssh -L 7480:localhost:7480 <server>
```

As long as this runs, open `http://localhost:7480` in a browser on your computer.
No port is opened to the network, and no certificate is needed.

## The first sign-in

People sign in with a *passkey*: the browser asks for a finger, a face, a PIN or a
hardware key. The first one is added on the command line, with the personal key:

```
qf login admin --key admin.key
qf role activate accounts
qf passkey add laptop
```

The answer contains an address. It works once and for ten minutes. Open it in the
browser that is to have the passkey.

Every device can have one of its own. `qf passkey remove <name>` ends sessions that
were opened with it at once. Whoever is signed in can also do this on the page
**Account**, which opens with a click on your name at the top.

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

## Further people

`qf account add <name> --key <public key> --roles <role,role>` lets another person
sign in. They create their key themselves with `qf account key <file>` and only
hand over the public part. This is always optional. Whoever removes accounts can
never remove the last one that decides about accounts.

**Change roles** on the page **Account** decides anew what somebody may do. A role that is
taken away does not count from that moment on, even if it was active. The same on the
command line: `qf account roles kim operation,logs`.

## Your roles and your key

Every page shows at the top which of your roles are active. There you end one before its
time, or all of them.

Your personal key can be replaced, for example if somebody may have seen its file. Create
a new one with `qf account key new.key` and hand over its public part, on the page
**Account** or with `qf account replace-key new.pub.pem`. The former key is refused at once.
If you have lost your key, sign in with a passkey to do this. Without either of them,
see [installation](installation.md).

## Images

A Cube needs an image. On the page **Images** you give its name, for example
`docker.io/library/nginx:1.29`. The server fetches it, lists its packages and asks for
their known weaknesses. **Look and accept** shows all of that. Only when you have
confirmed it with your passkey may the image run. **Use it** leads to a new Cube.

For a new version of a Cube, fetch and accept the new image, press **Change** on the
page of the Cube and choose it there. For images that are not public, store the
password of your account at the registry under **Storage** first.

More about it is explained in [trust](trust.md#images-that-the-server-fetches).

## Working with a Cube

| Button | What it does |
|---|---|
| Start | Starts a stopped Cube with the settings and the image of its latest run |
| Restart | The same for a running one, once nobody is connected to it any more |
| Change | Opens its settings as a form. Another image can be chosen there as well |
| Delete | Deletes a stopped Cube with its volumes and everything permitted to it |

Passwords are stored under **Storage**, or while a Cube is described. They are
never shown again.

## Backups

On the page **Backups** you decide once where they go and when. The same page brings a
Cube back, or everything that is missing. More about it: [backups](backup.md).

## Alerts

On the page **Alerts** you decide who gets a mail or a message when something is wrong.
More about it: [alerts](alerts.md).

## What is going on

| Page | What it shows |
|---|---|
| Cubes | All Cubes with what they use, and processor, memory and disk of the server |
| Page of a Cube | The same for this Cube, and its output. New lines appear by themselves |
| Audit | Who did what, with a search over all entries |

The charts show averages of one minute for up to 24 hours. They are kept in memory, so
they begin anew after a restart of the server. For a Cube, 100 % of the processor is one
core. The search in the output covers the latest 2 MiB that a Cube has written.

Pages renew themselves every few seconds, unless you are filling something in.

## Limits

- The interface is as trustworthy as the computer it is opened on. A program that
  uses port 7480 there first could show a page of its own. The same is true for
  somebody who may start programs on the server while Qubefabric is not running.
- Passkeys need a browser from 2023 or later.

## Working on it

The sources are in `clients/web/src`, written in TypeScript without any package. The
scripts in `clients/web/dist` are made from them and are part of the program `qf-web`,
so building Qubefabric needs no Node.js. After a change:

```
sh tools/check-web.sh write
```
