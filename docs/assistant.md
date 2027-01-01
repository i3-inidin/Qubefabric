# The assistant

A language model can explain what is going on on your server, and suggest what to do. It
is **optional**. Everything works without it, and nothing else depends on it.

## What it can and cannot do

| | |
|---|---|
| It sees | The state of the server and of its Cubes: names, images, connections, websites, failures |
| If you ask about one Cube | Also who may reach it, and known weaknesses of its image |
| If you tick it for one question | The latest 80 lines that this Cube has written, **only** if you run the model yourself |
| It never sees | Settings of Cubes, secrets, keys, passwords |
| It can suggest | To allow or withdraw a connection, to stop, update, return or cut off a Cube, to check images, to back up |
| It cannot | Change anything, run commands, or look something up by itself |

A suggestion opens the same window as every other change. You see what would happen, need
the role for it, and decide. Whatever a model says can be wrong, so look at the preview and
not only at its explanation.

A text that a Cube has written may try to give orders to the model. At worst, that leads
to a wrong answer or a suggestion that you refuse.

## Connecting a model

Open **Assistant** in the web interface. The service has to offer the interface
`/chat/completions` of OpenAI. Most services do, and so do programs for models on your own
computers, such as Ollama, vLLM or LM Studio behind a web server with a certificate.

| Field | For example |
|---|---|
| Address | `https://api.example.org/v1`, without `/chat/completions` |
| Model | The name that the service uses |
| Key | What the service asks for. It is stored encrypted if this server has a security chip |
| Run by | You, or somebody else. This decides whether it may ever see what Cubes have written |
| Certificate | Only for a service that this server would not trust otherwise |

Deciding about it needs the role `logs`, because information leaves the server. Everybody
who can sign in may ask, because it only learns what they can see anyway.

```sh
qf role activate logs
qf assistant set --address https://api.example.org/v1 --model large
qf assistant ask "Why does web not reach db?" --cube web
qf assistant answer
```

The model can also run in a Cube on this server. Publish it as a [website](internet.md)
that only lets in the address of this server (`--from`), then give its name here.

## What is kept

The latest 20 questions of each person with their answers, on this server. Nobody else
reads them, and you can delete yours at any time. The audit records who has asked which
model and about which Cube, but neither the question nor the answer.

Doing without the assistant deletes its key and all questions.

## Not yet

- It was only tested with an imitation of a model.
- It does not look at courses over time, and not at the audit.
