// Bytes and numbers in the forms that the server and people expect.

const encoder = new TextEncoder();

/** The bytes of a text. */
export function bytes(text: string): Uint8Array<ArrayBuffer> {
  return encoder.encode(text);
}

function concat(parts: Uint8Array[]): Uint8Array<ArrayBuffer> {
  const whole = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let place = 0;
  for (const part of parts) {
    whole.set(part, place);
    place += part.length;
  }
  return whole;
}

/** Joins fields to be signed. The length before every field keeps them apart. */
export function join(...fields: Uint8Array[]): Uint8Array<ArrayBuffer> {
  return concat(
    fields.flatMap((field) => {
      const length = new Uint8Array(8);
      new DataView(length.buffer).setBigUint64(0, BigInt(field.length));
      return [length, field];
    }),
  );
}

/** Names what a signature is for, so it cannot be used for anything else. */
export function forPurpose(purpose: string, content: Uint8Array): Uint8Array<ArrayBuffer> {
  return concat([bytes(`qubefabric-prototype-1\0${purpose}\0`), content]);
}

/** The SHA-256 checksum. */
export async function checksum(data: Uint8Array<ArrayBuffer>): Promise<Uint8Array<ArrayBuffer>> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", data));
}

/** Lowercase hex digits. */
export function hex(data: Uint8Array): string {
  return Array.from(data, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** Data for a message to the server. */
export function list(data: ArrayBuffer | Uint8Array): number[] {
  return Array.from(new Uint8Array(data));
}

/** A duration in the two largest units. */
export function duration(seconds: number): string {
  const units: [string, number][] = [["d", 86400], ["h", 3600], ["min", 60], ["s", 1]];
  const parts: string[] = [];
  let rest = Math.floor(seconds);
  for (const [name, size] of units) {
    const count = Math.floor(rest / size);
    rest %= size;
    if (count > 0) parts.push(`${count} ${name}`);
  }
  return parts.slice(0, 2).join(" ") || "0 s";
}

/** A size given in MiB. */
export function size(mib: number): string {
  return mib >= 1024 ? `${Number((mib / 1024).toFixed(1))} GiB` : `${mib} MiB`;
}

/** A moment given in seconds since 1970, in the time of the reader. */
export function moment(seconds: number): string {
  return new Date(seconds * 1000).toLocaleString("en-GB", {
    dateStyle: "medium",
    timeStyle: "medium",
  });
}

/** The beginning of a long name. The whole one is shown as a hint. */
export function short(name: string): string {
  return name.replace("sha256:", "").slice(0, 12);
}
