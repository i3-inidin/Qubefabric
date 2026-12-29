# Qubefabric

**Prototype in development. Not released for operation. Do not use it with real data.**

Qubefabric runs containers as *Cubes* on Linux servers. Every Cube has its own
identity, and connections between Cubes are encrypted and only open when they
have been explicitly allowed.

## Status

The first goal is a prototype for a single server running Debian 13. It is built
in six areas. Each area ends with something you can try out.

| Area | Result | State |
|---|---|---|
| 1 | A Cube runs | built, being reviewed, see [area 1](docs/area-1.md) |
| 2 | Two Cubes talk over a protected connection, a third one cannot | planned |
| 3 | Data and Cubes survive a server restart | planned |
| 4 | Web interface | planned |
| 5 | Reachable from the internet | planned |
| 6 | Updates | planned |

Operation across several servers follows after area 6.

## Layout

| Folder | Content |
|---|---|
| `crates/<module>/` | Library per module: public interface, rules, adapters |
| `apps/<program>/` | Start and wiring of a program, no decisions |
| `clients/cli/` | Command line |
| `kernel/` | Kernel programs, GPL-2.0-only |
| `contracts/` | Versioned messages between modules |
| `tests/` | Tests across modules |
| `tools/` | Build and quality checks |
| `docs/` | Technical documentation |

Folders appear once they have content.

## Checks

```sh
sh tools/check.sh
```

## License

AGPL-3.0-only, see [LICENSE](LICENSE). The folder `kernel/` will be
GPL-2.0-only and gets its own license text together with its first content.
