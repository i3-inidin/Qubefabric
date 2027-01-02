# Signing in through an identity service

People can sign in to the web interface with the account they have elsewhere, for
example in Microsoft Entra ID, Keycloak, Authentik or Okta. The service has to speak
OpenID Connect.

It is **optional**, and it never replaces the local way: whoever has a personal key or a
passkey gets in without it. If the service fails, they can still do everything.

## Who decides what

| Question | Decided |
|---|---|
| Who is this person? | by the service |
| To which groups do they belong? | by the service |
| Who gets in here? | by you, for single people or for groups |
| Which roles do they hold? | by you |
| Which role is active? | by the person, [for a limited time](permission.md#roles), as always |

Connecting a service lets nobody in by itself.

## Connecting it

1. Create an application for websites at the service, sometimes called a client.
2. Allow this way back there. The page **User management**, **Identity service** shows it for your server:
   `https://<your server>/external`
3. Note the name of the application (client ID) and its secret.
4. Open **User management** in the web interface, then **Identity service** and **Connect**, and fill both in.

| Service | Address (issuer) | Groups |
|---|---|---|
| Microsoft Entra ID | `https://login.microsoftonline.com/<tenant>/v2.0` | Add the groups claim to the ID token. It sends the object ID of a group, not its name. |
| Keycloak | `https://<host>/realms/<realm>` | Add a mapper of the kind *Group Membership* with the name `groups`, without the full path. |
| Authentik | `https://<host>/application/o/<application>/` | They are part of the scope `profile`. |
| Okta | `https://<name>.okta.com` | Add a groups claim to the ID token. |

The address has to be written exactly as the service writes it, with or without `/` at
the end. These are notes on their documentation. Only an imitation of such a service has
been tested so far.

The same on the command line, which asks for the secret:

```sh
qf role activate accounts
qf external set --issuer https://id.example.org/realms/one --client server-1
qf external status
```

## Letting people in

**One person.** They try to sign in once and are refused. After that, they appear on the
page **User management**, **Identity service**, and you let them in with the roles you choose. If they have an account
already, name that. It keeps its roles, and the service opens it as well.

**A group.** Name it exactly as the service does, and choose roles for it. Every member
gets an account of their own with the first sign-in, so the audit names people and not
groups.

```sh
qf external let-in 8f3a-41c7 --as kim --roles operation,logs
qf external group operators --roles operation
qf external group operators off
qf external unlink kim
```

Two roles are never given by a group: `accounts` and `image-trust`. Whoever keeps the
groups elsewhere could take this server over with them. Give these roles to a person.

## When somebody leaves

A session that was opened through the service lasts 60 minutes at most. Then the service is
asked again. Whoever does not belong to a group any more is refused, and their account is
removed. The time can be changed, from 5 minutes to eight hours.

Within this time, a change at the service is not noticed here. If it has to be at once,
take the group or the account away here: that ends their sessions immediately.

## Confirming with the service

Some orders need a [fresh proof](permission.md#roles). Without a passkey, the service
provides it: a window opens there, and the person proves themselves again.

- The answer is tied to exactly this order, and cannot be used for another one.
- The service has to say when the person has proven themselves (`auth_time`), and that must
  have just happened. Otherwise a browser that is still signed in there would be enough.
- Some services do not send this. In Microsoft Entra ID, it is an optional claim. You can
  do without it, and the preview warns you about what that means.

Whoever was let in as a person can also add a passkey and then confirm with that.

## How it is protected

- The browser gets a code that only works once, and only together with a secret number of
  this browser (PKCE).
- The server exchanges the code itself, over a connection with the certificate of the
  service, and reads the answer there. Nothing that the browser says about a person is
  believed.
- The answer is tied to the key of the session.
- The secret of the server is encrypted on its disk, like [other secrets](volumes.md).
- No access token is kept, and nothing else is asked at the service.

## Not covered

| Missing | Instead |
|---|---|
| Signing in on the command line through the service | a personal key |
| More than one service | connect them at the service, most can do that |
| LDAP and SAML | a service such as Keycloak translates them |
| The last administrator through the service only | they always need a personal key, so nobody is locked out |
