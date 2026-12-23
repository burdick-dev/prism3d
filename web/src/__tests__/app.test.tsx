import { describe, expect, test } from "bun:test";
import { App } from "../App";
import { AccessContext } from "../access";
import { setLitSession } from "../lit-slice/document";
import { PrintersPage } from "../lit-slice/printers-route";
import { render, screen } from "./as-admin";
import { fakeApi } from "./fake-api";
import { inComposition } from "./lit-document";

describe("the app", () => {
  test("shows the workshop at / with Printers marked as the current page", async () => {
    fakeApi({ "GET /api/printers": { body: [] }, "GET /api/printer-models": { body: [] } });
    render(<App />);
    expect(await screen.findByRole("heading", { name: "No printers yet" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Printers" }).getAttribute("aria-current")).toBe("page");
    expect(screen.getByRole("link", { name: "Settings" }).getAttribute("aria-current")).toBeNull();
    expect(screen.getByRole("link", { name: "Timelapses" }).getAttribute("href")).toBe("/timelapses");
  });

  test("admins can open calibration for a single shared printer", async () => {
    window.history.replaceState(null, "", "/plate-check/one");
    fakeApi({
      "GET /api/printers/one/plate-check": {
        body: { name: "Atlas", revision: "a", area: null, references: [], trigger: null, pre_print_enabled: false },
      },
    });
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Plate check" })).toBeTruthy();
    expect(await screen.findByRole("button", { name: "Take new photo" })).toBeTruthy();
  });

  test("a missing Workshop publication reports a load failure without reading printers", async () => {
    const api = fakeApi();
    await inComposition({ apps: [] }, async () => {
      render(<PrintersPage path="/" />);
      const failure = await screen.findByRole("alert");
      expect(failure.getAttribute("data-error")).toBe("publication_unavailable");
      expect(screen.queryByRole("status")).toBeNull();
      expect(api.sent("GET", "/api/printers")).toEqual([]);
    });
  });

  test("admins can open the timelapse gallery without reading the fleet", async () => {
    window.history.replaceState(null, "", "/timelapses");
    fakeApi({ "GET /api/printers/timelapses": { body: { printers: [], clips: [] } } });
    render(<App />);
    expect(await screen.findByRole("heading", { name: "No timelapses yet" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Capture settings" }).getAttribute("href")).toBe(
      "/timelapses?view=settings",
    );
  });

  test("a member cannot open recordings or capture settings via a direct link", async () => {
    window.history.replaceState(null, "", "/timelapses?view=settings");
    fakeApi({ "GET /api/printers": { body: [] }, "GET /api/printer-models": { body: [] } });
    const access = { role: "member", profile: "Member", version: 1, printer_ids: null } as const;
    setLitSession({ epoch: 1, access });
    render(
      <AccessContext value={access}>
        <App />
      </AccessContext>,
    );
    expect(await screen.findByRole("heading", { name: "Printers" })).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Timelapses" })).toBeNull();
    expect(screen.queryByRole("heading", { name: "Capture settings" })).toBeNull();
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
