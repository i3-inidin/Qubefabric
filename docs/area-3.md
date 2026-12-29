# Area 3: lasting operation

**Goal.** After a restart of the server, everything that is supposed to run is
running again by itself, with its data and its logs.

## Steps

| Step | What works afterwards | State |
|---|---|---|
| 3.1 Restart | Cubes start again by themselves after a crash and after a restart of the server. Before a shutdown they are asked to finish. | built |
| 3.2 Keys | The server is connected to a separate key management service (KMS). | built |
| 3.3 Volumes | A Cube keeps its data in an encrypted volume with a key of its own. | built |
| 3.4 Logs | The server warns early before the disk for the logs is full, and the logs can be moved. | built |
| 3.5 Proof | PostgreSQL still has its data after a restart of the server, and waits if the KMS cannot be reached. | built |

This is not a release. Use it on machines without real data only.

## Decisions

| Question | Decision | Reason |
|---|---|---|
| What starts again | Every Cube that was started and not stopped, unless its manifest says `"restart": false`. | An administrator says what is supposed to run, not when. |
| How often it is tried | After 2, 4, 8 … seconds, at most every 60. As long as it takes. | The reason may go away by itself, for example a KMS that was not reachable. |
| Image after a restart | The server keeps a copy of every started image. Signature and content are checked at every start. | The folder used for the first start may be gone. A key that is no longer trusted also prevents automatic starts. |
| Shutdown | Every Cube gets the signal its image names and the time from its manifest. | A database can finish its work. |
| Encryption | LUKS2 with AES-256-XTS, one random key per volume. | Established, part of every Linux kernel, and it can be opened with ordinary tools in an emergency. |
| Room of a volume | Taken completely when it is created. At least 1 GiB stays free on the disk. | A database must not run into a full disk because of its neighbour. |
| Waiting for the KMS | Happens before a new run is noted. | Waiting is not a failed start. |
| Access to the KMS | Bound to the security chip if the installation uses it. | A copy of the disk is worthless then. |
| Full log disk | All Cubes stop. Warnings in two stages before that. | What nobody can trace afterwards must not happen. |
| Moving the logs | One small file names the place. It changes in a single step after everything was compared. | There is never a mixture of two places. |

## Documents

- [Volumes and the key management service](volumes.md)
- [Logs](logs.md)
- [Restart of the server](installation.md#restart-of-the-server)

## Known limits

- Copies of images that are no longer needed stay on the disk. Cleaning up comes with
  area 6, together with updates.
- The size of a volume cannot be changed yet.
