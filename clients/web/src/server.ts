// Talks to the server. Every request is signed here, in the browser, with a key
// that cannot be read, not even by this page.

import type { Extends } from "./extension.js";
import { bytes, forPurpose, join, list } from "./format.js";
import { expect } from "./pending.js";

/** Any answer of the server. */
export type Reply =
  | { kind: "signedIn"; session: string; minutes: number }
  | { kind: "challenge"; challenge: string }
  | { kind: "invited"; account: string; name: string }
  | ({ kind: "preview" } & Preview)
  | { kind: "data"; data: unknown }
  | { kind: "result"; code: number; text: string };

/** What an order would do. */
export interface Preview {
  name: string;
  text: string;
  base: string;
  missingRole: string | null;
  needsProof: boolean;
}

/** An order or question. The fields must be in the order of the protocol. */
export type Command = { ask: string; [field: string]: unknown };

/** What a browser needs to send somebody to the identity service. */
export interface IdentityService {
  issuer: string;
  authorize: string;
  client: string;
  scopes: string;
}

/** An open session. */
export interface Session {
  name: string;
  key: CryptoKey;
}

/** The order is still being carried out. */
export const RUNNING = 5;

/** The server has refused or could not do something. */
export class Refused extends Error {}
/** The session has ended. */
export class SignedOut extends Error {}

async function post(path: string, body: unknown): Promise<unknown> {
  const response = await fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  }).catch(() => {
    throw new Error("The server cannot be reached.");
  });
  const answer = await response.json().catch(() => ({}));
  if (!response.ok) {
    throw new Error(answer.failed ?? `The server answered with status ${response.status}.`);
  }
  return answer;
}

/** Sends one message. It may depend on the random number of the connection. */
export async function send(
  message: (nonce: string) => object | Promise<object>,
): Promise<Reply> {
  const opened = (await post("/api/open", {})) as { channel: string; nonce: string };
  const content = await message(opened.nonce);
  return (await post(`/api/send/${opened.channel}`, content)) as Reply;
}

let current: Session | undefined;
/** How this person can confirm something. */
let means: { passkey: boolean; service: IdentityService | null } = { passkey: true, service: null };

/** Remembers what the person has for confirming. */
export function confirmWith({ me }: Overview): void {
  means = { passkey: me.passkeys.length > 0 || !me.external, service: me.external };
}

/** How this person can confirm something. */
export function waysToConfirm() {
  return means;
}

/** Uses this session from now on. */
export function use(session: Session | undefined): void {
  current = session;
}

/** Asks for something within the session. */
export async function request(command: Command): Promise<Reply> {
  const session = current;
  if (!session) throw new SignedOut("Please sign in.");
  const body = JSON.stringify(command);
  const reply = await expect(send(async (nonce) => {
    const content = join(bytes(nonce), bytes(session.name), bytes(body));
    const signature = await crypto.subtle.sign(
      { name: "ECDSA", hash: "SHA-256" },
      session.key,
      forPurpose("request", content),
    );
    return { kind: "request", session: session.name, body, signature: list(signature) };
  }));
  if (reply.kind === "result" && reply.code !== 0 && reply.text.includes("please sign in")) {
    throw new SignedOut(reply.text);
  }
  return reply;
}

/** Asks for a text. */
export async function text(command: Command): Promise<string> {
  const reply = await request(command);
  if (reply.kind !== "result") throw new Error("The server gave an unexpected answer.");
  if (reply.code !== 0) throw new Refused(reply.text);
  return reply.text;
}

/** Asks for data. */
export async function data<T>(command: Command): Promise<T> {
  const reply = await request(command);
  if (reply.kind === "data") return reply.data as T;
  throw new Refused(reply.kind === "result" ? reply.text : "The server gave an unexpected answer.");
}

