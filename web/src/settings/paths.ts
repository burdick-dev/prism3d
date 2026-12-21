import { loginPath } from "../sign-in/flow";

export const categories = [
  { key: "workshop", label: "General" },
  { key: "printers", label: "Printers" },
  { key: "filament", label: "Filament" },
  { key: "projects", label: "Library" },
] as const;

export type Category = (typeof categories)[number]["key"];

export type SettingsView = Category | "accounts" | "providers";

export function settingsPath(category: SettingsView) {
  if (category === "accounts") return "/settings?category=general#connected-accounts";
  if (category === "providers") return "/settings#ai-providers";
  return category === "workshop" ? "/settings" : `/settings?category=${category}`;
}

export function signInToSettings() {
  const { pathname, search, hash } = window.location;
  const next = pathname === "/settings" ? `${pathname}${search}${hash}` : "/settings";
  window.location.assign(loginPath(next));
}
