import { noPasskeys } from "../../sign-in/flow";

/** A provider the deployment lists, as settings shows it. */
export type Provider = { id: string; name: string; protocol: string };

/** Where the guide to giving the workshop an https address lives. */
export const httpsGuide = "https://github.com/burdick-dev/prism3d/blob/main/docs/guides/https-address.md";

/** The server lists a provider as "oidc" or "oauth2". */
export function protocolLabel(protocol: string): string {
  return protocol === "oidc" ? "OIDC" : "OAuth";
}

export const unread = "The sign-in settings could not be read.";
export const unchanged = "Sign-in could not be changed.";
export const needPasskeys = noPasskeys;
export const isOn = "On. Everyone signs in with a passkey or a provider.";
export const isOff = "Off. Guests can view Printers and Filament without signing in.";

/** What the Require sign-in row says: why it cannot be turned on, or whether it is on. */
export function requireText(
  { required, passkeys }: { required: boolean; passkeys: boolean },
  standalone = false,
): string {
  if (required) return isOn;
  if (!passkeys) return needPasskeys;
  return standalone ? "Off. Guests can view inventory without signing in." : isOff;
}

export type ToggleResult = { kind: "saved" } | { kind: "unauthorized" } | { kind: "conflict" } | { kind: "failed" };

export function toggleResult(status: number | null): ToggleResult {
  if (status === 204) return { kind: "saved" };
  // 403: the caller is not signed in, or their way in has gone. Only someone signed in requires
  // sign-in, so either way the answer is to sign in.
  if (status === 401 || status === 403) return { kind: "unauthorized" };
  if (status === 409) return { kind: "conflict" };
  return { kind: "failed" };
}
