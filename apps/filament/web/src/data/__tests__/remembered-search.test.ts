import { afterEach, describe, expect, test } from "bun:test";
import { CATALOG, catalogAddress, MY_SPOOLS, mySpoolsAddress, rememberSearch } from "../remembered-search";

afterEach(() => {
  sessionStorage.clear();
});

describe("the way back to a list", () => {
  test("carries the search each list last had, and none before one is kept", () => {
    expect(mySpoolsAddress()).toBe("/filament/spools");
    rememberSearch(MY_SPOOLS, "?brand=Bambu+Lab");
    rememberSearch(CATALOG, "?q=matte");
    expect(mySpoolsAddress()).toBe("/filament/spools?brand=Bambu+Lab");
    expect(catalogAddress()).toBe("/filament/catalog?q=matte");
  });

  test("a search that cannot be kept forgets the one before, so the list opens unfiltered", () => {
    rememberSearch(MY_SPOOLS, "?brand=Bambu+Lab");
    const real = sessionStorage;
    const full = {
      getItem: (key: string) => real.getItem(key),
      removeItem: (key: string) => real.removeItem(key),
      setItem: () => {
        throw new DOMException("full", "QuotaExceededError");
      },
    };
    Object.defineProperty(window, "sessionStorage", { configurable: true, value: full });
    try {
      rememberSearch(MY_SPOOLS, "?brand=Sunlu");
      expect(mySpoolsAddress()).toBe("/filament/spools");
    } finally {
      Object.defineProperty(window, "sessionStorage", { configurable: true, value: real });
    }
  });

  test("opens My spools unfiltered when the browser refuses storage", () => {
    rememberSearch(MY_SPOOLS, "?q=jade");
    const own = Object.getOwnPropertyDescriptor(window, "sessionStorage");
    Object.defineProperty(window, "sessionStorage", {
      configurable: true,
      get() {
        throw new DOMException("refused", "SecurityError");
      },
    });
    try {
      expect(() => rememberSearch(MY_SPOOLS, "?q=grey")).not.toThrow();
      expect(mySpoolsAddress()).toBe("/filament/spools");
    } finally {
      if (own) Object.defineProperty(window, "sessionStorage", own);
      else Reflect.deleteProperty(window, "sessionStorage");
    }
  });
});
