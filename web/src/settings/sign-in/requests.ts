import { loginPath } from "../../sign-in/flow";
import { type Provider, type ToggleResult, toggleResult } from "./sign-in";

/** What the section shows: the policy, the providers and whether passkeys are offered here. */
export type Read = { required: boolean; passkeys: boolean; providers: Provider[] };

export const signIn = () => window.location.assign(loginPath("/settings"));

/** The policy, the providers and whether passkeys are offered here; null when any cannot be read. */
export async function readSettings(): Promise<Read | "signed-out" | null> {
  try {
    const responses = await Promise.all(
      ["/api/sign-in-policy", "/api/identity-providers", "/api/sign-in"].map((path) =>
        fetch(path, { credentials: "same-origin" }),
      ),
    );
    if (responses.some((response) => response.status === 401)) return "signed-out";
    if (responses.some((response) => !response.ok)) return null;
    const [policy, providers, choices] = await Promise.all(responses.map((response) => response.json()));
    return { required: policy.required, passkeys: choices.passkeys, providers };
  } catch {
    return null;
  }
}

/** Saves whether sign-in is required. */
export function savePolicy(required: boolean): Promise<ToggleResult> {
  return fetch("/api/sign-in-policy", {
    method: "POST",
    headers: { Accept: "application/json", "Content-Type": "application/json" },
    body: JSON.stringify({ required }),
    credentials: "same-origin",
  }).then(
    (response) => toggleResult(response.status),
    () => toggleResult(null),
  );
}
