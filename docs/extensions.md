# Extensions

An extension is a Cube that belongs to another one and works on its volumes. It is for
tasks that the program itself should not do:

- looking through uploaded files for viruses
- sending files elsewhere, or preparing them
- changing settings while the program runs

| | |
|---|---|
| Image, limits, identity, connections | It has its own. Nothing is inherited from the other Cube |
| Files | Only the volumes you name. Read only, unless you allow more |
| Programs | Neither of the two sees those of the other one, or can end them |
| Beginning | After the other Cube runs |
| End | After the other Cube has ended. Both come back together |
| If it fails | The other Cube goes on. You are told if you have set up [alerts](alerts.md) |

The program of the other Cube does not notice anything and does not have to be changed.

## A virus scanner

1. Choose **New Cube**, then **Virus scanner**. Fetch and accept the image with ClamAV.
2. Choose below, under **Extension**, whose files it looks through.
3. Allow it on the page **Egress** to reach `database.clamav.net:443`, for the signatures.
4. Start it. It looks at once, and then every night at three.

If it finds something, its run counts as failed, and its output names the files. It changes
nothing. What happens with these files is up to you.

## An extension of your own

In the web interface, open **New Cube**, then **Describe it yourself**, and share a volume under
**Extension**. In the manifest it looks like this:

```json
"extends": {
  "cube": "shop",
  "volumes": [{ "name": "uploads", "path": "/scan", "writable": false }]
}
```

- It starts anew with the other Cube. With a schedule, it waits if the other one does
  not run at that moment.
- Its program is never root. If the image wants that, it gets the number 1.
- It has no volumes of its own.

Whoever can start Cubes can also start an extension, and so let a program read the files of another
Cube. Its image has to be accepted like every other one.

## A filter in front of a Cube

For checking what comes in over the network, no extension is needed. Put a Cube with the
filter in between, and allow two [connections](connections.md): from the visitors to the filter,
and from the filter to the program. Nobody reaches the program past the filter, because nothing else
is allowed.

## Not yet

- Assigning an extension to all Cubes of a kind by a rule.
- Seeing the programs of the other Cube.
