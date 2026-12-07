import { describe, expect, test } from "bun:test";
import { loginPath, shouldSkipSignIn, signInError, signInStart } from "../flow";

describe("sign-in", () => {
  test("sends the person to the provider and keeps the return path", () => {
    expect(signInStart("abc", "/settings")).toBe("/login/start?provider=abc&next=%2Fsettings");
    expect(loginPath("/settings")).toBe("/login?next=%2Fsettings");
  });

  test("uses one failure message and ignores an unknown error", () => {
    expect(signInError("denied")).toBe(signInError("unavailable"));
    expect(signInError("nope")).toBeNull();
    expect(signInError(null)).toBeNull();
  });

  test("skips the page only when one provider can be used immediately", () => {
    expect(shouldSkipSignIn(1, null, false)).toBe(true);
    expect(shouldSkipSignIn(1, "denied", false)).toBe(false);
    expect(shouldSkipSignIn(1, "nope", false)).toBe(false);
    expect(shouldSkipSignIn(1, null, true)).toBe(false);
    expect(shouldSkipSignIn(2, null, false)).toBe(false);
    expect(shouldSkipSignIn(0, null, false)).toBe(false);
  });
});
