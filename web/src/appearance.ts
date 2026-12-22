import {
  type Appearance,
  appearanceKey,
  asAppearance,
  colorScheme,
  darkPreference,
  storedAppearance,
} from "./appearance-preference";

const systemDark = window.matchMedia(darkPreference);
let appearance: Appearance = "system";

export function readAppearance(): Appearance {
  return asAppearance(storedAppearance(appearanceKey));
}

function applyAppearance() {
  document.documentElement.dataset["colorScheme"] = colorScheme(appearance, systemDark.matches);
}

export function startAppearance() {
  appearance = readAppearance();
  applyAppearance();
  systemDark.addEventListener("change", applyAppearance);
}

export function saveAppearance(value: string): Appearance {
  appearance = asAppearance(value);
  applyAppearance();
  try {
    window.localStorage.setItem(appearanceKey, appearance);
  } catch {
    // The current page can still apply the choice when the browser blocks storage.
  }
  return appearance;
}
