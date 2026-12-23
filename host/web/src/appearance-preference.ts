export type Appearance = "system" | "light" | "dark";

export const appearanceKey = "prism3d.appearance";
export const darkPreference = "(prefers-color-scheme: dark)";

// These helpers are also inlined in the document head. Keep them independent of module state.
export function storedAppearance(key: string) {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

export function asAppearance(value: string | null): Appearance {
  return value === "light" || value === "dark" ? value : "system";
}

export function colorScheme(appearance: Appearance, systemDark: boolean) {
  if (appearance !== "system") return appearance;
  return systemDark ? "dark" : "light";
}
