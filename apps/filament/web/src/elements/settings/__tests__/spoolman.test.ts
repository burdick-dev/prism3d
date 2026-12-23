import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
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
  expect(card("Spoolman-compatible API").getByRole("alert").textContent).toContain("could not be confirmed");
  expect(requests("POST", addresses)).toHaveLength(1);
  expect(screen.queryByRole("textbox", { name: "Address" })).toBeNull();
});

test("tailnet changes refresh the picker and the addresses; device adds disable already-listed devices", async () => {
  const { routes, requests } = mount();
  await findButton("Add an address");
  expect(screen.queryByRole("button", { name: "Add from tailnet" })).toBeNull();
  routes.set(`GET ${devices}`, () =>
    Response.json({
      devices: [octopi, { ...octopi, id: "n2", name: "listed", addresses: ["192.0.2.2"], listed_as: "other" }],
    }),
  );
  window.dispatchEvent(new Event("prism3d:tailscale"));
  fireEvent.click(await findButton("Add from tailnet"));
  expect((await findButton("listed is listed")).disabled).toBe(true);
  expect(screen.getByText("100.70.12.9, fd7a:115c:a1e0::9", { selector: "p" })).not.toBeNull();

  routes.set(`POST ${addresses}/tailnet`, () =>
    Response.json({ error: "The device left the tailnet." }, { status: 404 }),
  );
  click("Add octopi");
  await screen.findByText("The device left the tailnet.");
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
  expect(requests("GET", addresses).length).toBeGreaterThan(1);
  click("Done");
  await findButton("Add from tailnet");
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
  expect(dialog.textContent).toContain(`${a.network}, ${b.network}`);
  expect(requests("DELETE", `${addresses}/${a.id}`)).toHaveLength(0);
  fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Remove Print bench" })).toBeNull());
  expect(requests("DELETE", `${addresses}/${a.id}`)).toHaveLength(1);
  expect(requests("DELETE", `${addresses}/${b.id}`)).toHaveLength(1);
});