/** Everything at a glance. */
export interface Overview {
  me: {
    account: string;
    /** Name of the personal key. */
    key: string;
    minutesLeft: number;
    roles: { name: string; minutesLeft: number | null }[];
    passkeys: { name: string; synced: boolean; inUse: boolean }[];
    /** The service that vouches for this account, if one does. */
    external: IdentityService | null;
  };
  server: {
    protected: boolean;
    revision: number;
    halted: string | null;
    virtualization: boolean;
    host: Host;
    cubes: Cube[];
    volumes: Volume[];
    secrets: Secret[];
    images: FetchedImage[];
    /** The latest fetch, unless it has gone well. */
    fetch: { name: string; started: number; running: boolean; detail: string } | null;
    /** The key with which this server signs what was accepted in it. */
    ownKey: string | null;
    /** Folder with the images that Cubes of this server use. */
    stock: string;
    /** A port is a number, or one of UDP like `53/udp`. */
    connections: { from: string; to: string; port: string }[];
    egress: Egress;
    exits: { from: string; to: string }[];
    ports: { port: string; cube: string; at: number; proxyProtocol: boolean }[];
    sites: {
      name: string;
      cube: string;
      port: number;
      /** How it treats its visitors. Nothing means the usual. */
      manner: {
        paths: string[];
        from: string[];
        login: boolean;
        /** Names of those with a password. */
        visitors: string[];
        upload: number | null;
        answer: number | null;
        silence: number | null;
        onward: string | null;
        strict: boolean;
      };
      /** For how long its certificate is valid, if there is one. */
      daysLeft: number | null;
      /** Whether the server renews it. */
      automatic: boolean;
      /** Why it could not be fetched. */
      trouble: string | null;
      /** Why it does not work, if it had to be left out. */
      problem: string | null;
    }[];
    /** Where this page is reached from the internet. */
    address: {
      name: string;
      origin: string;
      daysLeft: number | null;
      automatic: boolean;
      trouble: string | null;
    } | null;
    keys: string[];
    accounts: {
      name: string;
      roles: string[];
      /** Whether there is a personal key. */
      key: boolean;
      /** Name at the identity service, if that opens the account. */
      external: string | null;
      /** The groups through which this person got in, if it was not by themselves. */
      groups: string[] | null;
    }[];
    external: {
      service: {
        issuer: string;
        client: string;
        scopes: string;
        claim: string;
        minutes: number;
        dated: boolean;
        authority: string;
        groups: { name: string; roles: string[] }[];
      } | null;
      /** Where the service has to send people back to. */
      places: string[];
      /** People it knows, but this server does not. */
      waiting: { subject: string; name: string; at: number }[];
    };
    kms: {
      provider: string;
      title: string;
      address: string;
      key: string;
      realm: string;
      account: string;
    } | null;
    backup: Backup;
    alerts: Alerts;
    /** The checks of images in use. */
    care: {
      /** Time of day, or never. */
      time: string | null;
      running: boolean;
      detail: string | null;
      latest: number | null;
      succeeded: number | null;
      failure: string | null;
    };
    software: Software;
    updates: Update[];
    window: { times: string; ask: boolean } | null;
    /** Folder in which backups and logs get their places. */
    storage: string;
    logs: { folder: string; level: "fine" | "early" | "urgent" | "full"; detail: string };
    /** The firewall of the server, and stricter settings. */
    guard: {
      on: boolean;
      managers: string;
      more: string;
      /** So long a new firewall waits for a confirmation. */
      secondsLeft: number | null;
      /** Whether SSH accepts passwords, if there is SSH. */
      passwords: boolean | null;
      /** Whether somebody has a key for SSH. */
      keys: boolean;
      /** Whether the kernel has the stricter settings. */
      strict: boolean;
    };
    forwarding: {
      /** So long the audit is kept, or for ever. */
      days: number | null;
      target: { about: string; form: string; audit: boolean; output: boolean } | null;
      sent: number | null;
      failure: string | null;
    };
  };
}

/** Newer versions of Qubefabric itself and of the packages of the system. */
export interface Software {
  commit: string | null;
  branch: string | null;
  /** The version before, if there is one. */
  before: string | null;
  plan: { qubefabric: string; packages: string };
  looked: number | null;
  failure: string | null;
  newer: { commit: string; date: string; changes: string[] } | null;
  packages: { name: string; from: string | null; to: string; security: boolean }[];
  /** Whether the server has to be restarted to use what was installed. */
  restart: boolean;
  latest: {
    about: string;
    started: number;
    ended: number | null;
    detail: string;
    failure: string | null;
    running: boolean;
  } | null;
}

/** The gateway between Cubes and the internet. */
export interface Egress {
  running: boolean;
  /** What does not work. */
  problem: string | null;
  /** Name of the present run. */
  run: string | null;
  seconds: number | null;
  memoryLimitMib: number;
  cpuLimitPercent: number | null;
  usage: Usage | null;
}

/** Who is told when something is wrong. */
export interface Alerts {
  receivers: {
    name: string;
    about: string;
    mail: boolean;
    /** What it wants to know, none for everything. */
    topics: string[];
    sent: number | null;
    /** Why the latest message could not be sent. */
    failure: string | null;
  }[];
  /** Limits in percent, 0 for none. */
  rules: {
    disk: number;
    memory: number;
    processor: number;
    cubeMemory: number;
    /** Minutes until somebody is told. */
    after: number;
    /** Hours until they are told again, 0 for never. */
    again: number;
  };
}

