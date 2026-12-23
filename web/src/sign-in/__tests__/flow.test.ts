import { describe, expect, test } from "bun:test";
import { joinError, loginPath, safeNext, shouldSkipSignIn, signInError, signInStart } from "../flow";

describe("sign-in", () => {
  test("goes on only to a path on this site after signing in", () => {
    expect(safeNext("/settings?tab=people")).toBe("/settings?tab=people");
    expect(safeNext(null)).toBe("/");
    for (const unsafe of [
      "javascript:alert(1)",
      "https://elsewhere.example",
      "//elsewhere.example",
      "/\\elsewhere",
      "/login",
      "/x\ny",
      "/x\u0085y",
    ]) {
      expect(safeNext(unsafe)).toBe("/");
    }
  });

  test("sends the person to the provider and keeps the return path", () => {
    expect(signInStart("abc", "/settings")).toBe("/login/start?provider=abc&next=%2Fsettings");
    expect(loginPath("/settings")).toBe("/login?next=%2Fsettings");
  });

  test("uses one failure message, explains a refused join, and ignores an unknown error", () => {
    expect(signInError("denied")).toBe(signInError("unavailable"));
    const explained = [signInError("denied"), signInError("unknown"), signInError("code")];
    expect(explained.map((message) => typeof message)).toEqual(["string", "string", "string"]);
    expect(new Set(explained).size).toBe(3);
    expect(signInError("nope")).toBeNull();
    expect(signInError("__proto__")).toBeNull();
    expect(signInError("toString")).toBeNull();
    expect(signInError(null)).toBeNull();
    expect(joinError("unknown") && joinError("code") && joinError("name")).toBe(true);
    expect(joinError("denied") || joinError(null)).toBe(false);
  });

  test("skips the page only when one provider can be used immediately", () => {
    const one = { passkeys: false, providers: [{ id: "a", name: "A" }], setup: false };
    expect(shouldSkipSignIn(one, null, false)).toBe(true);
    expect(shouldSkipSignIn({ ...one, setup: true }, null, false)).toBe(false);
    expect(shouldSkipSignIn(one, "denied", false)).toBe(false);
    expect(shouldSkipSignIn(one, "nope", false)).toBe(false);
    expect(shouldSkipSignIn(one, null, true)).toBe(false);
    expect(shouldSkipSignIn({ ...one, providers: [...one.providers, { id: "b", name: "B" }] }, null, false)).toBe(
      false,
    );
    expect(shouldSkipSignIn({ ...one, providers: [] }, null, false)).toBe(false);
    // A passkey may be the way in, so the page stays.
    expect(shouldSkipSignIn({ ...one, passkeys: true }, null, false)).toBe(false);
  });
});
