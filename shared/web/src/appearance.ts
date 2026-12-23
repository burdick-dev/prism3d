import { type Appearance, appearanceKey, asAppearance, colorScheme, darkPreference } from "./appearance-preference";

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
