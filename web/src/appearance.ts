type Appearance = "system" | "light" | "dark";

const key = "prism3d.appearance";
const systemDark = window.matchMedia("(prefers-color-scheme: dark)");
let appearance: Appearance = "system";

function asAppearance(value: string | null | undefined): Appearance {
  return value === "light" || value === "dark" ? value : "system";
}

function withStorage<T>(use: (storage: Storage) => T): T | undefined {
  try {
    return use(window.localStorage);
  } catch {
    // The page can still apply a theme when the browser blocks storage.
  }
}

export function readAppearance(): Appearance {
  return asAppearance(withStorage((storage) => storage.getItem(key)));
}

function applyAppearance() {
  const scheme = appearance === "system" ? (systemDark.matches ? "dark" : "light") : appearance;
  document.documentElement.dataset.colorScheme = scheme;
}

export function startAppearance() {
  appearance = readAppearance();
  applyAppearance();
  systemDark.addEventListener("change", applyAppearance);
}

export function saveAppearance(value: string): Appearance {
  appearance = asAppearance(value);
  applyAppearance();
  withStorage((storage) => storage.setItem(key, appearance));
  return appearance;
}
