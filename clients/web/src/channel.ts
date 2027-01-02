// The way to the server. Opening a channel takes longer than most answers, so one is
// used again as long as the server keeps it.

import type { Reply } from "./server.js";

/** The server closes a silent channel after ten seconds. */
const KEPT = 6000;

interface Channel {
  name: string;
  /** Its random number. */
  nonce: string;
  /** Number of the next message. */
  number: number;
  since: number;
}

/** The server does not know the channel any more, and has not got the message. */
class Closed extends Error {}

const free: Channel[] = [];

async function post(path: string, body: unknown): Promise<unknown> {
  const response = await fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  }).catch(() => {
    throw new Error("The server cannot be reached.");
  });
  if (response.status === 410) throw new Closed("The connection was closed, please try again.");
  const answer = await response.json().catch(() => ({}));
  if (!response.ok) {
    throw new Error(answer.failed ?? `The server answered with status ${response.status}.`);
  }
  return answer;
}

async function take(): Promise<Channel> {
  const kept = free.splice(0).filter(({ since }) => Date.now() - since < KEPT);
  const latest = kept.pop();
  free.push(...kept);
  if (latest) return latest;
  const opened = (await post("/api/open", {})) as { channel: string; nonce: string };
  return { name: opened.channel, nonce: opened.nonce, number: 0, since: Date.now() };
}

/** Sends one message. It may depend on a number that is valid only once. */
export async function send(
  message: (nonce: string) => object | Promise<object>,
): Promise<Reply> {
  for (;;) {
    const channel = await take();
    const { name, nonce, number } = channel;
    const content = await message(number === 0 ? nonce : `${nonce}.${number}`);
    try {
      const reply = (await post(`/api/send/${name}`, content)) as Reply;
      free.push({ ...channel, number: number + 1, since: Date.now() });
      return reply;
    } catch (error) {
      if (!(error instanceof Closed) || number === 0) throw error;
    }
  }
}
