# Area 1: a Cube runs

**Goal.** Install Qubefabric on a Debian 13 server, start a verified container
image from the command line, look at its state and stop it in an orderly way.

## Steps

| Step | What works afterwards | State |
|---|---|---|
| 1.1 Foundation | The workspace builds, tests and quality checks run with one command. | done |
| 1.2 First Cube | `qf` starts a local image as an isolated Cube without a volume, shows its real state and stops it. See [try a Cube](try-a-cube.md). | done |
| 1.3 Trust | Only an image with a matching digest and a valid signature starts. Every start gets a fresh identity. See [trust](trust.md). | done |
| 1.4 Permission | An administrator signs in, sees a preview and confirms. Each action is recorded. See [permission](permission.md). | done |
| 1.5 Installation | One command installs, one removes everything again. The services start with the server. | next |

Everything so far runs on throwaway machines only. It is not a release: there is
no installation yet, and the services do not start with the server.

## Boundaries

- A Cube without a manifest does not start.
- A Cube has no network in area 1. Connections follow in area 2.
- A manifest that asks for a volume is rejected with "not available yet".
- Stopping sends the normal stop signal first and waits for the configured time.
  Success is only reported once the process has really ended.
- The stop signal is sent once, as soon as the program listens to it. A program
  that ignores it keeps running until an administrator forces its end.
- Code that needs root rights stays in a small, separate program. `qf` itself
  runs as an ordinary user.

## Isolation so far

A Cube has its own user numbers, processes, network, host name and resource
group. Its image is read-only, it has no special rights, cannot gain any and may
only call listed kernel functions.

It still shares the kernel with the server. The stronger boundary planned for
each tenant (a kernel in user space) is **not built yet**. Therefore only the
label L1 is accepted, and only for trying things out. L2 to L4 are refused.

## Needs a real machine

The local authority compares its state with a counter that cannot be rolled
back. This needs a TPM or a virtual TPM and therefore cannot be shown in a plain
development environment. Without such a counter the program reports "not
available yet" and does not pretend to be protected.

## Done when

1. A fresh Debian 13 server is installed and a web server image runs as a Cube.
2. A changed image, a missing manifest and a missing permission are refused.
3. The Cube stops in an orderly way, and no process is left behind.
4. After removal, the server is in the state it had before installation.
