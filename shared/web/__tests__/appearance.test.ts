import { afterEach, expect, test } from "bun:test";
import { readAppearance, saveAppearance, startAppearance } from "../src/appearance";
import { appearanceKey, darkPreference, storedAppearance } from "../src/appearance-preference";

afterEach(() => {
  window.localStorage.removeItem(appearanceKey);
  delete document.documentElement.dataset["appearance"];
  delete document.documentElement.dataset["colorScheme"];
});

test("the host starts with the saved choice and follows OS changes only in System mode", () => {
  const original = window.matchMedia;
  const monitor = original.call(window, darkPreference);
  let dark = false;
  Object.defineProperty(monitor, "matches", { get: () => dark });
  window.matchMedia = () => monitor;
  window.localStorage.setItem(appearanceKey, "dark");
  const stop = startAppearance();
  try {
    expect(document.documentElement.dataset["colorScheme"]).toBe("dark");
    saveAppearance("light");
    dark = true;
    monitor.dispatchEvent(new Event("change"));
    expect(document.documentElement.dataset["colorScheme"]).toBe("light");
    saveAppearance("system");
    expect(document.documentElement.dataset["colorScheme"]).toBe("dark");
    dark = false;
    monitor.dispatchEvent(new Event("change"));
    expect(document.documentElement.dataset["colorScheme"]).toBe("light");
    expect(window.localStorage.getItem(appearanceKey)).toBe("system");
  } finally {
    stop();
    window.matchMedia = original;
  }
});

test("invalid saved values and unavailable storage do not prevent appearance rendering", () => {
  window.localStorage.setItem(appearanceKey, "unrecognized");
  expect(readAppearance()).toBe("system");
  const original = Object.getOwnPropertyDescriptor(window, "localStorage");
  if (!original) throw new Error("No browser storage property");
  Object.defineProperty(window, "localStorage", {
    get() {
      throw new DOMException("Storage is blocked", "SecurityError");
    },
  });
  try {
    expect(storedAppearance(appearanceKey)).toBeNull();
    saveAppearance("dark");
    expect(readAppearance()).toBe("dark");
    expect(document.documentElement.dataset["colorScheme"]).toBe("dark");
  } finally {
    Object.defineProperty(window, "localStorage", original);
  }
});
