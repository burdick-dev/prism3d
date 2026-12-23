import type { settingsPath } from "../settings-link";

export { settingsRequest, signInToSettings } from "../profile-request";
export { settingsPath } from "../settings-link";

export const categories = [
  { key: "workshop", label: "General" },
  { key: "printers", label: "Printers" },
  { key: "filament", label: "Filament" },
  { key: "projects", label: "Library" },
] as const;

export type Category = (typeof categories)[number]["key"];

export type SettingsView = Parameters<typeof settingsPath>[0];
