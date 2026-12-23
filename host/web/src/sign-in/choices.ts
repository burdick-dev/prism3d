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
  if (!isObject(value)) return false;
  const { address, passkeys, setup, providers } = value;
  return (
    (!("address" in value) || typeof address === "string") &&
    typeof passkeys === "boolean" &&
    typeof setup === "boolean" &&
    Array.isArray(providers) &&
    providers.every(isProvider)
  );
}

function isProvider(value: unknown): value is SignInChoice {
  return isObject(value) && typeof value["id"] === "string" && typeof value["name"] === "string";
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}
