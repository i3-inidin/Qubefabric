// Passkeys: the device of a person proves that it is them.

import { bytes, checksum, forPurpose, list } from "./format.js";

/** Passkeys are only valid for the name of this page. */
const PLACE = location.hostname;

async function challenge(
  purpose: string,
  content: Uint8Array,
): Promise<Uint8Array<ArrayBuffer>> {
  return checksum(forPurpose(purpose, content));
}

function cancelled(error: unknown): never {
  const names = ["NotAllowedError", "AbortError"];
  const known = error instanceof DOMException && names.includes(error.name);
  throw known ? new Error("The passkey was not used. Nothing has happened.") : error;
}

/** Creates a passkey for an invitation. */
export async function create(code: string, account: string, name: string): Promise<object> {
  const user = await checksum(bytes(`${account}/${name}`));
  const made = await navigator.credentials
    .create({
      publicKey: {
        challenge: await challenge("enrollment", bytes(code)),
        rp: { id: PLACE, name: "Qubefabric" },
        user: { id: user, name: account, displayName: `${account} (${name})` },
        // P-256, and RSA for older security chips.
        pubKeyCredParams: [
          { type: "public-key", alg: -7 },
          { type: "public-key", alg: -257 },
        ],
        authenticatorSelection: { residentKey: "required", userVerification: "required" },
      },
    })
    .catch(cancelled);
  const response = (made as PublicKeyCredential).response as AuthenticatorAttestationResponse;
  const key = response.getPublicKey();
  if (!key) throw new Error("This kind of passkey is not supported.");
  return {
    id: list((made as PublicKeyCredential).rawId),
    key: list(key),
    authenticatorData: list(response.getAuthenticatorData()),
    clientData: list(response.clientDataJSON),
  };
}

/** Proves exactly this content, unless the person changes their mind. */
export async function prove(
  purpose: string,
  content: Uint8Array,
  signal?: AbortSignal,
): Promise<object> {
  const found = await navigator.credentials
    .get({
      ...(signal ? { signal } : {}),
      publicKey: {
        challenge: await challenge(purpose, content),
        rpId: PLACE,
        userVerification: "required",
      },
    })
    .catch(cancelled);
  const response = (found as PublicKeyCredential).response as AuthenticatorAssertionResponse;
  return {
    id: list((found as PublicKeyCredential).rawId),
    authenticatorData: list(response.authenticatorData),
    clientData: list(response.clientDataJSON),
    signature: list(response.signature),
  };
}
