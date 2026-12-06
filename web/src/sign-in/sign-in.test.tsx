import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { loginPath, shouldSkipSignIn, signInError, signInStart } from "./flow";
import { SignInCard } from "./sign-in";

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

  test("lists the providers and does not ask for a password", () => {
    const html = renderToStaticMarkup(
      <SignInCard
        providers={[
          { id: "google", name: "Google" },
          { id: "workshop", name: "Workshop" },
        ]}
        error={signInError("unavailable")}
        failed={false}
        next="/settings"
      />,
    );
    expect(html).toContain("Continue with Google");
    expect(html).toContain("/login/start?provider=google&amp;next=%2Fsettings");
    expect(html).toContain("Sign-in did not finish");
    expect(html).toContain("does not keep a password");
    expect(html).not.toContain("type=\"password\"");
    expect(html).not.toContain("<input");
  });

  test("says when no provider is enabled", () => {
    const html = renderToStaticMarkup(
      <SignInCard providers={[]} error={null} failed={false} next="/" />,
    );
    expect(html).toContain("No identity providers are enabled.");
  });
});
