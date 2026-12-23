import { appPath, appRequest, isIngress, reportIngressDenial } from "../app-path";
import type { settingsPath } from "../settings-link";
import { loginPath } from "../sign-in/flow";

export { settingsPath } from "../settings-link";

export const categories = [
  { key: "workshop", label: "General" },
  { key: "printers", label: "Printers" },
  { key: "filament", label: "Filament" },
  { key: "projects", label: "Library" },
] as const;

export type Category = (typeof categories)[number]["key"];

export type SettingsView = Parameters<typeof settingsPath>[0];

/** Settings requests shared by the local and Home Assistant hosts. */
export async function settingsRequest(path: string, options: RequestInit) {
  const response = await appRequest(path, options);
  reportIngressDenial(response);
  return response;
}

export function signInToSettings() {
  if (isIngress()) return;
  const { search, hash } = window.location;
  const next = appPath() === "/settings" ? `/settings${search}${hash}` : "/settings";
  window.location.assign(loginPath(next));
}
