import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { addressRows } from "../../../settings/spoolman";
import { addresses, card, click, devices, enter, findButton, mount, reset, status, submit } from "./fixture";

afterEach(reset);

const printer = {
  id: "v4",
  network: "192.0.2.1",
  name: "Print bench",
  created_at: "2026-12-18T09:00:00Z",
  last_request_at: "2026-12-18T09:41:00Z",
};
const octopi = {
  id: "n1",
  name: "octopi",
  os: "linux",
  addresses: ["100.70.12.9", "fd7a:115c:a1e0::9"],
  online: true,
  last_seen: null,
  listed_as: null,
};

test("a failed allowlist read does not offer edits or the server address", async () => {
  mount({}, { [`GET ${addresses}`]: () => status(502) });
  const spoolman = within(await screen.findByRole("region", { name: "Spoolman-compatible API" }));
  await spoolman.findByRole("alert");
  for (const name of ["Add an address", "Copy spoolman server"]) {
    expect(spoolman.queryByRole("button", { name })).toBeNull();
  }
});

test("the Spoolman server address is copyable only with a nonempty allowlist", async () => {
  const { routes } = mount();
  await findButton("Add an address");
  expect(screen.queryByRole("button", { name: "Copy spoolman server" })).toBeNull();

  const clipboard = Object.getOwnPropertyDescriptor(navigator, "clipboard");
  const copied = Promise.withResolvers<string>();
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: copied.resolve } });
  try {
    routes.set(`GET ${addresses}`, () => Response.json({ addresses: [printer] }));
    window.dispatchEvent(new Event("prism3d:tailscale"));
    fireEvent.click(await findButton("Copy spoolman server"));
    expect(await copied.promise).toBe("http://localhost/spoolman");
  } finally {
    if (clipboard) Object.defineProperty(navigator, "clipboard", clipboard);
    else Reflect.deleteProperty(navigator, "clipboard");
  }
});

test("keeps a manual address draft across General and accepts it after a refusal", async () => {
  const { change, requests, routes } = mount(
    { standaloneFilament: true, policy: "open" },
    {
      [`POST ${addresses}`]: () => Response.json({ error: "Already covered." }, { status: 409 }),
    },
  );
  fireEvent.click(await findButton("Add an address"));
  await findButton("Add");
  submit("Add");
  await screen.findByText("Give the address.");
  const address = enter("Address", " 192.0.2.1 ");
  submit("Add");
  await screen.findByText("Say what is at this address.");
  expect(requests("POST", addresses)).toHaveLength(0);

  enter("What it is", " Print bench ");
  submit("Add");
  await screen.findByText("Already covered.");
  await change({ visible: false, policy: "required" });
  await change({ visible: true });
  expect(address.value).toBe(" 192.0.2.1 ");
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "What it is" }).value).toBe(" Print bench ");

  routes.set(`POST ${addresses}`, () => {
    routes.set(`GET ${addresses}`, () => Response.json({ addresses: [printer] }));
    return status(201);
  });
  submit("Add");
  await findButton("Remove Print bench");
  expect(requests("POST", addresses).map(({ body }) => body)).toEqual([
    { network: printer.network, name: printer.name },
    { network: printer.network, name: printer.name },
  ]);
  expect(screen.queryByRole("textbox", { name: "Address" })).toBeNull();
  expect(screen.getByText("http://localhost/spoolman")).not.toBeNull();
});

test("a dropped add refreshes the answer without retrying the write", async () => {
  const { requests, routes } = mount(
    {},
    {
      [`POST ${addresses}`]: () => {
        routes.set(`GET ${addresses}`, () => Response.json({ addresses: [printer] }));
        return Promise.reject(new Error("connection closed"));
      },
    },
  );
  fireEvent.click(await findButton("Add an address"));
  await findButton("Add");
  enter("Address", printer.network);
  enter("What it is", printer.name);
  submit("Add");
  await findButton("Remove Print bench");
  expect(card("Spoolman-compatible API").getByRole("alert")).not.toBeNull();
  expect(requests("POST", addresses)).toHaveLength(1);
  expect(screen.queryByRole("textbox", { name: "Address" })).toBeNull();
});

test("tailnet changes refresh both lists; device adds disable already-listed devices", async () => {
  const { routes, requests } = mount();
  await findButton("Add an address");
  expect(screen.queryByRole("button", { name: "Add from tailnet" })).toBeNull();
  routes.set(`GET ${addresses}`, () => Response.json({ addresses: [printer] }));
  routes.set(`GET ${devices}`, () =>
    Response.json({
      devices: [octopi, { ...octopi, id: "n2", name: "listed", addresses: ["192.0.2.2"], listed_as: "other" }],
    }),
  );
  window.dispatchEvent(new Event("prism3d:tailscale"));
  fireEvent.click(await findButton("Add from tailnet"));
  await findButton("Remove Print bench");
  expect((await findButton("listed is listed")).disabled).toBe(true);
  expect(screen.getByText("100.70.12.9, fd7a:115c:a1e0::9", { selector: "p" })).not.toBeNull();

  routes.set(`POST ${addresses}/tailnet`, () =>
    Response.json({ error: "The device left the tailnet." }, { status: 404 }),
  );
  click("Add octopi");
  await card("Spoolman-compatible API").findByRole("alert");
  expect((await findButton("Add octopi")).disabled).toBe(false);
  routes.set(`POST ${addresses}/tailnet`, () => {
    routes.set(`GET ${devices}`, () => Response.json({ devices: [{ ...octopi, listed_as: "octopi" }] }));
    return status(201);
  });
  click("Add octopi");
  expect((await findButton("octopi is listed")).disabled).toBe(true);
  expect(requests("POST", `${addresses}/tailnet`).map(({ body }) => body)).toEqual([
    { device: "n1" },
    { device: "n1" },
  ]);
  click("Done");
  await findButton("Add from tailnet");
});

