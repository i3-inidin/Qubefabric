# Area 6: updates

**Goal.** Bring new versions of Cubes and of the server itself, without cutting off
anybody who is connected.

## Steps

| Step | What works afterwards | State |
|---|---|---|
| 6.1 Cubes | A new version replaces a running one once nobody is connected. One command returns. | built |
| 6.2 Waiting and deciding | A person can cut off, break off or continue. A window says when updates begin. | built |
| 6.3 Server | All Cubes stop in a sensible order, then the server restarts. | built |
| 6.4 Qubefabric itself | A new version takes over while Cubes keep running. It returns by itself if it does not work. | built |

This is not a release. Use it on machines without real data only.

## Decisions

| Question | Decision | Reason |
|---|---|---|
| Who may cut off a connection | Only a person, after seeing whom it concerns. | How bad it is depends on what the connection is used for, and only the operator knows that. |
| What a decision covers | Exactly the connections that were shown. Fewer are fine, new ones are not. | Otherwise every visitor who leaves would force a new look, or a stranger could be cut off unseen. |
| What a maintenance window limits | The beginning of an update, not its end. | An update that is broken off halfway helps nobody. |
| Where waiting updates are kept | On the disk. | A restart of the services does not lose them. |
| When the former version returns by itself | Only if the new program never ran. | Afterwards it may have changed its data. Going back is a decision then. |
| How Qubefabric replaces itself | Versions lie next to each other, and one link names the current one. | The exchange is a single step, and the way back is always there. |

## Documents

- [Updates](updates.md)
- [Permission: who may do what](permission.md)

## Known limits

They are listed in [Updates](updates.md#limits).
