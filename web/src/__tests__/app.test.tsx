import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { App } from "../App";
import { fakeApi } from "./fake-api";

describe("the app", () => {
  test("shows the workshop at / with Printers marked as the current page", async () => {
    fakeApi({ "GET /api/printers": { body: [] }, "GET /api/printer-models": { body: [] } });
    render(<App />);
    expect(await screen.findByRole("heading", { name: "No printers yet" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Printers" }).getAttribute("aria-current")).toBe("page");
    expect(screen.getByRole("link", { name: "Settings" }).getAttribute("aria-current")).toBeNull();
  });

  test("shows settings at /settings", async () => {
    window.history.replaceState(null, "", "/settings");
    fakeApi({
      "GET /api/sign-in-policy": { body: { required: false } },
      "GET /api/sign-in": { body: { passkeys: true, providers: [], setup: false } },
      "GET /api/identity-providers": { body: [] },
      "GET /api/settings/home-assistant": { body: { url: null, token_saved: false } },
    });
    render(<App />);
    expect(await screen.findByRole("switch", { name: "Require sign-in" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Settings" }).getAttribute("aria-current")).toBe("page");
  });

  test("shows the sign-in page at /login, outside the shell", async () => {
    window.history.replaceState(null, "", "/login?stay=1");
    fakeApi({ "GET /api/sign-in": { body: { passkeys: true, providers: [], setup: false } } });
    render(<App />);
    expect(await screen.findByRole("button", { name: "Sign in with a passkey" })).toBeTruthy();
    expect(screen.queryByRole("navigation")).toBeNull();
  });
});
