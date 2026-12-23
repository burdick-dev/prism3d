import type { SignInChoice, SignInChoices } from "./flow";

/** The pre-session read, which is not cached across visits or shared with signed-in apps. */
export async function readChoices(signal: AbortSignal): Promise<SignInChoices | null> {
  try {
    const response = await fetch("/api/sign-in", { credentials: "same-origin", signal });
    if (!response.ok) return null;
    const body: unknown = await response.json();
    return isChoices(body) ? body : null;
  } catch {
    return null;
  }
}

function isChoices(value: unknown): value is SignInChoices {
  return (
    typeof value === "object" &&
    value !== null &&
    (!("address" in value) || typeof value.address === "string") &&
    "passkeys" in value &&
    typeof value.passkeys === "boolean" &&
    "setup" in value &&
    typeof value.setup === "boolean" &&
    "providers" in value &&
    Array.isArray(value.providers) &&
    value.providers.every(isProvider)
  );
}

function isProvider(value: unknown): value is SignInChoice {
  return (
    typeof value === "object" &&
    value !== null &&
    "id" in value &&
    typeof value.id === "string" &&
    "name" in value &&
    typeof value.name === "string"
  );
}
