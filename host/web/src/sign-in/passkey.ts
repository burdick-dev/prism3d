/**
 * Passkey ceremonies in the browser (ADR 0004). The server sends options as JSON with binary
 * fields in base64url; the browser's API wants bytes, and its answer goes back as JSON again.
 */

type Json = Record<string, unknown>;

/** What a ceremony ended with: signed in, or one word the sign-in screen explains. */
export type PasskeyResult = { kind: "signed-in" } | { kind: "refused"; error: string };

/** The browser's passkey prompt: `navigator.credentials`, or a stand-in in a unit test. */
export type Prompt = Pick<CredentialsContainer, "get" | "create">;

export async function signInWithPasskey(
  credentials: Prompt = navigator.credentials,
  signal?: AbortSignal,
): Promise<PasskeyResult> {
  const options = await postJson("/login/passkey/options", {}, signal);
  const publicKey = optionsOf(options);
  if (!publicKey || !isRequest(publicKey)) return refused(options.body);
  const credential = await ask(() =>
    credentials.get({
      ...(signal ? { signal } : {}),
      publicKey: {
        ...publicKey,
        challenge: bytes(publicKey["challenge"]),
        allowCredentials: [],
      },
    }),
  );
  if (typeof credential === "string") return { kind: "refused", error: credential };
  return finish(await postJson("/login/passkey", assertionJson(credential), signal));
}

export function joinWithPasskey(
  code: string,
  name: string,
  credentials: Prompt = navigator.credentials,
  signal?: AbortSignal,
): Promise<PasskeyResult> {
  return register("/login/passkey/join", { code, name }, credentials, signal);
}

/** Puts a new passkey on the profile an "Add a device" or recovery code is for, and signs in with it. */
export function addPasskey(
  code: string,
  credentials: Prompt = navigator.credentials,
  signal?: AbortSignal,
): Promise<PasskeyResult> {
  return register("/login/passkey/add", { code }, credentials, signal);
}

/** Makes a passkey: asks `path/options` with `body`, then sends the browser's answer to `path`. */
async function register(path: string, body: Json, credentials: Prompt, signal?: AbortSignal): Promise<PasskeyResult> {
  const options = await postJson(`${path}/options`, body, signal);
  const publicKey = optionsOf(options);
  const user = publicKey?.["user"];
  if (!publicKey || !isCreation(publicKey) || !isUser(user)) return refused(options.body);
  const credential = await ask(() =>
    credentials.create({
      ...(signal ? { signal } : {}),
      publicKey: {
        ...publicKey,
        challenge: bytes(publicKey["challenge"]),
        user: { ...user, id: bytes(user["id"]) },
        excludeCredentials: descriptors(publicKey["excludeCredentials"]),
      },
    }),
  );
  if (typeof credential === "string") return { kind: "refused", error: credential };
  return finish(await postJson(path, { credential: attestationJson(credential) }, signal));
}

/** The options a successful answer carries, or null when it carries none, as from a proxy's page. */
function optionsOf(answer: { ok: boolean; body: Json }): Json | null {
  const publicKey = answer.body["publicKey"];
  return answer.ok && isJson(publicKey) ? publicKey : null;
}

/** The passkeys a device must not make again, with their ids as bytes; none when the server names none. */
function descriptors(value: unknown): PublicKeyCredentialDescriptor[] {
  if (!Array.isArray(value)) return [];
  return value.filter(isDescriptor).map((held) => ({ ...held, id: bytes(held["id"]) }));
}

// The server's options before their binary fields are bytes. Each check narrows only the fields it
// reads; whatever else the server sent still reaches the browser, which checks the rest itself.
type Request = Json & Pick<PublicKeyCredentialRequestOptions, "rpId" | "timeout">;
type Creation = Json & Pick<PublicKeyCredentialCreationOptions, "rp" | "pubKeyCredParams" | "timeout">;
type User = Json & Pick<PublicKeyCredentialUserEntity, "name" | "displayName">;
type Descriptor = Json & Pick<PublicKeyCredentialDescriptor, "type">;

function isRequest(value: Json): value is Request {
  return isOptional(value["rpId"], "string") && isOptional(value["timeout"], "number");
}

function isCreation(value: Json): value is Creation {
  const { rp, pubKeyCredParams, timeout } = value;
  const party = isJson(rp) && typeof rp["name"] === "string" && isOptional(rp["id"], "string");
  const kinds = Array.isArray(pubKeyCredParams) && pubKeyCredParams.every(isParameters);
  return party && kinds && isOptional(timeout, "number");
}

