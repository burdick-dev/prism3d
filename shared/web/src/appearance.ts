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

export function readAppearance(): Appearance {
  try {
    return asAppearance(window.localStorage.getItem(appearanceKey));
  } catch {
    return asAppearance(document.documentElement.dataset["appearance"] ?? null);
  }
}

function applyAppearance() {
  document.documentElement.dataset["colorScheme"] = colorScheme(
    readAppearance(),
    window.matchMedia(darkPreference).matches,
  );
}

export function startAppearance() {
  applyAppearance();
  const system = window.matchMedia(darkPreference);
  system.addEventListener("change", applyAppearance);
  return () => system.removeEventListener("change", applyAppearance);
}

export function saveAppearance(value: string): Appearance {
  const appearance = asAppearance(value);
  document.documentElement.dataset["appearance"] = appearance;
  try {
    window.localStorage.setItem(appearanceKey, appearance);
  } catch {
    // The current page can still apply the choice when the browser blocks storage.
  }
  applyAppearance();
  return appearance;
}
