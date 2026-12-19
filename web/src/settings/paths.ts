import { loginPath } from "../sign-in/flow";

export const categories = [
  { key: "workshop", label: "Workshop" },
  { key: "filament", label: "Filament" },
  { key: "projects", label: "Projects" },
] as const;

export type Category = (typeof categories)[number]["key"];

export function settingsPath(category: Category) {
  return category === "workshop" ? "/settings" : `/settings?category=${category}`;
}

export function signInToSettings() {
  const { pathname, search, hash } = window.location;
  const next = pathname === "/settings" ? `${pathname}${search}${hash}` : "/settings";
  window.location.assign(loginPath(next));
}
