export type SignInChoice = {
  id: string;
  name: string;
};

/**
 * What the sign-in page offers: passkeys, when browsers offer them at this address, the enabled
 * providers, and whether the workshop still needs setting up.
 */
export type SignInChoices = {
  /** The workshop's address. Passkeys and providers work only there. */
  address?: string;
  passkeys: boolean;
  providers: SignInChoice[];
  setup: boolean;
};

const failed = "Sign-in did not finish. Nothing was saved. Try again.";

const messages: Record<string, string> = {
  denied: failed,
  unavailable: failed,
  unknown: "That account or passkey is not part of this workshop yet. Enter an invite code from someone in it.",
  cancelled: "No passkey was used. Try again, or use your phone.",
  held: "This device already has a passkey for this profile. Sign in with it instead.",
  address: "This browser will not make a passkey at this address. Open the workshop at its own address and try again.",
  browser: "This browser could not make or use a passkey here. Try another browser, or use your phone.",
  code: "That code does not work. It may have been used, ended, or been withdrawn.",
  name: "Enter a name of up to 60 characters.",
};

export function signInError(error: string | null): string | null {
  return error && Object.hasOwn(messages, error) ? (messages[error] ?? null) : null;
}

/** True when an error is about joining, so the code form opens with it. */
export function joinError(error: string | null): boolean {
  return error === "unknown" || error === "code" || error === "name";
}

/**
 * A path on this site to go to after signing in, or `/`: never another site, a `javascript:`
 * address, or the sign-in page again. The server checks a provider's `next` the same way.
 */
export function safeNext(value: string | null): string {
  if (value === null) return "/";
  const safe =
    value.startsWith("/") &&
    !value.startsWith("//") &&
    !value.startsWith("/login") &&
    !value.includes("\\") &&
    // Every control character, C1 (U+0080 to U+009F) included, as the server's safe_next refuses.
    !Array.from(value).some((character) => isControl(character.charCodeAt(0)));
  return safe ? value : "/";
}

function isControl(code: number): boolean {
  return code < 0x20 || (code >= 0x7f && code <= 0x9f);
}

export function signInStart(id: string, next: string): string {
  const params = new URLSearchParams({ provider: id, next });
  return `/login/start?${params.toString()}`;
}

export function loginPath(next: string): string {
  return `/login?next=${encodeURIComponent(next)}`;
}

export function shouldSkipSignIn(choices: SignInChoices, error: string | null, stay: boolean): boolean {
  return !choices.passkeys && choices.providers.length === 1 && !choices.setup && error === null && !stay;
}

/** Why a workshop at this address offers no passkeys. */
export const noPasskeys = "Passkeys need this workshop at an https address with a domain name, or at localhost.";

/**
 * Where this page should be opened instead, or null when it is at the workshop's address: a
 * passkey made for `localhost` cannot be made or used at `127.0.0.1`, nor can a provider return.
 */
export function elsewhere(address: string | undefined, here: Location): string | null {
  if (!address) return null;
  let origin: string;
  try {
    origin = new URL(address).origin;
  } catch {
    return null;
  }
  return origin === here.origin ? null : `${origin}${here.pathname}${here.search}`;
}