function isParameters(value: unknown): value is PublicKeyCredentialParameters {
  return isJson(value) && value["type"] === "public-key" && typeof value["alg"] === "number";
}

function isUser(value: unknown): value is User {
  return isJson(value) && typeof value["name"] === "string" && typeof value["displayName"] === "string";
}

function isDescriptor(value: unknown): value is Descriptor {
  return isJson(value) && value["type"] === "public-key";
}

function isOptional(value: unknown, type: "string" | "number"): boolean {
  return value === undefined || typeof value === type;
}

function isJson(value: unknown): value is Json {
  return typeof value === "object" && value !== null;
}

/**
 * Why the browser's prompt gave no credential: "held" when the device already holds the profile's
 * passkey, "address" when this page is not at the address the passkey is for, "cancelled" when the
 * person closed the prompt or the browser timed it out, and "browser" for any other refusal.
 */
function refusal(error: unknown): "held" | "address" | "cancelled" | "browser" {
  const name = error instanceof DOMException ? error.name : "";
  if (name === "InvalidStateError") return "held";
  if (name === "SecurityError") return "address";
  if (name === "NotAllowedError" || name === "AbortError") return "cancelled";
  return "browser";
}

/** The browser's answer, or why there is none; a prompt that answers nothing was closed. */
export async function ask(
  prompt: () => Promise<Credential | null>,
): Promise<PublicKeyCredential | ReturnType<typeof refusal>> {
  try {
    return ((await prompt()) as PublicKeyCredential | null) ?? "cancelled";
  } catch (error) {
    return refusal(error);
  }
}

export function assertionJson(credential: PublicKeyCredential): Json {
  const response = credential.response as AuthenticatorAssertionResponse;
  return {
    id: credential.id,
    rawId: text(credential.rawId),
    type: credential.type,
    response: {
      authenticatorData: text(response.authenticatorData),
      clientDataJSON: text(response.clientDataJSON),
      signature: text(response.signature),
      userHandle: response.userHandle ? text(response.userHandle) : null,
    },
    clientExtensionResults: credential.getClientExtensionResults(),
  };
}

export function attestationJson(credential: PublicKeyCredential): Json {
  const response = credential.response as AuthenticatorAttestationResponse;
  return {
    id: credential.id,
    rawId: text(credential.rawId),
    type: credential.type,
    response: {
      attestationObject: text(response.attestationObject),
      clientDataJSON: text(response.clientDataJSON),
      transports: response.getTransports?.() ?? [],
    },
    clientExtensionResults: credential.getClientExtensionResults(),
  };
}

async function postJson(path: string, body: unknown, signal?: AbortSignal): Promise<{ ok: boolean; body: Json }> {
  try {
    const response = await fetch(path, {
      method: "POST",
      headers: { Accept: "application/json", "Content-Type": "application/json" },
      body: JSON.stringify(body),
      credentials: "same-origin",
      ...(signal ? { signal } : {}),
    });
    const parsed: unknown = response.status === 204 ? null : await response.json().catch(() => null);
    return { ok: response.ok, body: isJson(parsed) ? parsed : {} };
  } catch {
    return { ok: false, body: { error: "unavailable" } };
  }
}

function finish(result: { ok: boolean; body: Json }): PasskeyResult {
  return result.ok ? { kind: "signed-in" } : refused(result.body);
}

function refused(body: Json): PasskeyResult {
  return { kind: "refused", error: typeof body["error"] === "string" ? body["error"] : "unavailable" };
}

export function bytes(value: unknown): Uint8Array<ArrayBuffer> {
  const base64 = String(value).replaceAll("-", "+").replaceAll("_", "/");
  const binary = atob(base64.padEnd(Math.ceil(base64.length / 4) * 4, "="));
  return Uint8Array.from(binary, (character) => character.charCodeAt(0));
}

export function text(buffer: ArrayBuffer | ArrayBufferView): string {
  const view =
    buffer instanceof ArrayBuffer
      ? new Uint8Array(buffer)
      : new Uint8Array(buffer.buffer, buffer.byteOffset, buffer.byteLength);
  let binary = "";
  for (const byte of view) binary += String.fromCharCode(byte);
  return btoa(binary).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}
