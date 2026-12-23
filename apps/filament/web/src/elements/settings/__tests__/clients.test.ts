import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import {
  addresses,
  button,
  card,
  click,
  clients,
  enter,
  findButton,
  heading,
  member,
  mount,
  reset,
  status,
  submit,
} from "./fixture";

afterEach(reset);

const scale = {
  id: "scale",
  name: "Kitchen scale",
  scopes: ["condition:write"],
  created_at: "2026-12-14T12:00:00Z",
  last_token_at: null,
  last_request_at: "2026-12-18T09:41:00Z",
  last_address: "192.0.2.2",
};

test("bundled optional 404s omit Filament unless invoice reading applies", async () => {
  const { available, change } = mount(
    {},
    {
      [`GET ${clients}`]: () => status(404),
      [`GET ${addresses}`]: () => status(404),
    },
  );
  await waitFor(() => expect(available.at(-1)).toBe(false));
  expect(screen.queryByRole("heading", { name: "Filament API clients" })).toBeNull();
  await change({ invoiceAi: true });
  await heading("No provider you can use");
  expect(available.at(-1)).toBe(true);
});

test("standalone shows invoice first and checks policy before attempting API client reads", async () => {
  const { change, requests } = mount(
    { standaloneFilament: true, invoiceAi: true, policy: "loading" },
    {
      [`GET ${clients}`]: () => status(404),
      [`GET ${addresses}`]: () => status(404),
    },
  );
  await screen.findByText("Checking sign-in settings…");
  await change({ policy: "open" });
  await screen.findByText(/^API clients need sign-in/);
  await change({ policy: "unavailable" });
  expect(card("Filament API clients").getByRole("alert")).not.toBeNull();
  expect(requests("GET", clients)).toHaveLength(0);
  await change({ policy: "required" });
  await card("Filament API clients").findByRole("alert");
  expect(card("Spoolman-compatible API").getByRole("alert")).not.toBeNull();
  expect(screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent)).toEqual([
    "Invoice reading",
    "Filament API clients",
    "Spoolman-compatible API",
  ]);
});

test("members get personal invoice settings only, in bundle order after Admin cards", async () => {
  const bundled = mount({ invoiceAi: true });
  await heading("No provider you can use");
  expect(screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent)).toEqual([
    "Filament API clients",
    "Spoolman-compatible API",
    "Model for reading invoices",
  ]);
  bundled.shown.remove();
  const { requests, available, change } = mount({ session: member });
  await waitFor(() => expect(available).toEqual([false]));
  expect(requests("GET", clients)).toHaveLength(0);
  expect(requests("GET", addresses)).toHaveLength(0);
  await change({ invoiceAi: true });
  await heading("No provider you can use");
  expect(screen.getAllByRole("heading", { level: 2 })).toHaveLength(1);
});

test("validates a registration, retains the draft across categories, and shows the new secret once", async () => {
  const { change, requests, routes } = mount(
    {},
    {
      [`POST ${clients}`]: () => {
        routes.set(`GET ${clients}`, () => Response.json({ clients: [scale] }));
        return Response.json({ ...scale, secret: "test-only-secret" }, { status: 201 });
      },
    },
  );
  fireEvent.click(await findButton("Register a client"));
  await findButton("Register");
  submit("Register");
  await card("Filament API clients").findByRole("alert");
  const name = enter("Name", "  Kitchen scale ");
  submit("Register");
  await screen.findByText("Choose what the client may do.");
  expect(screen.queryByRole("checkbox", { name: "Catalog: write" })).toBeNull();
  const scope = screen.getByRole<HTMLInputElement>("checkbox", { name: "Condition: write" });
  fireEvent.click(scope);
  await change({ visible: false });
  expect(screen.queryByRole("textbox", { name: "Name" })).toBeNull();
  await change({ visible: true });
  expect(name.value).toBe("  Kitchen scale ");
  expect(scope.checked).toBe(true);
  expect(requests("POST", clients)).toHaveLength(0);
  submit("Register");
  const secret = await card("Filament API clients").findByRole("status");
  expect(within(secret).getByText("test-only-secret")).not.toBeNull();
  expect(within(secret).getByText(scale.id)).not.toBeNull();
  expect(within(secret).getByText("http://localhost/api/filament/v1/token")).not.toBeNull();
  expect(requests("POST", clients).map(({ body }) => body)).toEqual([{ name: scale.name, scopes: scale.scopes }]);
  expect(screen.getByText(/last request .* from 192.0.2.2/)).not.toBeNull();
  click("Done");
  await findButton("Register a client");
  expect(screen.queryByText("test-only-secret")).toBeNull();
});

