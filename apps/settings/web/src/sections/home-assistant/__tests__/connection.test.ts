import { expect, spyOn, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import {
  button,
  climatePath,
  connectionPath,
  empty,
  field,
  mount,
  noContent,
  powerPath,
  provider,
  saved,
} from "./fixtures";

const methods = (api: ReturnType<typeof mount>, method: string) =>
  api.requests.filter((request) => request.method === method);
const savedTestPath = `${connectionPath}/test`;
const replacementUrl = "https://replacement.example";
const changed = "home_assistant_connection_changed";

function ready() {
  const api = mount();
  api.json(connectionPath, saved);
  api.json(powerPath, { bindings: [] });
  api.json(climatePath, { bindings: [] });
  api.json("/api/printers", []);
  api.json("/api/filament/places", { places: [] });
  return api;
}

function settingsConnection(services?: Parameters<typeof mount>[0]) {
  const api = mount({ installed: [], ...services });
  api.json(connectionPath, saved);
  return api;
}

async function openRemoval(page: ReturnType<typeof mount>["page"]) {
  fireEvent.click(await page.findByRole("button", { name: "Remove connection" }));
  return within(await page.findByRole("alertdialog", { name: "Remove connection?" }));
}

test("setup tests and stores with one PUT, then hides credentials and focuses the saved heading", async () => {
  const api = ready();
  const { page, doc } = api;
  api.json(connectionPath, empty);
  api.reply("PUT", connectionPath, () => {
    api.json(connectionPath, saved);
    return Response.json(saved);
  });

  fireEvent.input(await page.findByLabelText("Home Assistant URL"), { target: { value: `${provider}/` } });
  const token = "example-token-not-a-secret";
  const secret = field(page.getByLabelText("Access token"));
  expect(secret.getAttribute("type")).toBe("password");
  fireEvent.input(secret, { target: { value: token } });
  expect(page.queryByRole("button", { name: "Test connection" })).toBeNull();
  expect(page.queryByRole("button", { name: "Add sensor" })).toBeNull();
  fireEvent.click(page.getByRole("button", { name: "Test and save" }));
  const heading = await page.findByRole("heading", { name: "Home Assistant", description: /Status Connected/ });
  await waitFor(() => expect(doc.activeElement === heading).toBe(true));
  await page.findByRole("button", { name: "Add sensor" });
  expect(page.queryByLabelText("Access token")).toBeNull();
  expect(page.queryByText(provider)).toBeNull();
  expect(methods(api, "PUT")).toEqual([
    { method: "PUT", path: connectionPath, query: "", body: { url: provider, token } },
  ]);
  expect(methods(api, "POST")).toEqual([]);
  expect(api.unmatched).toEqual([]);
});

test("after saving a first connection, the empty climate list recovers after a transient read failure", async () => {
  const api = ready();
  const { page } = api;
  api.json(connectionPath, empty);
  const startup: number[] = [];
  api.reply("PUT", connectionPath, () => {
    api.json(connectionPath, saved);
    api.reply("GET", climatePath, () => {
      if (!startup.length) {
        startup.push(503);
        return new Response(null, { status: 503 });
      }
      startup.push(200);
      return Response.json({ bindings: [] });
    });
    return Response.json(saved);
  });

  fireEvent.input(await page.findByLabelText("Home Assistant URL"), { target: { value: provider } });
  fireEvent.input(page.getByLabelText("Access token"), { target: { value: "example-token-not-a-secret" } });
  fireEvent.click(page.getByRole("button", { name: "Test and save" }));
  const sensors = within(await page.findByRole("region", { name: "Sensors" }));
  // This also rejects a false pass from the unconfigured card's earlier dormant-binding read.
  await waitFor(() => expect(startup).toEqual([503, 200]));
  expect(sensors.queryByRole("list") === null).toBe(true);
  expect(sensors.queryByRole("alert")).toBeNull();
  expect(sensors.queryByRole("button", { name: "Retry climate sensors" })).toBeNull();
  expect(button(sensors.getByRole("button", { name: "Add sensor" })).disabled).toBe(false);
});

test("replacing starts blank, and a refused draft neither discloses the token nor changes the saved address", async () => {
  const api = ready();
  const { page, reply } = api;
  const token = "example-token-not-a-secret";
  reply("PUT", connectionPath, () => Response.json({ error: `Token ${token} was refused.` }, { status: 422 }));
  fireEvent.click(await page.findByRole("button", { name: "Edit connection" }));
  fireEvent.click(await page.findByRole("button", { name: "Replace token" }));
  const secret = field(await page.findByLabelText("New access token"));
  expect(secret.value).toBe("");
  fireEvent.input(secret, { target: { value: token } });
  fireEvent.click(page.getByRole("button", { name: "Keep saved token" }));
  await waitFor(() => expect(page.queryByLabelText("New access token") === null).toBe(true));
  fireEvent.click(await page.findByRole("button", { name: "Replace token" }));
  expect(field(await page.findByLabelText("New access token")).value).toBe("");
  fireEvent.input(await page.findByLabelText("Home Assistant URL"), { target: { value: replacementUrl } });
  await page.findByLabelText("Access token");
  fireEvent.click(page.getByRole("button", { name: "Test and save" }));
  expect((await page.findByRole("alert")).getAttribute("data-error")).toBe("token_missing");
  expect(methods(api, "PUT")).toEqual([]);
  fireEvent.input(page.getByLabelText("Access token"), { target: { value: token } });
  fireEvent.click(page.getByRole("button", { name: "Test and save" }));
  await waitFor(() => expect(page.getByRole("alert").getAttribute("data-error")).toBe("save_failed"));
  expect(page.getByRole("alert").textContent?.includes(token)).toBe(false);
  expect(field(page.getByLabelText("Home Assistant URL")).value).toBe(replacementUrl);
  fireEvent.click(page.getByRole("button", { name: "Cancel" }));
  expect(button(await page.findByRole("button", { name: "Add sensor" })).disabled).toBe(false);
  expect(page.getByRole("status").getAttribute("data-state")).toBe("connected");
  fireEvent.click(await page.findByRole("button", { name: "Edit connection" }));
  expect(field(await page.findByLabelText("Home Assistant URL")).value).toBe(provider);
  expect(page.queryByLabelText(/access token/i)).toBeNull();
});

test("saving a replacement address sends its new token and makes that address the saved connection", async () => {
  const api = settingsConnection();
  const { page } = api;
  const token = "example-replacement-token";
  const replacement = { ...saved, url: replacementUrl, revision: "connection-2" };
  api.reply("PUT", connectionPath, () => {
    api.json(connectionPath, replacement);
    return Response.json(replacement);
  });
  fireEvent.click(await page.findByRole("button", { name: "Edit connection" }));
  const address = await page.findByLabelText("Home Assistant URL");
  fireEvent.input(address, { target: { value: replacementUrl } });
  fireEvent.input(await page.findByLabelText("Access token"), { target: { value: token } });
  await api.element.updateComplete;
  fireEvent.click(page.getByRole("button", { name: "Test and save" }));
  await waitFor(() => expect(address.isConnected).toBe(false));
  fireEvent.click(await page.findByRole("button", { name: "Edit connection" }));
  expect(field(await page.findByLabelText("Home Assistant URL")).value).toBe(replacementUrl);
  expect(page.queryByLabelText(/access token/i)).toBeNull();
  expect(methods(api, "PUT")).toEqual([
    { method: "PUT", path: connectionPath, query: "", body: { url: replacementUrl, token } },
  ]);
});

test("Try now waits for the public monitor snapshot and never sends the token", async () => {
  const api = ready();
  const { page } = api;
  api.json(connectionPath, { ...saved, status: { state: "disconnected" } });
  const read = Promise.withResolvers<Response>();
  api.reply("POST", `${connectionPath}/test`, () => {
    api.reply("GET", connectionPath, () => read.promise);
    return noContent();
  });
  const tryNow = await page.findByRole("button", { name: "Try now" });
  expect(page.queryByRole("button", { name: "Add sensor" })).toBeNull();
  fireEvent.click(tryNow);
  await waitFor(() => expect(page.getByRole("status").getAttribute("data-state")).toBe("checking"));
  expect(button(page.getByRole("button", { name: "Edit connection" })).disabled).toBe(true);
  expect(methods(api, "POST")).toEqual([
    { method: "POST", path: `${connectionPath}/test`, query: "", body: { url: provider } },
  ]);
  api.json(connectionPath, saved);
  read.resolve(Response.json(saved));
  await waitFor(() => expect(page.getByRole("status").getAttribute("data-state")).toBe("connected"));
  expect(button(await page.findByRole("button", { name: "Add sensor" })).disabled).toBe(false);
  expect(page.queryByText(provider)).toBeNull();
});

test("a completed saved test uses the failed monitor check instead of treating its 204 as connected", async () => {
  const api = ready();
  const { page } = api;
  const response = Promise.withResolvers<Response>();
  api.reply("POST", savedTestPath, () => response.promise);
  fireEvent.click(await page.findByRole("button", { name: "Test connection" }));
  await waitFor(() => expect(page.getByRole("status").getAttribute("data-state")).toBe("checking"));
  expect(button(page.getByRole("button", { name: "Edit connection" })).disabled).toBe(true);
  expect(page.queryByLabelText("Home Assistant URL")).toBeNull();
  expect(methods(api, "POST")).toEqual([{ method: "POST", path: savedTestPath, query: "", body: { url: provider } }]);
  const checkedAt = "2026-01-10T12:00:00Z";
  const reason = "Token refused by the fixture";
  api.json(connectionPath, { ...saved, status: { state: "not_connected", checked_at: checkedAt, reason } });
  response.resolve(noContent());
  await waitFor(() => expect(page.getByRole("status").getAttribute("data-state")).toBe("not_connected"));
  const status = within(page.getByRole("status"));
  expect(status.getByRole("time").getAttribute("datetime")).toBe(checkedAt);
  expect(status.getByText(reason).textContent).toBe(reason);
  expect(page.getByText(provider).textContent).toBe(provider);
  expect(page.queryByRole("button", { name: "Add sensor" })).toBeNull();
  expect(page.queryByRole("button", { name: "Try now" })).toBeNull();
  expect(page.queryByLabelText("Access token")).toBeNull();
  expect(button(page.getByRole("button", { name: "Edit connection" })).disabled).toBe(false);
});

test("a stale saved test uses the replacement connection's unchecked status and address", async () => {
  const api = settingsConnection();
  api.reply("POST", savedTestPath, () => {
    api.json(connectionPath, { ...saved, url: replacementUrl, revision: "connection-2", status: undefined });
    return Response.json({ code: changed }, { status: 409 });
  });
  const { page } = api;
  fireEvent.click(await page.findByRole("button", { name: "Test connection" }));
  expect((await page.findByRole("alert")).getAttribute("data-error")).toBe(changed);
  expect(page.getByRole("status").getAttribute("data-state")).toBe("unchecked");
  fireEvent.click(page.getByRole("button", { name: "Edit connection" }));
  expect(field(await page.findByLabelText("Home Assistant URL")).value).toBe(replacementUrl);
  expect(page.queryByLabelText(/access token/i)).toBeNull();
  expect(methods(api, "PUT")).toEqual([]);
});

test("an open removal retains its confirmed revision across a poll and reconfirms after a conflict", async () => {
  const api = ready();
  const { page } = api;
  const replacement = { ...saved, revision: "connection-2" };
  api.reply("DELETE", connectionPath, (_, url) => {
    if (url.searchParams.get("revision") === replacement.revision) {
      api.json(connectionPath, empty);
      return noContent();
    }
    api.json(connectionPath, replacement);
    return Response.json({ code: changed }, { status: 409 });
  });
  await withPolls(api, async (poll) => {
    const first = await openRemoval(page);
    api.json(connectionPath, { ...replacement, status: { state: "not_connected" } });
    poll.run();
    await waitFor(() => expect(page.getByRole("status").getAttribute("data-state")).toBe("not_connected"));
    expect(methods(api, "DELETE")).toEqual([]);
    fireEvent.click(first.getByRole("button", { name: "Remove connection" }));
    await waitFor(() =>
      expect(page.getAllByRole("alert").map((alert) => alert.getAttribute("data-error"))).toEqual([changed]),
    );
    expect(page.queryByRole("alertdialog")).toBeNull();
    const second = await openRemoval(page);
    fireEvent.click(second.getByRole("button", { name: "Remove connection" }));
    expect(field(await page.findByLabelText("Home Assistant URL")).value).toBe("");
    expect(methods(api, "DELETE").map(({ query }) => query)).toEqual([
      "?revision=connection-1",
      "?revision=connection-2",
    ]);
  });
});

test("an ingress member sees supervisor status with no manual API or owner requests", async () => {
  const prefix = "/api/hassio_ingress/test";
  const api = mount({
    standaloneFilament: true,
    ingressPath: prefix,
    session: { epoch: 2, access: { role: "member", profile: "ada", version: 1, printer_ids: null } },
  });
  api.json(`${connectionPath}/status`, { state: "disconnected", reason: "supervisor" });
  await waitFor(() => expect(api.page.getByRole("status").getAttribute("data-state")).toBe("disconnected"));
  expect(api.page.getAllByRole("button")).toHaveLength(1);
  const help = api.page.getByRole("button", { name: "Learn more" });
  let entry: unknown;
  help.addEventListener("learn-more", (event) => {
    if (event instanceof CustomEvent) entry = event.detail;
  });
  help.click();
  expect(entry).toBe("settings.home-assistant");
  expect(api.page.queryByRole("region", { name: "Sensors" })).toBeNull();
  expect(api.unmatched).toEqual([]);
  expect(api.requests.map(({ path }) => path)).toEqual([`${prefix}${connectionPath}/status`]);
});

async function withPolls(
  api: ReturnType<typeof mount>,
  exercise: (clock: { run(): void; active(): number }) => Promise<void>,
) {
  const ticks = new Map<number, () => void>();
  let nextTimer = 0;
  const start = spyOn(api.view, "setInterval").mockImplementation((tick, delay) => {
    if (typeof tick !== "function" || delay !== 10_000) throw new Error("Unexpected polling schedule");
    ticks.set(++nextTimer, () => tick());
    return nextTimer;
  });
  const stop = spyOn(api.view, "clearInterval").mockImplementation((id) => {
    if (id !== undefined) ticks.delete(id);
  });
  try {
    await exercise({
      run: () => {
        for (const tick of ticks.values()) tick();
      },
      active: () => ticks.size,
    });
  } finally {
    start.mockRestore();
    stop.mockRestore();
  }
}

test("connection polling pauses outside General and after disconnect", async () => {
  const api = ready();
  await withPolls(api, async (poll) => {
    await api.page.findByRole("button", { name: "Edit connection" });
    expect(poll.active()).toBe(1);
    api.element.settings = { ...api.context, visible: false };
    await api.element.updateComplete;
    expect(poll.active()).toBe(0);

    api.json(connectionPath, { ...saved, status: { state: "disconnected" } });
    api.element.settings = api.context;
    await api.element.updateComplete;
    expect(poll.active()).toBe(1);
    poll.run();
    await api.page.findByRole("button", { name: "Try now" });
    expect(methods(api, "POST")).toEqual([]);
    expect(api.requests.some(({ path }) => path === `${connectionPath}/devices`)).toBe(false);
    api.element.remove();
    expect(poll.active()).toBe(0);
  });
});

test("a malformed settings reply is a retryable read failure, not an invitation to replace credentials", async () => {
  const { page, json } = settingsConnection();
  json(connectionPath, []);
  expect((await page.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
  expect(page.queryByLabelText("Home Assistant URL") === null).toBe(true);
  json(connectionPath, { ...saved, status: undefined });
  fireEvent.click(page.getByRole("button", { name: "Retry" }));
  await page.findByRole("button", { name: "Test connection" });
  expect(page.getByRole("status").getAttribute("data-state")).toBe("unchecked");
});

test("the HTTP warning is confined to a valid draft and an invalid address is not sent", async () => {
  const api = settingsConnection();
  api.json(connectionPath, { ...saved, url: "http://home-assistant.example" });
  const { page } = api;
  fireEvent.click(await page.findByRole("button", { name: "Edit connection" }));
  const url = await page.findByLabelText("Home Assistant URL");
  await waitFor(() => expect(api.doc.activeElement === url).toBe(true));
  expect((await page.findByRole("alert")).getAttribute("data-error")).toBe("unencrypted_http");
  fireEvent.input(url, { target: { value: "http://home-assistant.example?bad" } });
  await waitFor(() => expect(page.queryByRole("alert") === null).toBe(true));
  fireEvent.click(page.getByRole("button", { name: "Test and save" }));
  expect((await page.findByRole("alert")).getAttribute("data-error")).toBe("url_invalid");
  expect(api.requests.some(({ method }) => method === "PUT")).toBe(false);
});

test("keeping the saved token uses a tokenless write; conflict updates status but preserves the draft", async () => {
  const api = settingsConnection();
  const { page } = api;
  const other = "https://replacement.example";
  api.reply("PUT", connectionPath, () => {
    api.json(connectionPath, { ...saved, url: other, status: { state: "not_connected" } });
    return Response.json({ code: "home_assistant_connection_changed" }, { status: 409 });
  });
  fireEvent.click(await page.findByRole("button", { name: "Edit connection" }));
  const url = field(await page.findByLabelText("Home Assistant URL"));
  fireEvent.input(url, { target: { value: `${provider}/` } });
  fireEvent.click(page.getByRole("button", { name: "Test and save" }));
  expect((await page.findByRole("alert")).getAttribute("data-error")).toBe("home_assistant_connection_changed");
  expect(url.value).toBe(`${provider}/`);
  expect(api.requests.find(({ method }) => method === "PUT")?.body).toEqual({ url: provider });
  fireEvent.click(page.getByRole("button", { name: "Cancel" }));
  await page.findByRole("button", { name: "Edit connection" });
  expect(page.getByRole("status").getAttribute("data-state")).toBe("not_connected");
});

test("a failed recheck snapshot leaves a stale warning rather than reporting a connected check", async () => {
  const { page, reply } = settingsConnection();
  reply("POST", savedTestPath, () => {
    reply("GET", connectionPath, () => new Response(null, { status: 502 }));
    return noContent();
  });
  fireEvent.click(await page.findByRole("button", { name: "Test connection" }));
  expect((await page.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
  expect(page.getByRole("status").getAttribute("data-state")).toBe("connected");
  expect(page.queryByRole("button", { name: "Add sensor" }) === null).toBe(true);
});

test("a successful but non-204 recheck is a refusal", async () => {
  const { page, reply } = settingsConnection();
  reply("POST", savedTestPath, () => Response.json(null));
  fireEvent.click(await page.findByRole("button", { name: "Test connection" }));
  expect((await page.findByRole("alert")).getAttribute("data-error")).toBe("test_failed");
});

test("cancelling removal never writes; after a binding refusal, a successful remove returns to blank setup", async () => {
  const api = ready();
  const { page, reply } = api;
  const first = await openRemoval(page);
  fireEvent.click(first.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(page.queryByRole("alertdialog") === null).toBe(true));
  expect(methods(api, "DELETE")).toEqual([]);

  reply("DELETE", connectionPath, () =>
    Response.json({ error: "Remove place climate bindings first." }, { status: 409 }),
  );
  const dialog = await openRemoval(page);
  fireEvent.click(dialog.getByRole("button", { name: "Remove connection" }));
  await dialog.findByRole("alert");
  expect(button(dialog.getByRole("button", { name: "Cancel" })).disabled).toBe(false);
  expect(page.getByRole("status").getAttribute("data-state")).toBe("connected");
  reply("DELETE", connectionPath, () => {
    api.json(connectionPath, empty);
    return noContent();
  });
  fireEvent.click(dialog.getByRole("button", { name: "Remove connection" }));
  expect(field(await page.findByLabelText("Home Assistant URL")).value).toBe("");
  expect(field(page.getByLabelText("Access token")).value).toBe("");
  await waitFor(() => expect(page.queryByRole("alertdialog") === null).toBe(true));
  expect(page.queryByRole("region", { name: "Sensors" }) === null).toBe(true);
  expect(methods(api, "DELETE").map(({ query }) => query)).toEqual([
    "?revision=connection-1",
    "?revision=connection-1",
  ]);
});

test("a local session refusal redirects to sign-in with the Settings bookmark and hides cached credentials", async () => {
  const api = settingsConnection({
    returnUrl: new URL("https://example.test/settings?category=general#home-assistant"),
  });
  const redirect = spyOn(api.view.location, "assign").mockImplementation(() => {});
  try {
    api.reply("GET", connectionPath, () => new Response(null, { status: 401 }));
    expect((await api.page.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
    expect(redirect.mock.calls).toEqual([["/login?next=%2Fsettings%3Fcategory%3Dgeneral%23home-assistant"]]);
    expect(api.page.queryByRole("button", { name: "Edit connection" }) === null).toBe(true);
  } finally {
    redirect.mockRestore();
  }
});

test.each([5, 75, 3_000])("diagnostics expose the checked timestamp (%s minutes ago)", async (minutes) => {
  const now = Date.UTC(2026, 0, 2);
  const checkedAt = new Date(now - minutes * 60_000).toISOString();
  const clock = spyOn(Date, "now").mockReturnValue(now);
  try {
    const { page, json } = settingsConnection();
    json(connectionPath, { ...saved, status: { state: "not_connected", checked_at: checkedAt } });
    await page.findByRole("button", { name: "Edit connection" });
    const status = page.getByRole("status");
    expect(status.getAttribute("data-state")).toBe("not_connected");
    const time = within(status).getByRole("time");
    expect(time.getAttribute("datetime")).toBe(checkedAt);
  } finally {
    clock.mockRestore();
  }
});

test("the App Admin gets status, not the manual connection form, when the Supervisor check is refused", async () => {
  const api = settingsConnection({ ingressPath: "/api/hassio_ingress/fixture", standaloneFilament: true });
  api.json(`${connectionPath}/status`, { state: "not_connected" });
  await waitFor(() => expect(api.page.getByRole("status").getAttribute("data-state")).toBe("not_connected"));
  expect(api.page.queryByLabelText("Access token") === null).toBe(true);
  expect(api.unmatched).toEqual([]);
});
