import { describe, expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { unchanged, unconfirmed } from "../../address-list/requests";
import { changedEvent, noToken, savedLine, unread } from "../connection";
import { TailscaleSettings } from "../section";

const path = "/api/filament/tailscale";
const connected = {
  kind: "access_token",
  saved_at: "2026-12-18T09:00:00Z",
  tailnet: "example-tailnet.ts.net",
  read_at: new Date(Date.now() - 2 * 60_000).toISOString(),
  read_failure: null,
  devices: 7,
};
const refused =
  "Tailscale refused the credential. It may have expired, been revoked, or not be allowed to read devices.";

function workshop(connection: unknown = null) {
  return fakeApi({ [`GET ${path}`]: { body: { connection } } });
}

/** Counts the announcements other sections listen for. */
function announcements() {
  const heard: string[] = [];
  window.addEventListener(changedEvent, () => heard.push("changed"));
  return heard;
}

async function fill(secret: string, clientId = "") {
  fireEvent.change(screen.getByLabelText("Access token or OAuth client secret"), { target: { value: secret } });
  fireEvent.change(screen.getByLabelText("OAuth client ID, only for an OAuth client"), {
    target: { value: clientId },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
}

describe("the Tailscale section, showing the token", () => {
  test("without a token, says the allowlist takes addresses by hand and offers to add one", async () => {
    workshop();
    render(<TailscaleSettings />);
    expect(await screen.findByText(noToken)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add a token" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Remove token" })).toBeNull();
  });

  test("with a token, shows the tailnet, its devices and when it was read, but never the token", async () => {
    workshop(connected);
    render(<TailscaleSettings />);
    expect(await screen.findByText("example-tailnet.ts.net · 7 devices · read 2 minutes ago")).toBeTruthy();
    expect(screen.getByText(savedLine)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Replace token" })).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  test("shows why the last read failed", async () => {
    workshop({ ...connected, read_failure: refused });
    render(<TailscaleSettings />);
    expect((await screen.findByRole("alert")).textContent).toBe(refused);
    expect(screen.getByRole("button", { name: "Remove token" })).toBeTruthy();
  });

  test("is left out when the filament service has no Tailscale settings, and says when they can't be read", async () => {
    const api = fakeApi({});
    const { container, unmount } = render(<TailscaleSettings />);
    await waitFor(() => expect(api.sent("GET", path)).toHaveLength(1));
    await waitFor(() => expect(container.innerHTML).toBe(""));
    unmount();
    fakeApi({ [`GET ${path}`]: { status: 502 } });
    render(<TailscaleSettings />);
    expect((await screen.findByRole("alert")).textContent).toBe(unread);
    expect(screen.queryByRole("button", { name: "Add a token" })).toBeNull();
  });
});

describe("the Tailscale section, saving and removing the token", () => {
  test("saves a token, closes the form and tells the allowlist", async () => {
    const api = workshop();
    api.route(`PUT ${path}`, { body: { connection: connected } });
    const heard = announcements();
    render(<TailscaleSettings />);
    fireEvent.click(await screen.findByRole("button", { name: "Add a token" }));
    await fill(" tskey-api-abc ");
    expect(await screen.findByText(/^example-tailnet\.ts\.net · 7 devices/)).toBeTruthy();
    expect(nth(api.sent("PUT", path), 0).body).toEqual({ secret: "tskey-api-abc", client_id: null });
    expect(screen.queryByLabelText("Access token or OAuth client secret")).toBeNull();
    expect(heard.length).toBeGreaterThanOrEqual(2);
  });

  test("sends an OAuth client's id with its secret", async () => {
    const api = workshop();
    api.route(`PUT ${path}`, { body: { connection: { ...connected, kind: "oauth_client" } } });
    render(<TailscaleSettings />);
    fireEvent.click(await screen.findByRole("button", { name: "Add a token" }));
    await fill("tskey-client-abc", " k123 ");
    await waitFor(() => expect(api.sent("PUT", path)).toHaveLength(1));
    expect(nth(api.sent("PUT", path), 0).body).toEqual({ secret: "tskey-client-abc", client_id: "k123" });
  });

  test("asks for a secret before sending, and keeps the form with Tailscale's refusal", async () => {
    const api = workshop();
    api.route(`PUT ${path}`, { status: 422, body: { error: refused } });
    render(<TailscaleSettings />);
    fireEvent.click(await screen.findByRole("button", { name: "Add a token" }));
    await fill("  ");
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("no_credential");
    expect(api.sent("PUT", path)).toHaveLength(0);
    await fill("tskey-api-revoked");
    await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-error")).toBe("not_saved"));
    expect(screen.getByText(refused)).toBeTruthy();
    expect(screen.getByLabelText("Access token or OAuth client secret")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByLabelText("Access token or OAuth client secret")).toBeNull();
  });

  test("says what was not done when saving fails, and reloads when the answer is lost", async () => {
    const api = workshop();
    api.route(`PUT ${path}`, { status: 500 });
    render(<TailscaleSettings />);
    fireEvent.click(await screen.findByRole("button", { name: "Add a token" }));
    await fill("tskey-api-abc");
    expect(await screen.findByText(unchanged)).toBeTruthy();
    api.route(`PUT ${path}`, () => {
      api.route(`GET ${path}`, { body: { connection: connected } });
      return Promise.reject(new TypeError("dropped"));
    });
    await fill("tskey-api-abc");
    expect(await screen.findByText(unconfirmed)).toBeTruthy();
    expect(await screen.findByText(/^example-tailnet\.ts\.net · 7 devices/)).toBeTruthy();
  });

  test("forgets the token at once", async () => {
    const api = workshop(connected);
    api.route(`DELETE ${path}`, { status: 204 });
    render(<TailscaleSettings />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove token" }));
    expect(await screen.findByText(noToken)).toBeTruthy();
    expect(api.sent("DELETE", path)).toHaveLength(1);
  });

  test("says so when forgetting fails, or its answer is lost", async () => {
    const api = workshop(connected);
    api.route(`DELETE ${path}`, { status: 500 });
    render(<TailscaleSettings />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove token" }));
    expect((await screen.findByRole("alert")).textContent).toBe(unchanged);
    api.route(`DELETE ${path}`, () => Promise.reject(new TypeError("dropped")));
    fireEvent.click(screen.getByRole("button", { name: "Remove token" }));
    expect(await screen.findByText(unconfirmed)).toBeTruthy();
  });

  test("sends someone signed out to sign in", async () => {
    const api = fakeApi({ [`GET ${path}`]: { status: 401 } });
    render(<TailscaleSettings />);
    await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]));
  });

  test("sends someone whose session ended while saving or removing to sign in", async () => {
    const api = workshop(connected);
    api.route(`PUT ${path}`, { status: 401 });
    api.route(`DELETE ${path}`, { status: 401 });
    render(<TailscaleSettings />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove token" }));
    await waitFor(() => expect(api.navigations()).toHaveLength(1));
    fireEvent.click(screen.getByRole("button", { name: "Replace token" }));
    await fill("tskey-api-abc");
    await waitFor(() => expect(api.navigations()).toHaveLength(2));
  });
});