test("an uncertain registration refreshes the list and never silently retries or reconstructs the secret", async () => {
  const { requests, routes } = mount(
    {},
    {
      [`POST ${clients}`]: () => {
        routes.set(`GET ${clients}`, () => Response.json({ clients: [scale] }));
        return Promise.reject(new Error("connection closed"));
      },
    },
  );
  fireEvent.click(await findButton("Register a client"));
  await findButton("Register");
  enter("Name", scale.name);
  fireEvent.click(screen.getByRole("checkbox", { name: "Condition: write" }));
  submit("Register");
  await findButton("Revoke Kitchen scale");
  expect(await card("Filament API clients").findByRole("alert")).not.toBeNull();
  expect(requests("POST", clients)).toHaveLength(1);
  expect(screen.queryByRole("button", { name: "Copy secret" })).toBeNull();
});

test.each(["unreachable", "malformed"] as const)(
  "a client roster that is %s is not an empty roster",
  async (failure) => {
    mount(
      {},
      {
        [`GET ${clients}`]: () =>
          failure === "unreachable" ? Promise.reject(new Error("connection closed")) : Response.json({ clients: {} }),
      },
    );
    const clientCard = within(await screen.findByRole("region", { name: "Filament API clients" }));
    await clientCard.findByRole("alert");
    expect(clientCard.queryByRole("button", { name: "Register a client" })).toBeNull();
  },
);

test("a client missing from the refreshed roster does not reveal its secret", async () => {
  mount({}, { [`POST ${clients}`]: () => Response.json({ ...scale, secret: "fixture-discarded" }, { status: 201 }) });
  await registerClient();
  await findButton("Register a client");
  expect(screen.queryByRole("button", { name: "Copy secret" })).toBeNull();
  expect(document.body.textContent).not.toContain("fixture-discarded");
});

async function registerClient(clientName = scale.name) {
  fireEvent.click(await findButton("Register a client"));
  await findButton("Register");
  const name = enter("Name", clientName);
  fireEvent.click(screen.getByRole("checkbox", { name: "Condition: write" }));
  submit("Register");
  return name;
}

test.each([409, 422, 500])("registration refusal %i keeps the draft without revealing a secret", async (code) => {
  mount({}, { [`POST ${clients}`]: () => status(code) });
  const name = await registerClient();
  await card("Filament API clients").findByRole("alert");
  expect(name.isConnected).toBe(true);
  expect(name.value).toBe(scale.name);
  expect(button("Register").disabled).toBe(false);
  expect(screen.queryByRole("button", { name: "Copy secret" })).toBeNull();
});

test("registration closes when the workshop turns off required sign-in", async () => {
  mount({}, { [`POST ${clients}`]: () => status(403) });
  const name = await registerClient();
  await waitFor(() => expect(name.isConnected).toBe(false));
  expect(screen.queryByRole("button", { name: "Register a client" })).toBeNull();
  await findButton("Add an address");
});

test("a late registration response never reveals a secret to the next session", async () => {
  const response = Promise.withResolvers<Response>();
  const { change, requests } = mount({}, { [`POST ${clients}`]: () => response.promise });
  fireEvent.click(await findButton("Register a client"));
  await findButton("Register");
  enter("Name", scale.name);
  fireEvent.click(screen.getByRole("checkbox", { name: "Condition: write" }));
  submit("Register");
  await waitFor(() => expect(requests("POST", clients)).toHaveLength(1));
  await change({ session: member, invoiceAi: true });
  expect(requests("POST", clients)[0]?.signal?.aborted).toBe(true);
  response.resolve(Response.json({ ...scale, secret: "test-only-secret" }, { status: 201 }));
  await heading("No provider you can use");
  expect(screen.queryByRole("region", { name: "Filament API clients" })).toBeNull();
  expect(screen.queryByText("test-only-secret")).toBeNull();
});

