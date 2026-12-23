import { afterEach, describe, expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor, waitForElementToBeRemoved, within } from "@testing-library/react";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { empty, noAddress, noName, unchanged, unconfirmed, unread } from "../addresses";
import { SpoolmanAccess } from "../section";
import { noDevices } from "../tailnet";

const path = "/api/filament/spoolman/addresses";
const voron = {
  id: "5b1c7e0a-3f4d-4e2a-9c1b-7d8e9f0a1b2c",
  network: "192.168.1.42",
  name: "Voron 2.4 · Moonraker",
  created_at: "2026-12-18T09:00:00Z",
  last_request_at: "2026-12-18T09:41:00Z",
};
const assistant = {
  id: "a2",
  network: "192.168.1.10",
  name: "Home Assistant",
  created_at: "2026-12-18T09:05:00Z",
  last_request_at: null,
};

function workshop(addresses: unknown[] = [voron]) {
  return fakeApi({ [`GET ${path}`]: { body: { addresses } } });
}

const realClipboard = navigator.clipboard;
afterEach(() => {
  Object.defineProperty(navigator, "clipboard", { value: realClipboard, configurable: true });
});

async function fill(network: string, name: string) {
  fireEvent.click(await screen.findByRole("button", { name: "Add an address" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Address" }), { target: { value: network } });
  fireEvent.change(screen.getByRole("textbox", { name: "What it is" }), { target: { value: name } });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
}

describe("the Spoolman-compatible API section, listing", () => {
  test("lists each address with what is there and when it last made a request", async () => {
    workshop([voron, assistant]);
    render(<SpoolmanAccess />);
    expect(await screen.findByText("192.168.1.42")).toBeTruthy();
    expect(screen.getByText("Voron 2.4 · Moonraker")).toBeTruthy();
    expect(screen.getByText(/^Added .* · last request /)).toBeTruthy();
    expect(screen.getByText(/^Added .* · no request yet$/)).toBeTruthy();
    expect(screen.getByText(`${window.location.origin}/spoolman`)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Remove Home Assistant" })).toBeTruthy();
  });

  test("before the first address, says nothing can reach the API and shows no server address", async () => {
    workshop([]);
    render(<SpoolmanAccess />);
    expect(await screen.findByText(empty)).toBeTruthy();
    expect(screen.queryByText(`${window.location.origin}/spoolman`)).toBeNull();
    expect(screen.getByRole("button", { name: "Add an address" })).toBeTruthy();
  });

  test("copies the server address, and says so when the browser will not", async () => {
    const copied: string[] = [];
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: async (text: string) => void copied.push(text) },
      configurable: true,
    });
    workshop();
    render(<SpoolmanAccess />);
    fireEvent.click(await screen.findByRole("button", { name: "Copy spoolman server" }));
    expect(await screen.findByText("Spoolman server copied.")).toBeTruthy();
    expect(copied).toEqual([`${window.location.origin}/spoolman`]);
  });

  test("is left out when the filament service has no Spoolman-compatible API", async () => {
    const api = fakeApi({});
    const { container } = render(<SpoolmanAccess />);
    await waitFor(() => expect(api.sent("GET", path)).toHaveLength(1));
    await waitFor(() => expect(container.innerHTML).toBe(""));
  });

  test("says when the addresses cannot be read", async () => {
    fakeApi({ [`GET ${path}`]: { status: 502 } });
    render(<SpoolmanAccess />);
    expect((await screen.findByRole("alert")).textContent).toBe(unread);
    expect(screen.queryByRole("button", { name: "Add an address" })).toBeNull();
  });

  test("sends someone signed out to sign in", async () => {
    const api = fakeApi({ [`GET ${path}`]: { status: 401 } });
    render(<SpoolmanAccess />);
    await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]));
  });
});

