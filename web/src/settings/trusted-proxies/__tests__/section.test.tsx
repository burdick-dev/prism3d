import { afterEach, describe, expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor, waitForElementToBeRemoved, within } from "@testing-library/react";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { unchanged, unconfirmed } from "../../address-list/requests";
import { empty, trustInstead, unread } from "../proxies";
import { TrustedProxies } from "../section";

const path = "/api/filament/trusted-proxies";
const caddy = {
  id: "7c1e2d3f-4a5b-4c6d-8e9f-0a1b2c3d4e5f",
  network: "192.168.1.5",
  name: "Caddy on the NAS",
  created_at: "2026-12-18T09:00:00Z",
  last_forwarded_at: "2026-12-18T09:41:00Z",
};
const serve = {
  id: "p2",
  network: "127.0.0.1",
  name: "Tailscale serve",
  created_at: "2026-12-18T09:05:00Z",
  last_forwarded_at: null,
};

function workshop(proxies: unknown[] = [caddy], seen_from: string | null = "172.18.0.1") {
  return fakeApi({ [`GET ${path}`]: { body: { proxies, seen_from } } });
}

const realClipboard = navigator.clipboard;
afterEach(() => {
  Object.defineProperty(navigator, "clipboard", { value: realClipboard, configurable: true });
});