test("a failed roster refresh does not lose the only copy of a confirmed registration", async () => {
  const { routes, requests } = mount(
    {},
    {
      [`POST ${clients}`]: () => {
        routes.set(`GET ${clients}`, () => status(503));
        return Response.json({ ...scale, secret: "test-only-secret" }, { status: 201 });
      },
    },
  );
  fireEvent.click(await findButton("Register a client"));
  await findButton("Register");
  enter("Name", scale.name);
  fireEvent.click(screen.getByRole("checkbox", { name: "Condition: write" }));
  submit("Register");
  await findButton("Copy secret");
  expect(await card("Filament API clients").findByRole("alert")).not.toBeNull();
  expect(requests("POST", clients)).toHaveLength(1);
  click("Done");
  await findButton("Register a client");
  expect(screen.queryByRole("button", { name: "Copy secret" })).toBeNull();
});

test("a completed registration with no secret in its answer closes the draft and leaves revocation available", async () => {
  const { routes, requests } = mount(
    {},
    {
      [`POST ${clients}`]: () => {
        routes.set(`GET ${clients}`, () => Response.json({ clients: [{ ...scale, last_request_at: null }] }));
        return Response.json([], { status: 201 });
      },
    },
  );
  fireEvent.click(await findButton("Register a client"));
  await findButton("Register");
  enter("Name", scale.name);
  fireEvent.click(screen.getByRole("checkbox", { name: "Condition: write" }));
  submit("Register");
  await findButton("Revoke Kitchen scale");
  expect(await card("Filament API clients").findByRole("alert")).not.toBeNull();
  expect(requests("POST", clients)).toHaveLength(1);
  expect(screen.queryByRole("textbox", { name: "Name" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Copy secret" })).toBeNull();
});

test("clipboard feedback belongs to the credential on screen and a denied copy keeps it available", async () => {
  const clipboard = navigator.clipboard;
  const copied: string[] = [];
  let denied = false;
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: {
      async writeText(value: string) {
        if (denied) throw new Error("Clipboard unavailable");
        copied.push(value);
      },
    },
  });
  try {
    const next = { ...scale, id: "scanner", name: "Shelf scanner" };
    const { routes } = mount(
      {},
      {
        [`GET ${clients}`]: () => Response.json({ clients: [scale, next] }),
        [`POST ${clients}`]: () => Response.json({ ...scale, secret: "test-only-secret" }, { status: 201 }),
      },
    );
    await registerClient();
    fireEvent.click(await findButton("Copy secret"));
    click("Copy token address");
    click("Copy client id");
    const shown = card("Filament API clients").getByRole("status");
    const feedback = shown.querySelector("[aria-live='polite']");
    await waitFor(() => {
      expect(copied).toEqual(["test-only-secret", "http://localhost/api/filament/v1/token", scale.id]);
      expect(feedback?.textContent?.trim().length ?? 0).toBeGreaterThan(0);
    });
    const copiedFeedback = feedback?.textContent;
    denied = true;
    click("Copy client id");
    await waitFor(() => expect(feedback?.textContent).not.toBe(copiedFeedback));
    expect(within(shown).getByText("test-only-secret")).not.toBeNull();

    click("Done");
    routes.set(`POST ${clients}`, () => Response.json({ ...next, secret: "fixture-next-secret" }, { status: 201 }));
    await registerClient(next.name);
    await findButton("Copy secret");
    const second = card("Filament API clients").getByRole("status");
    expect(second.querySelector("[aria-live='polite']")?.textContent?.trim()).toBe("");
    expect(within(second).queryByText("test-only-secret")).toBeNull();
  } finally {
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: clipboard });
  }
});

test("revoking asks for confirmation, keeps a refusal with the dialog, and accepts an already-removed client", async () => {
  const { routes, requests, change } = mount(
    {},
    {
      [`GET ${clients}`]: () => Response.json({ clients: [scale] }),
      [`DELETE ${clients}/${scale.id}`]: () => status(500),
    },
  );
  const trigger = await findButton("Revoke Kitchen scale");
  fireEvent.click(trigger);
  let dialog = await screen.findByRole("alertdialog", { name: "Revoke Kitchen scale?" });
  expect(requests("DELETE", `${clients}/${scale.id}`)).toHaveLength(0);
  await change({ visible: false });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  await change({ visible: true });
  dialog = screen.getByRole("alertdialog", { name: "Revoke Kitchen scale?" });
  fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));
  await within(dialog).findByRole("alert");
  routes.set(`DELETE ${clients}/${scale.id}`, () => {
    routes.set(`GET ${clients}`, () => Response.json({ clients: [] }));
    return status(404);
  });
  fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));
  await waitFor(() => expect(trigger.isConnected).toBe(false));
  expect(screen.queryByRole("button", { name: "Revoke Kitchen scale" })).toBeNull();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(requests("DELETE", `${clients}/${scale.id}`)).toHaveLength(2);
});

