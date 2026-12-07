import { describe, expect, test } from "bun:test";
import { render, screen, waitFor } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { signInError } from "../flow";
import { SignIn } from "../sign-in";

function choices(list: { id: string; name: string }[]) {
  return fakeApi({ "GET /api/sign-in": { body: list } });
}

describe("the sign-in page", () => {
  test("goes straight to the only provider and keeps the return path", async () => {
    window.history.replaceState(null, "", "/login?next=/settings");
    const api = choices([{ id: "p1", name: "Workshop" }]);
    render(<SignIn />);
    await waitFor(() => expect(api.navigations()).toEqual(["/login/start?provider=p1&next=%2Fsettings"]));
  });

  test("lists every provider as a link that keeps the return path, and asks for no password", async () => {
    window.history.replaceState(null, "", "/login?next=/settings");
    choices([
      { id: "google", name: "Google" },
      { id: "workshop", name: "Workshop" },
    ]);
    render(<SignIn />);
    const google = await screen.findByRole("link", { name: "Continue with Google" });
    expect(google.getAttribute("href")).toBe("/login/start?provider=google&next=%2Fsettings");
    expect(screen.getByRole("link", { name: "Continue with Workshop" })).toBeTruthy();
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(document.querySelector('input[type="password"]')).toBeNull();
  });

  test("after a failed sign-in, explains it and lists the provider instead of retrying", async () => {
    window.history.replaceState(null, "", "/login?error=denied");
    const api = choices([{ id: "p1", name: "Workshop" }]);
    render(<SignIn />);
    expect(await screen.findByRole("link", { name: "Continue with Workshop" })).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toBe(signInError("denied") ?? "");
    expect(api.navigations()).toEqual([]);
  });

  test("says when no provider is enabled", async () => {
    choices([]);
    render(<SignIn />);
    expect(await screen.findByText("No identity providers are enabled.")).toBeTruthy();
  });

  test("says when the providers cannot be read", async () => {
    fakeApi({ "GET /api/sign-in": { status: 500 } });
    render(<SignIn />);
    expect((await screen.findByRole("alert")).textContent).toBe("The sign-in providers could not be read.");
  });
});