async function fill(network: string, name: string) {
  fireEvent.click(await screen.findByRole("button", { name: "Add a proxy" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Address" }), { target: { value: network } });
  fireEvent.change(screen.getByRole("textbox", { name: "What it is" }), { target: { value: name } });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
}

describe("the Trusted proxies section, listing", () => {
  test("lists each proxy with when it last passed on a request, and where this request came from", async () => {
    workshop([caddy, serve]);
    render(<TrustedProxies />);
    expect(await screen.findByText("192.168.1.5")).toBeTruthy();
    expect(screen.getByText("Caddy on the NAS")).toBeTruthy();
    expect(screen.getByText(/^Added .* · passed on a request /)).toBeTruthy();
    expect(screen.getByText(/^Added .* · nothing passed on yet$/)).toBeTruthy();
    expect(screen.getByText(/^This request came from 172\.18\.0\.1\./)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Remove Tailscale serve" })).toBeTruthy();
  });

  test("before the first proxy, says why none may be needed, and shows no address when none was seen", async () => {
    workshop([], null);
    render(<TrustedProxies />);
    expect(await screen.findByText(empty)).toBeTruthy();
    expect(screen.queryByText(/This request came from/)).toBeNull();
    expect(screen.getByRole("button", { name: "Add a proxy" })).toBeTruthy();
  });

  test("copies the address this request came from", async () => {
    const copied: string[] = [];
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: async (text: string) => void copied.push(text) },
      configurable: true,
    });
    workshop();
    render(<TrustedProxies />);
    fireEvent.click(await screen.findByRole("button", { name: "Copy address seen" }));
    expect(await screen.findByText("Address seen copied.")).toBeTruthy();
    expect(copied).toEqual(["172.18.0.1"]);
  });

  test("is left out when the filament service has no trusted proxies", async () => {
    const api = fakeApi({});
    const { container } = render(<TrustedProxies />);
    await waitFor(() => expect(api.sent("GET", path)).toHaveLength(1));
    await waitFor(() => expect(container.innerHTML).toBe(""));
  });

  test("says when the proxies cannot be read, including an answer without them", async () => {
    fakeApi({ [`GET ${path}`]: { body: { seen_from: "172.18.0.1" } } });
    render(<TrustedProxies />);
    expect((await screen.findByRole("alert")).textContent).toBe(unread);
    expect(screen.queryByRole("button", { name: "Add a proxy" })).toBeNull();
  });
});

describe("the Trusted proxies section, adding", () => {
  test("adds a proxy, closes the form and lists it", async () => {
    const api = workshop([]);
    api.route(`POST ${path}`, () => {
      api.route(`GET ${path}`, { body: { proxies: [caddy], seen_from: "172.18.0.1" } });
      return { status: 201, body: caddy };
    });
    render(<TrustedProxies />);
    await fill(" 192.168.1.5 ", "Caddy on the NAS");
    expect(await screen.findByRole("button", { name: "Remove Caddy on the NAS" })).toBeTruthy();
    expect(nth(api.sent("POST", path), 0).body).toEqual({ network: "192.168.1.5", name: "Caddy on the NAS" });
    expect(screen.queryByRole("textbox", { name: "Address" })).toBeNull();
  });

  test("shows why an address on the Spoolman allowlist can't be trusted, and keeps the form", async () => {
    const api = workshop([]);
    const refused =
      "192.168.1.0/24 overlaps Voron, 192.168.1.42, on the Spoolman allowlist. A trusted proxy can't overlap an allowed address. Add only your proxy's address.";
    api.route(`POST ${path}`, { status: 409, body: { error: refused } });
    render(<TrustedProxies />);
    await fill("192.168.1.0/24", "Home network");
    expect((await screen.findByRole("alert")).textContent).toBe(refused);
    expect(screen.getByRole("textbox", { name: "Address" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("textbox", { name: "Address" })).toBeNull();
  });
});

describe("the Trusted proxies section, removing", () => {
  test("asks first, then removes the proxy and lists what is left", async () => {
    const api = workshop([caddy, serve]);
    api.route(`DELETE ${path}/${caddy.id}`, () => {
      api.route(`GET ${path}`, { body: { proxies: [serve], seen_from: "172.18.0.1" } });
      return { status: 204 };
    });
    render(<TrustedProxies />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove Caddy on the NAS" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Stop trusting Caddy on the NAS?" });
    expect(within(dialog).getByText(/Requests through 192\.168\.1\.5 are taken to come from it/)).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Stop trusting" }));
    await waitForElementToBeRemoved(() => screen.queryByRole("button", { name: "Remove Caddy on the NAS" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(screen.queryByText("Caddy on the NAS")).toBeNull();
    expect(api.sent("DELETE", `${path}/${caddy.id}`)).toHaveLength(1);
  });

  test("keeps the dialog open and says so when the removal fails", async () => {
    const api = workshop();
    api.route(`DELETE ${path}/${caddy.id}`, { status: 500 });
    render(<TrustedProxies />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove Caddy on the NAS" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Stop trusting" }));
    expect(await within(await screen.findByRole("alertdialog")).findByText(unchanged)).toBeTruthy();
  });

  test("when the answer is lost, says so and reloads the list", async () => {
    const api = workshop();
    api.route(`DELETE ${path}/${caddy.id}`, () => {
      api.route(`GET ${path}`, { body: { proxies: [], seen_from: null } });
      return Promise.reject(new TypeError("dropped"));
    });
    render(<TrustedProxies />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove Caddy on the NAS" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Stop trusting" }));
    expect(await within(await screen.findByRole("alertdialog")).findByText(unconfirmed)).toBeTruthy();
    expect(await screen.findByText(empty)).toBeTruthy();
  });

  test("closes the dialog on cancel without removing anything", async () => {
    const api = workshop();
    render(<TrustedProxies />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove Caddy on the NAS" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(api.sent("DELETE", `${path}/${caddy.id}`)).toHaveLength(0);
  });
});

const loopback = { ...serve, id: "p3", network: "::1", last_forwarded_at: "2026-12-18T10:02:00Z" };

describe("the Trusted proxies section, Tailscale serve", () => {
  test("shows Tailscale serve's two addresses as one row, removed together", async () => {
    const api = workshop([caddy, serve, loopback]);
    const left = [caddy, serve, loopback];
    for (const gone of [serve, loopback]) {
      api.route(`DELETE ${path}/${gone.id}`, () => {
        left.splice(left.indexOf(gone), 1);
        api.route(`GET ${path}`, { body: { proxies: [...left], seen_from: "172.18.0.1" } });
        return { status: 204 };
      });
    }
    render(<TrustedProxies />);
    expect(await screen.findByText("127.0.0.1, ::1")).toBeTruthy();
    expect(screen.getAllByText(/^Added .* · passed on a request /)).toHaveLength(2);
    expect(screen.queryByRole("button", { name: "Trust Tailscale serve" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Remove Tailscale serve" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Stop trusting Tailscale serve?" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Stop trusting" }));
    await waitForElementToBeRemoved(() => screen.queryByRole("button", { name: "Remove Tailscale serve" }));
    expect(api.sent("DELETE", `${path}/${serve.id}`)).toHaveLength(1);
    expect(api.sent("DELETE", `${path}/${loopback.id}`)).toHaveLength(1);
  });

  test("keeps the dialog open and says so when any of a row's addresses is not removed", async () => {
    const api = workshop([serve, loopback]);
    api.route(`DELETE ${path}/${serve.id}`, { status: 500 });
    render(<TrustedProxies />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove Tailscale serve" }));
    const dialog = await screen.findByRole("alertdialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Stop trusting" }));
    expect(await within(dialog).findByText(unchanged)).toBeTruthy();
    expect(api.sent("DELETE", `${path}/${loopback.id}`)).toHaveLength(1);
  });

  test("asks first, then trusts both addresses and lists them", async () => {
    const api = workshop([caddy]);
    api.route(`POST ${path}/tailscale-serve`, () => {
      api.route(`GET ${path}`, { body: { proxies: [caddy, serve, loopback], seen_from: "172.18.0.1" } });
      return { status: 201, body: { proxies: [serve, loopback] } };
    });
    render(<TrustedProxies />);
    fireEvent.click(await screen.findByRole("button", { name: "Trust Tailscale serve" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Trust Tailscale serve?" });
    expect(api.sent("POST", `${path}/tailscale-serve`)).toEqual([]);
    expect(api.sent("POST", path)).toEqual([]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Trust" }));
    expect(await screen.findByText("127.0.0.1, ::1")).toBeTruthy();
    expect(api.sent("POST", `${path}/tailscale-serve`)).toHaveLength(1);
    expect(api.sent("POST", path)).toEqual([]);
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(screen.queryByRole("button", { name: "Trust Tailscale serve" })).toBeNull();
  });

  test("keeps the dialog open with the server's reason when an address is on the allowlist", async () => {
    const api = workshop([]);
    const refused = "::1 overlaps Moonraker on this host, ::1, on the Spoolman allowlist.";
    api.route(`POST ${path}/tailscale-serve`, { status: 409, body: { error: refused } });
    render(<TrustedProxies />);
    fireEvent.click(await screen.findByRole("button", { name: "Trust Tailscale serve" }));
    const dialog = await screen.findByRole("alertdialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Trust" }));
    expect(await within(dialog).findByText(refused)).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  });

  test("says what was not done when trusting fails, or when its answer is lost", async () => {
    const api = workshop([]);
    api.route(`POST ${path}/tailscale-serve`, { status: 500 });
    render(<TrustedProxies />);
    fireEvent.click(await screen.findByRole("button", { name: "Trust Tailscale serve" }));
    const dialog = await screen.findByRole("alertdialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Trust" }));
    expect(await within(dialog).findByText(unchanged)).toBeTruthy();
    api.route(`POST ${path}/tailscale-serve`, () => Promise.reject(new TypeError("dropped")));
    fireEvent.click(within(dialog).getByRole("button", { name: "Trust" }));
    expect(await within(dialog).findByText(unconfirmed)).toBeTruthy();
  });

  test("sends someone signed out to sign in", async () => {
    const api = workshop([]);
    api.route(`POST ${path}/tailscale-serve`, { status: 401 });
    render(<TrustedProxies />);
    fireEvent.click(await screen.findByRole("button", { name: "Trust Tailscale serve" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Trust" }));
    await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]));
  });

  test("names the address to trust instead only when this request came from elsewhere", () => {
    expect(trustInstead("172.18.0.1")).toBe("172.18.0.1");
    expect(trustInstead("127.0.0.1")).toBeNull();
    expect(trustInstead(null)).toBeNull();
  });
});