/** When backups are made, and how the latest one went. */
export interface Backup {
  plan: { folder: string; time: string; kept: number; weeks: number; months: number } | null;
  /** The latest work, making a backup or bringing one back. */
  latest: {
    about: string;
    started: number;
    ended: number | null;
    detail: string;
    failure: string | null;
    running: boolean;
  } | null;
  warning: string | null;
  /** Whether secrets can be backed up. That takes a KMS. */
  keys: boolean;
}

/** An update that is not over, of a Cube or of the server itself. */
export interface Update {
  cube: string | null;
  detail: string;
  begun: boolean;
  urgent: boolean;
}

/** A known weakness of a package in an image. */
export interface Weakness {
  id: string;
  component: string;
  version: string;
  /** In tenths, if somebody has rated it. */
  score: number | null;
  about: string;
  /** Since which version the package does not have it any more. */
  fixed: string | null;
  since: number;
  noted: boolean;
}

/** What is used at the moment. */
export interface Usage {
  /** For a Cube 100 is one core, for the server all of them. */
  cpuPercent: number;
  memoryMib: number;
}

/** The server itself. */
export interface Host {
  name: string | null;
  system: string | null;
  kernel: string | null;
  version: string | null;
  seconds: number | null;
  cores: number;
  cpuPercent: number | null;
  memoryMib: number | null;
  memoryTotalMib: number;
  diskFreeMib: number | null;
  diskTotalMib: number | null;
}

/** One Cube. What is unknown is missing. */
export interface Cube {
  name: string;
  state: "new" | "starting" | "running" | "ending" | "ended" | "waiting" | "planned" | "unclear";
  wanted: boolean;
  /** What it consists of, if it is a virtual machine. */
  machine?: { processors: number; memoryMib: number; diskGib: number } | null;
  extends?: Extends | null;
  /** Whether the version before its latest update is still there. */
  former: boolean;
  detail?: string;
  waiting?: string | null;
  /** What its health check says, if it has one. */
  health?: { condition: "starting" | "healthy" | "unhealthy"; detail: string; since: number } | null;
  /** Its times, if it does not run always. */
  planned?: { times: string; next: string | null; failed: boolean } | null;
  /** What of it belongs into backups: `everything`, `settings` or `nothing`. */
  backup?: string | null;
  /** What is known about its image and its behavior. */
  care?: {
    care: {
      versions: string;
      severity: string;
      weakness: string;
      behavior: string;
      attack: string;
      account: string;
      secret: string;
    };
    notices: { text: string; since: number }[];
    checked: number | null;
    failure: string | null;
    /** Why weaknesses of this image cannot be known. */
    unclear: string | null;
    trouble: string | null;
    source: string | null;
    critical: number;
    high: number;
    all: number;
    /** New weaknesses that matter, in one line. */
    open: string | null;
    newer: string | null;
    /** Whether its name can lead to a newer version. */
    followed: boolean;
    attempt: { at: number; failure: string | null } | null;
  } | null;
  /** Whether it is cut off, and why. */
  quarantine?: {
    measure: "limit" | "separate" | "isolate";
    reason: string;
    by: string;
    since: number;
  } | null;
  /** Whether a command of a person is running in it. */
  command?: boolean;
  instance?: string;
  image?: string;
  signer?: string;
  label?: string;
  identity?: string | null;
  memoryLimitMib?: number;
  memoryMib?: number | null;
  seconds?: number;
  supervised?: boolean;
  usage?: Usage | null;
}

/** An image that this server has fetched. */
export interface FetchedImage {
  /** Its digest. */
  image: string;
  name: string;
  folder: string;
  fetched: number;
  /** In bytes. */
  size: number;
  system: string | null;
  packages: number;
  /** Number of known weaknesses, if somebody has looked. */
  weaknesses: number | null;
  accepted: boolean;
}

/** One secret. Its content is never shown. */
export interface Secret {
  name: string;
  /** When it was set, unless it is damaged. */
  changed: number | null;
  /** Cubes that use it. */
  cubes: string[];
}

/** One volume. */
export interface Volume {
  cube: string;
  name: string;
  sizeMib: number;
  /** Known while it is in use. */
  filledMib: number | null;
  inUse: boolean;
  key: string;
  kms: string;
}
