export type SignInChoice = {
  id: string;
  name: string;
};

/**
 * What the sign-in page offers: passkeys, when browsers offer them at this address, the enabled
 * providers, and whether the workshop still needs setting up.
 */
export type SignInChoices = {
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
  code: "That code does not work. It may have been used, ended, or been withdrawn.",
  name: "Enter a name of up to 60 characters.",
};

export function signInError(error: string | null): string | null {
  return error && Object.hasOwn(messages, error) ? messages[error] : null;
}

/** True when an error is about joining, so the code form opens with it. */
export function joinError(error: string | null): boolean {
  return error === "unknown" || error === "code" || error === "name";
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
