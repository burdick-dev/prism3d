import { afterEach, describe, expect, test } from "bun:test";
import { mySpoolsAddress, rememberSpoolSearch } from "../my-spools-address";

afterEach(() => {
  sessionStorage.clear();
});

describe("the way back to My spools", () => {
  test("carries the search it last had, and none before one is kept", () => {
    expect(mySpoolsAddress()).toBe("/filament/spools");
    rememberSpoolSearch("?brand=Bambu+Lab");
    expect(mySpoolsAddress()).toBe("/filament/spools?brand=Bambu+Lab");
  });

  test("opens My spools unfiltered when the browser refuses storage", () => {
    rememberSpoolSearch("?q=jade");
    const own = Object.getOwnPropertyDescriptor(window, "sessionStorage");
    Object.defineProperty(window, "sessionStorage", {
      configurable: true,
      get() {
        throw new DOMException("refused", "SecurityError");
      },
    });
    try {
      expect(() => rememberSpoolSearch("?q=grey")).not.toThrow();
      expect(mySpoolsAddress()).toBe("/filament/spools");
    } finally {
      if (own) Object.defineProperty(window, "sessionStorage", own);
      else Reflect.deleteProperty(window, "sessionStorage");
    }
  });
});