test("a connected but empty tailnet opens a picker with no device actions and can be closed", async () => {
  const { requests } = mount({}, { [`GET ${devices}`]: () => Response.json({ devices: [] }) });
  fireEvent.click(await findButton("Add from tailnet"));
  const spoolman = card("Spoolman-compatible API");
  await spoolman.findByRole("button", { name: "Done" });
  expect(spoolman.getAllByRole("button")).toHaveLength(2);
  expect(spoolman.getByRole("button", { name: "Learn more" })).toBeInstanceOf(HTMLButtonElement);
  click("Done");
  await findButton("Add from tailnet");
  expect(requests("POST", `${addresses}/tailnet`)).toEqual([]);
});

test("a refused remove leaves the address and its error in the cancellable confirmation", async () => {
  mount(
    {},
    {
      [`GET ${addresses}`]: () => Response.json({ addresses: [printer] }),
      [`DELETE ${addresses}/${printer.id}`]: () => status(500),
    },
  );
  const address = await findButton("Remove Print bench");
  fireEvent.click(address);
  const dialog = await screen.findByRole("alertdialog");
  const confirmation = within(dialog);
  fireEvent.click(confirmation.getByRole("button", { name: "Remove" }));
  await confirmation.findByRole("alert");
  fireEvent.click(confirmation.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(dialog.isConnected).toBe(false));
  expect(address.isConnected).toBe(true);
  expect(card("Spoolman-compatible API").queryByRole("alert")).toBeNull();
});

test("a lost removal response rereads the allowlist without resending the deletion", async () => {
  const { requests, routes } = mount(
    {},
    {
      [`GET ${addresses}`]: () => Response.json({ addresses: [printer] }),
      [`DELETE ${addresses}/${printer.id}`]: () => {
        routes.set(`GET ${addresses}`, () => Response.json({ addresses: [] }));
        return Promise.reject(new Error("connection closed"));
      },
    },
  );
  const address = await findButton("Remove Print bench");
  fireEvent.click(address);
  const dialog = within(await screen.findByRole("alertdialog"));
  fireEvent.click(dialog.getByRole("button", { name: "Remove" }));
  await dialog.findByRole("alert");
  await waitFor(() => expect(address.isConnected).toBe(false));
  expect(screen.queryByRole("button", { name: "Copy spoolman server" })).toBeNull();
  expect(requests("DELETE", `${addresses}/${printer.id}`)).toHaveLength(1);
});

test.each([true, false])("tailnet rows use the latest address activity (IPv4 latest: %s)", (ipv4Latest) => {
  const device = { ...printer, id: "tailnet-v4", network: "100.70.12.9", tailnet_device: "n1" };
  const later = "2026-12-19T09:41:00Z";
  const rows = addressRows([
    printer,
    { ...device, last_request_at: ipv4Latest ? later : device.last_request_at },
    {
      ...device,
      id: "tailnet-v6",
      network: "fd7a:115c:a1e0::9",
      last_request_at: ipv4Latest ? device.last_request_at : later,
    },
    { ...device, id: "other-device", network: "100.70.12.10", tailnet_device: "n2" },
  ]);
  expect(rows.map(({ ids, network, last_request_at }) => ({ ids, network, last_request_at }))).toEqual([
    { ids: ["v4"], network: "192.0.2.1", last_request_at: "2026-12-18T09:41:00Z" },
    { ids: ["tailnet-v4", "tailnet-v6"], network: "100.70.12.9, fd7a:115c:a1e0::9", last_request_at: later },
    { ids: ["other-device"], network: "100.70.12.10", last_request_at: "2026-12-18T09:41:00Z" },
  ]);
});

test("a departed tailnet device retains both addresses and removes its group only on confirm", async () => {
  const a = { ...printer, network: "100.70.12.9", tailnet_device: "n1", device_gone_since: "2026-12-17T08:00:00Z" };
  const b = { ...a, id: "v6", network: "fd7a:115c:a1e0::9", last_request_at: null };
  const { routes, requests } = mount({}, { [`GET ${addresses}`]: () => Response.json({ addresses: [a, b] }) });
  routes.set(`DELETE ${addresses}/${a.id}`, () => status(404));
  routes.set(`DELETE ${addresses}/${b.id}`, () => {
    routes.set(`GET ${addresses}`, () => Response.json({ addresses: [] }));
    return status(204);
  });
  fireEvent.click(await findButton("Remove Print bench"));
  const dialog = await screen.findByRole("alertdialog", { name: "Remove Print bench?" });
  expect(screen.getByText(/^Gone from the tailnet since .* · kept at its last addresses/)).not.toBeNull();
  expect(screen.getByText(`${a.network}, ${b.network}`)).not.toBeNull();
  expect(requests("DELETE", `${addresses}/${a.id}`)).toHaveLength(0);
  fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Remove Print bench" }) === null).toBe(true));
  expect(requests("DELETE", `${addresses}/${a.id}`)).toHaveLength(1);
  expect(requests("DELETE", `${addresses}/${b.id}`)).toHaveLength(1);
});
