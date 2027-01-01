# Protect the server itself

Cubes are separated from the server and from each other in any case. This page is about the
server around them. All of it is **off at first**, and every part has its own switch. In
the web interface, it is on the page **Firewall**.

## The firewall

```sh
qf role activate operation
qf server firewall on
qf server firewall keep
```

| What gets in | Who |
|---|---|
| SSH, on whatever port it listens | Everybody, or the networks after `--from` |
| The web interface, port 7443 | The same |
| Websites and certificates, ports 443 and 80 | Everybody |
| Ports that you have [opened](internet.md) for Cubes | Everybody. New ones are added within seconds |
| Ports after `--open` | Everybody, or one network |
| Answers to what the server has asked for, and `ping` | |
| Everything else | Gets no answer |

For example, a database on the server itself that one network may use, and WireGuard:

```sh
qf server firewall on --from 198.51.100.0/24 --open 5432@203.0.113.0/24,51820/udp
```

### You cannot lock yourself out

A new firewall is only **tried for two minutes**. Open a second SSH connection in that
time. If that works, confirm it with `qf server firewall keep` or the button on the page.
Without that, the one before comes back by itself.

### Together with other firewalls

It can only refuse, never allow. What ufw, firewalld or your provider refuse stays refused.
It uses a table of its own in nftables and does not touch those of others. After a restart
of the server, it is there again as soon as Qubefabric runs.

## Stricter settings

```sh
qf server harden --ssh-passwords refused --kernel strict
qf server harden --ssh-passwords allowed --kernel usual
```

| Setting | Effect |
|---|---|
| `--ssh-passwords refused` | SSH only accepts keys. Refused as long as nobody has one. Who is signed in stays so |
| `--kernel strict` | Ordinary users of the server learn no addresses of the kernel, cannot read its messages or load programs into it, and cannot look into processes of others. Messages from the network cannot change its routes |

The files are `/etc/ssh/sshd_config.d/10-qubefabric.conf` and
`/etc/sysctl.d/90-qubefabric.conf`. Removing Qubefabric removes them.

## Limits

- The firewall decides about what comes in, not about what programs of the server send. For
  Cubes, that is on the page [Egress](internet.md).
- Other container systems on the same server bring rules of their own. The firewall here
  does not see what they pass on.
