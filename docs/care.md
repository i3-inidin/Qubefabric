# Care for Cubes that run

An image that was fine yesterday can have a known weakness today. So the server looks
again every day, and it watches whether a Cube does something that nobody expects.

What happens then is decided for each Cube, on its page under **Versions and weaknesses** or
on the command line:

```sh
qf cube care web                                     # what is known, and what is decided
qf cube care web --severity high --behavior isolate  # decide something else
```

## The daily check

It begins at 04:10, as long as nobody chooses another time on the page **Images**, **Daily checks**:

```sh
qf image check                 # now
qf image check --daily 02:30   # every day at this time
qf image check --daily off     # not any more
```

It looks at the images of all Cubes that run or are supposed to. `osv.dev` is asked for known
weaknesses and gets names and versions of packages. The registries are asked for newer
versions. If they cannot be reached, the server tries again after an hour, four times. If that
goes on for three days, there is an [alert](alerts.md).

## Known weaknesses

Each one has a score up to 10 if somebody has rated it, and often a version of the package
without it. Weaknesses that were shown when the image was accepted are known already. Only
new ones count.

| Decision | Possible | At first |
|---|---|---|
| `--severity`, which ones matter | `low` (every one), `medium` (from 4.0), `high` (from 7.0), `critical` (from 9.0) | `critical` |
| `--weakness`, what happens then | `off`, `tell`, `limit`, `separate`, `isolate` | `tell` |

`tell` sends an alert. The last three [cut the Cube off](incidents.md) as well. At first a
weakness stops nothing, because most of them do not matter for the way a program is used.

## Newer versions

A name like `docker.io/library/postgres:17` leads to another image as soon as there is a newer
one. The server notices that.

| `--versions` | Meaning |
|---|---|
| `show` | It is shown with the Cube. That is how it is at first |
| `tell` | There is an alert as well |
| `install` | It is installed by itself |

One button or `qf cube newest web` installs it. It is fetched, looked through, accepted with
the key of this server, and then replaces the present version like with every
[update](updates.md): as soon as nobody is connected, and in the maintenance window. If it
does not start, the former version comes back. That version is not tried again by itself.

With `install`, whoever controls the name at the registry decides what runs here. Choose a
name with a fixed main version, such as `postgres:17`, and not `latest`: the next main version
may not understand the data of the present one.

If the registry asks who you are, name the account and the secret with its password:
`--account kim --secret registry`.

An image that was fetched by its digest, or that came from a folder, has no newer version.

## Strange behavior

Every five seconds, the server looks for two signs:

| Sign | Why it is strange |
|---|---|
| A program runs that does not come from the image | Somebody has brought it along, for example into the memory only |
| 30 connections within a minute that are not permitted | It looks for others that it can reach |

With `--behavior`, you decide what happens: `off`, `tell`, `limit`, `separate` or `isolate`.
At first it is `tell`.

It is probably an attack if the Cube can also be reached from the internet, through a port
or a website, and its image has a known weakness that matters. Then `--attack` counts instead.
At first it is `isolate`: the Cube is frozen at once and kept for an investigation, see
[incidents](incidents.md).

If it turns out to be harmless, use the button **I know about it** or `qf cube known web`. The
same is not reported again for this Cube. Releasing a Cube that was cut off does the same.

## Limits

- **A missing sign proves nothing.** Scripts run with a program of the image, such as its
  shell, and are not noticed. Neither is an attacker who stays inside the program that was
  broken into.
- Programs are not recognised in Cubes with the [label](labels.md) L2: what runs there is only
  known to their own kernel.
- Weaknesses are only known for packages of Debian and Alpine. What a program
  brings along itself, such as libraries of Node.js or Java, is not looked through.
- A score says how bad a weakness can be, not whether it can be used in your case.
