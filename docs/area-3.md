# Area 3: lasting operation

**Goal.** After a restart of the server, everything that is supposed to run is
running again by itself, with its data and its logs.

## Steps

| Step | What works afterwards | State |
|---|---|---|
| 3.1 Restart | Cubes start again by themselves after a crash and after a restart of the server. Before a shutdown they are asked to finish. | in progress |
| 3.2 Keys | The server is connected to a separate key management service (KMS). | planned |
| 3.3 Volumes | A Cube keeps its data in an encrypted volume with a key of its own. | planned |
| 3.4 Logs | The server warns early before the disk for the logs is full, and the logs can be moved. | planned |
| 3.5 Proof | PostgreSQL still has its data after a restart of the server, and waits if the KMS cannot be reached. | planned |

This is not a release. Use it on machines without real data only.

## Decisions

| Question | Decision | Reason |
|---|---|---|
| What starts again | Every Cube that was started and not stopped, unless its manifest says `"restart": false`. | An administrator says what is supposed to run, not when. |
| How often it is tried | After 2, 4, 8 … seconds, at most every 60. As long as it takes. | The reason may go away by itself, for example a KMS that was not reachable. |
| Image after a restart | The server keeps a copy of every started image. Signature and content are checked at every start. | The folder used for the first start may be gone. A key that is no longer trusted also prevents automatic starts. |
| Shutdown | Every Cube gets the signal its image names and the time from its manifest. | A database can finish its work. |