describe("the Spoolman-compatible API section, adding", () => {
  test("asks for an address and a name before adding", async () => {
    const api = workshop([]);
    render(<SpoolmanAccess />);
    await fill(" ", "Voron");
    expect((await screen.findByRole("alert")).textContent).toBe(noAddress);
    fireEvent.change(screen.getByRole("textbox", { name: "Address" }), { target: { value: "192.168.1.42" } });
    fireEvent.change(screen.getByRole("textbox", { name: "What it is" }), { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    expect((await screen.findByRole("alert")).textContent).toBe(noName);
    expect(api.sent("POST", path)).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("textbox", { name: "Address" })).toBeNull();
  });

  test("adds an address, closes the form and lists it", async () => {
    const api = workshop([]);
    api.route(`POST ${path}`, () => {
      api.route(`GET ${path}`, { body: { addresses: [voron] } });
      return { status: 201, body: voron };
    });
    render(<SpoolmanAccess />);
    await fill(" 192.168.1.42 ", " Voron 2.4 · Moonraker ");
    expect(await screen.findByRole("button", { name: "Remove Voron 2.4 · Moonraker" })).toBeTruthy();
    expect(nth(api.sent("POST", path), 0).body).toEqual({ network: "192.168.1.42", name: "Voron 2.4 · Moonraker" });
    expect(screen.queryByRole("textbox", { name: "Address" })).toBeNull();
  });

  test("shows the server's reason when it refuses an address, and keeps the form", async () => {
    const api = workshop([assistant]);
    const covered =
      "192.168.0.0/16 is already covered: Home Assistant's entry, 192.168.1.10, is inside it. Remove that entry first, or add a narrower range.";
    api.route(`POST ${path}`, { status: 409, body: { error: covered } });
    render(<SpoolmanAccess />);
    await fill("192.168.1.42/16", "Voron 2.4");
    expect((await screen.findByRole("alert")).textContent).toBe(covered);
    expect(screen.getByRole("textbox", { name: "Address" })).toBeTruthy();
  });

  test("says what was not done when the add fails for another reason", async () => {
    const api = workshop([]);
    api.route(`POST ${path}`, { status: 500 });
    render(<SpoolmanAccess />);
    await fill("192.168.1.42", "Voron 2.4");
    expect((await screen.findByRole("alert")).textContent).toBe(unchanged);
  });

  test("when the answer is lost, closes the form and reloads the list to show what was saved", async () => {
    const api = workshop([]);
    api.route(`POST ${path}`, () => {
      api.route(`GET ${path}`, { body: { addresses: [voron] } });
      return Promise.reject(new TypeError("dropped"));
    });
    render(<SpoolmanAccess />);
    await fill("192.168.1.42", "Voron 2.4");
    expect(await screen.findByText(unconfirmed)).toBeTruthy();
    expect(await screen.findByRole("button", { name: "Remove Voron 2.4 · Moonraker" })).toBeTruthy();
  });
});

describe("the Spoolman-compatible API section, removing", () => {
  test("removes an address after asking", async () => {
    const api = workshop([voron, assistant]);
    api.route(`DELETE ${path}/${voron.id}`, () => {
      api.route(`GET ${path}`, { body: { addresses: [assistant] } });
      return { status: 204 };
    });
    render(<SpoolmanAccess />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove Voron 2.4 · Moonraker" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Remove Voron 2.4 · Moonraker?" });
    expect(api.sent("DELETE", `${path}/${voron.id}`)).toEqual([]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
    await waitForElementToBeRemoved(() => screen.queryByRole("button", { name: "Remove Voron 2.4 · Moonraker" }));
    expect(api.sent("DELETE", `${path}/${voron.id}`)).toHaveLength(1);
    expect(api.sent("DELETE", `${path}/${assistant.id}`)).toEqual([]);
    expect(screen.getByRole("button", { name: "Remove Home Assistant" })).toBeTruthy();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  test("keeps the dialog open with a notice when a remove fails, and cancelling clears it", async () => {
    const api = workshop();
    api.route(`DELETE ${path}/${voron.id}`, { status: 500 });
    render(<SpoolmanAccess />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove Voron 2.4 · Moonraker" }));
    const dialog = await screen.findByRole("alertdialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
    expect(await within(dialog).findByText(unchanged)).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  test("a lost answer says so and reloads the list", async () => {
    const api = workshop();
    api.route(`DELETE ${path}/${voron.id}`, () => {
      api.route(`GET ${path}`, { body: { addresses: [] } });
      return Promise.reject(new TypeError("dropped"));
    });
    render(<SpoolmanAccess />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove Voron 2.4 · Moonraker" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Remove" }));
    expect(await screen.findByText(unconfirmed)).toBeTruthy();
    expect(await screen.findByText(empty)).toBeTruthy();
  });

  test("sends someone whose session ended to sign in, from adding or removing", async () => {
    const api = workshop();
    api.route(`POST ${path}`, { status: 401 });
    api.route(`DELETE ${path}/${voron.id}`, { status: 401 });
    render(<SpoolmanAccess />);
    await fill("192.168.1.43", "Bench");
    await waitFor(() => expect(api.navigations()).toHaveLength(1));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    fireEvent.click(await screen.findByRole("button", { name: "Remove Voron 2.4 · Moonraker" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(api.navigations()).toHaveLength(2));
    expect(screen.getByRole("alertdialog")).toBeTruthy();
  });

  test("an address someone else removed first counts as removed", async () => {
    const api = workshop();
    api.route(`DELETE ${path}/${voron.id}`, () => {
      api.route(`GET ${path}`, { body: { addresses: [] } });
      return { status: 404 };
    });
    render(<SpoolmanAccess />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove Voron 2.4 · Moonraker" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Remove" }));
    expect(await screen.findByText(empty)).toBeTruthy();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });
});

const devicesPath = "/api/filament/tailscale/devices";
const voronV4 = {
  id: "t1",
  network: "100.101.2.3",
  name: "voron",
  created_at: "2026-12-18T09:00:00Z",
  last_request_at: "2026-12-18T09:41:00Z",
  tailnet_device: "n1",
  device_gone_since: null,
};
const voronV6 = { ...voronV4, id: "t2", network: "fd7a:115c:a1e0::3", last_request_at: null };
const mk4 = {
  ...voronV4,
  id: "t3",
  network: "100.88.4.20",
  name: "mk4",
  tailnet_device: "n2",
  device_gone_since: "2026-12-17T08:00:00Z",
};
const octopi = {
  id: "n3",
  name: "octopi",
  os: "linux",
  addresses: ["100.70.12.9", "fd7a:115c:a1e0::9"],
  online: true,
  last_seen: "2026-12-18T09:41:00Z",
  listed_as: null,
};
const listedVoron = { ...octopi, id: "n1", name: "voron", addresses: ["100.101.2.3"], listed_as: "voron" };

describe("the Spoolman-compatible API section, tailnet devices", () => {
  test("shows a device's addresses as one row that follows it, and one gone from the tailnet as kept", async () => {
    workshop([voronV4, voronV6, mk4]);
    render(<SpoolmanAccess />);
    expect(await screen.findByText("voron · tailnet device")).toBeTruthy();
    expect(screen.getByText("100.101.2.3, fd7a:115c:a1e0::3")).toBeTruthy();
    expect(screen.getByText(/^Follows the tailnet device voron · last request /)).toBeTruthy();
    expect(
      screen.getByText(/^Gone from the tailnet since .* · kept at its last address until you remove it$/),
    ).toBeTruthy();
  });

  test("removes all of a device's entries together", async () => {
    let addresses = [voronV4, voronV6];
    const api = workshop(addresses);
    api.route(`GET ${path}`, () => ({ body: { addresses } }));
    for (const id of ["t1", "t2"]) {
      api.route(`DELETE ${path}/${id}`, () => {
        addresses = addresses.filter((entry) => entry.id !== id);
        return { status: 204 };
      });
    }
    render(<SpoolmanAccess />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove voron" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Remove voron?" });
    for (const id of ["t1", "t2"]) expect(api.sent("DELETE", `${path}/${id}`)).toEqual([]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
    expect(await screen.findByText(empty)).toBeTruthy();
    expect(api.sent("DELETE", `${path}/t1`)).toHaveLength(1);
    expect(api.sent("DELETE", `${path}/t2`)).toHaveLength(1);
  });

  test("offers the tailnet only while Tailscale has a token", async () => {
    workshop([]);
    render(<SpoolmanAccess />);
    expect(await screen.findByRole("button", { name: "Add an address" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Add from tailnet" })).toBeNull();
  });

  test("adds a device from the tailnet, which then shows as listed", async () => {
    const api = workshop([]);
    api.route(`GET ${devicesPath}`, { body: { devices: [octopi, listedVoron] } });
    api.route(`POST ${path}/tailnet`, () => {
      api.route(`GET ${devicesPath}`, { body: { devices: [{ ...octopi, listed_as: "octopi" }, listedVoron] } });
      return { status: 201, body: { addresses: [] } };
    });
    render(<SpoolmanAccess />);
    fireEvent.click(await screen.findByRole("button", { name: "Add from tailnet" }));
    expect(screen.getByText("100.70.12.9, fd7a:115c:a1e0::9")).toBeTruthy();
    expect(screen.getByText("Linux · online now")).toBeTruthy();
    expect(screen.getByText("Linux · already listed as voron · tailnet device")).toBeTruthy();
    expect((screen.getByRole("button", { name: "voron is listed" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Add octopi" }));
    expect(await screen.findByRole("button", { name: "octopi is listed" })).toBeTruthy();
    expect(nth(api.sent("POST", `${path}/tailnet`), 0).body).toEqual({ device: "n3" });
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(screen.getByRole("button", { name: "Add from tailnet" })).toBeTruthy();
  });

  test("shows why a device was refused, and says when the tailnet has no devices", async () => {
    const api = workshop([]);
    const covered = "100.70.12.9 is already covered by Printers's entry, 100.70.12.0/24.";
    api.route(`GET ${devicesPath}`, { body: { devices: [octopi] } });
    api.route(`POST ${path}/tailnet`, { status: 409, body: { error: covered } });
    render(<SpoolmanAccess />);
    fireEvent.click(await screen.findByRole("button", { name: "Add from tailnet" }));
    fireEvent.click(screen.getByRole("button", { name: "Add octopi" }));
    expect((await screen.findByRole("alert")).textContent).toBe(covered);
    api.route(`GET ${devicesPath}`, { body: { devices: [] } });
    window.dispatchEvent(new Event("prism3d:tailscale"));
    expect(await screen.findByText(noDevices)).toBeTruthy();
  });

  test("reads the devices and addresses again when the Tailscale section changes its token", async () => {
    const api = workshop([voronV4]);
    render(<SpoolmanAccess />);
    expect(await screen.findByText("voron · tailnet device")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Add from tailnet" })).toBeNull();
    api.route(`GET ${path}`, { body: { addresses: [{ ...voronV4, tailnet_device: null }] } });
    api.route(`GET ${devicesPath}`, { body: { devices: [octopi] } });
    window.dispatchEvent(new Event("prism3d:tailscale"));
    expect(await screen.findByRole("button", { name: "Add from tailnet" })).toBeTruthy();
    expect(await screen.findByText("voron")).toBeTruthy();
  });
});
