# Area 5: to and from the internet

**Goal.** Publish a website. Allow or cut off the way of a Cube to the internet.

## Steps

| Step | What works afterwards | State |
|---|---|---|
| 5.1 Way out | A Cube reaches the internet, or named places there, once it is allowed. | built |
| 5.2 Way in | A port of the server leads to a Cube. | built |
| 5.3 Websites | Names with certificates, received by Envoy in a Cube. | built |
| 5.4 Certificates | Fetched and renewed automatically, or your own. | built |

This is not a release. Use it on machines without real data only.

## Decisions

| Question | Decision | Reason |
|---|---|---|
| Who touches the internet | One small program of our own, the gateway. It only carries data and never reads it. | No Cube gets a network device, and there is one place that can be cut off. |
| What is the internet for a Cube | A service named `internet`, with an identity and a permission like any other. | One mechanism for identity, encryption, withdrawal and log. |
| Narrowing the way out | Voluntary, by name, address and port. | What a program needs on the internet is known by its operator, not by the platform. |
| Rules with names | They go by the address that was answered for the name. | Reading the name from the data would only work for some protocols and would mean looking into it. |
| Who receives visitors of websites | Envoy, unchanged, in an ordinary Cube. Settings are files. | It is widely used and tested, and new settings interrupt nobody. |
| Restarting the services | The gateway continues, like Cubes do. | An update of the platform must not cut off visitors. |

## Documents

- [To and from the internet](internet.md)
- [Connections between Cubes](connections.md)

## Known limits

They are listed in [To and from the internet](internet.md#limits).