test("the native modal cancel event never sends a revoke", async () => {
  const { requests } = mount({}, { [`GET ${clients}`]: () => Response.json({ clients: [scale] }) });
  fireEvent.click(await findButton("Revoke Kitchen scale"));
  const dialog = await screen.findByRole("alertdialog", { name: "Revoke Kitchen scale?" });
  fireEvent(dialog, new Event("cancel", { cancelable: true }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(requests("DELETE", `${clients}/${scale.id}`)).toHaveLength(0);
  expect(button("Revoke Kitchen scale").disabled).toBe(false);
});

test("revocation closes the confirmation when the workshop turns off required sign-in", async () => {
  mount(
    {},
    {
      [`GET ${clients}`]: () => Response.json({ clients: [scale] }),
      [`DELETE ${clients}/${scale.id}`]: () => status(403),
    },
  );
  const client = await findButton("Revoke Kitchen scale");
  fireEvent.click(client);
  const dialog = await screen.findByRole("alertdialog");
  fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));
  await waitFor(() => expect(dialog.isConnected).toBe(false));
  expect(client.isConnected).toBe(false);
  expect(screen.queryByRole("button", { name: "Register a client" })).toBeNull();
});

test("an uncertain revoke refreshes the roster without retrying the write", async () => {
  const { requests, routes } = mount(
    {},
    {
      [`GET ${clients}`]: () => Response.json({ clients: [scale] }),
      [`DELETE ${clients}/${scale.id}`]: () => {
        routes.set(`GET ${clients}`, () => Response.json({ clients: [] }));
        return Promise.reject(new Error("connection closed"));
      },
    },
  );
  const client = await findButton("Revoke Kitchen scale");
  fireEvent.click(client);
  const dialog = await screen.findByRole("alertdialog");
  fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));
  await within(dialog).findByRole("alert");
  await waitFor(() => expect(client.isConnected).toBe(false));
  expect(requests("DELETE", `${clients}/${scale.id}`)).toHaveLength(1);
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(dialog.isConnected).toBe(false));
  expect(card("Filament API clients").queryByRole("alert")).toBeNull();
});

test("a 403 API client response explains open policy without hiding Spoolman; a 401 removes access to its editor", async () => {
  const { navigations, routes } = mount({}, { [`GET ${clients}`]: () => status(403) });
  await screen.findByText(/^Turn on Require sign-in/);
  expect(screen.queryByRole("button", { name: "Register a client" })).toBeNull();
  await findButton("Add an address");
  routes.set(`GET ${addresses}`, () => status(401));
  window.dispatchEvent(new Event("prism3d:tailscale"));
  await card("Spoolman-compatible API").findByRole("alert");
  expect(screen.queryByRole("button", { name: "Add an address" })).toBeNull();
  expect(navigations).toEqual([]);
});

test("ingress omits the tailnet picker and public address, without redirecting a denied request to local login", async () => {
  const ingressPath = "/api/hassio_ingress/fixture";
  const { requests, navigations } = mount(
    { standaloneFilament: true, ingressPath },
    {
      [`GET ${ingressPath}${clients}`]: () => status(403),
      [`GET ${ingressPath}${addresses}`]: () =>
        Response.json({
          addresses: [
            {
              id: "local",
              network: "192.0.2.2",
              name: "Print bench",
              created_at: scale.created_at,
              last_request_at: null,
            },
          ],
        }),
    },
  );
  await findButton("Add an address");
  await card("Filament API clients").findByRole("alert");
  expect(button("Add an address").disabled).toBe(false);
  expect(screen.queryByRole("button", { name: "Add from tailnet" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Copy spoolman server" })).toBeNull();
  expect(requests("GET", `${ingressPath}/api/filament/tailscale/devices`)).toHaveLength(0);
  expect(navigations).toEqual([]);
});
