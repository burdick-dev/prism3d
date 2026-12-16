/** A provider the deployment lists, as settings shows it. */
export type Provider = { id: string; name: string; protocol: string };

/** Where the guide to giving the workshop an https address lives. */
export const httpsGuide = "https://github.com/burdick-dev/prism3d/blob/main/docs/guides/https-address.md";

export function protocolLabel(protocol: string): string {
  if (protocol === "oidc") return "OIDC";
  if (protocol === "oauth2") return "OAuth";
  return protocol;
}

export const unread = "The sign-in settings could not be read.";
export const unchanged = "Sign-in could not be changed.";
export { noPasskeys as needPasskeys } from "../../sign-in/flow";
export const isOn = "On. Everyone signs in with a passkey or a provider.";
export const isOff = "The workshop stays open until this is on.";

export type ToggleResult = { kind: "saved" } | { kind: "unauthorized" } | { kind: "conflict" } | { kind: "failed" };

export function toggleResult(status: number | null): ToggleResult {
  if (status === 204) return { kind: "saved" };
  // 403: the caller is not signed in, or their way in has gone. Only someone signed in requires
  // sign-in, so either way the answer is to sign in.
  if (status === 401 || status === 403) return { kind: "unauthorized" };
  if (status === 409) return { kind: "conflict" };
  return { kind: "failed" };
}
