import { afterEach, expect, spyOn, test } from "bun:test";
import type { FetchApi } from "@prism3d/shared/runtime";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import type { SectionContext } from "../../../../../../../shared/web/src/settings";
import {
  cleanup,
  click,
  enter,
  place,
  screen,
  settings,
  signInReturn,
  status,
  submit,
} from "../../sign-in/__tests__/fixture";
import { SettingsNetwork } from "../network";
import type { Connection } from "../network-data";
import { tailnetLine } from "../section-view";

afterEach(cleanup);

function mount(context: SectionContext) {
  const element = document.createElement("settings-network");
  if (!(element instanceof SettingsNetwork)) throw new Error("Network is not registered");
  element.settings = context;
  return place(element);
}

const proxyPath = "/api/filament/trusted-proxies";
const tailPath = "/api/filament/tailscale";
const date = "2026-12-01T12:00:00Z";
const proxy = (id: string, network: string, name = "Tailscale serve") => ({
  id,
  network,
  name,
  created_at: date,
  last_forwarded_at: null,
});
const body = (proxies: ReturnType<typeof proxy>[] = []) => Response.json({ proxies, seen_from: "192.0.2.4" });
const noToken = () => Response.json({ connection: null });
const tailnet = {
  kind: "oauth_client",
  saved_at: date,
  tailnet: "test-tailnet.example",
  read_at: null,
  read_failure: null,
  devices: 2,
};

const lastRead: Connection = {
  kind: "access_token",
  saved_at: date,
  tailnet: "tailnet.example",
  read_at: date,
  read_failure: null,
  devices: 1,
};

test.each([
  ["2026-12-01T12:00:10Z", "just now"],
  ["2026-12-01T12:01:10Z", "a minute ago"],
  ["2026-12-01T12:04:10Z", "4 minutes ago"],
])("formats the saved tailnet summary at %s", (clock, relative) => {
  expect(tailnetLine(lastRead, Date.parse(clock))).toBe(`tailnet.example · 1 device · read ${relative}`);
});

test("a tailnet read at least an hour ago shows its date and time", () => {
  const local = new Date(date).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
  expect(tailnetLine(lastRead, Date.parse("2026-12-01T13:00:00Z"))).toBe(`tailnet.example · 1 device · read ${local}`);
});

test("keeps the Network card when one bundled endpoint is missing", async () => {
  mount(settings(async (url) => (url === tailPath ? noToken() : status(404))));
  await screen.findByRole("button", { name: "Add a token" });
  expect(screen.getByRole("region", { name: "Network" })).toBeInstanceOf(HTMLElement);
  expect(screen.queryByRole("region", { name: "Trusted proxies" })).toBeNull();
});

test("reports Network unavailable when both optional endpoints are absent", async () => {
  const available = Promise.withResolvers<void>();
  mount(
    settings(async () => status(404), {
      reportAvailable: (shown) => {
        if (!shown) available.resolve();
      },
    }),
  );
  await available.promise;
  expect(screen.queryByRole("region", { name: "Network" })).toBeNull();
});

test("standalone Filament reports a missing endpoint as an outage, not an unsupported section", async () => {
  mount(settings(async () => status(404), { standaloneFilament: true }));
  const trusted = await screen.findByRole("region", { name: "Trusted proxies" });
  expect((await within(trusted).findByRole("alert")).dataset["code"]).toBe("unread");
});

test("a malformed Tailscale response does not offer to replace or remove a token", async () => {
  mount(settings(async (url) => (url === proxyPath ? body() : Response.json({ connection: true }))));
  const panel = await screen.findByRole("region", { name: "Tailscale" });
  expect((await within(panel).findByRole("alert")).dataset["code"]).toBe("unread");
  expect(within(panel).queryByRole("button", { name: "Remove token" })).toBeNull();
  expect(within(panel).queryByRole("button", { name: "Replace token" })).toBeNull();
});

test("an address refused by the server keeps the proxy draft open", async () => {
  let input: unknown;
  mount(
    settings(async (url, init) => {
      if (url === tailPath) return noToken();
      if (url === proxyPath && init.method !== "POST") return body();
      if (url === proxyPath && typeof init.body === "string") {
        input = JSON.parse(init.body);
        return Response.json({ error: "Overlaps the allowlist." }, { status: 409 });
      }
      return status(404);
    }),
  );
  await click("Add a proxy");
  enter("Address", " 192.0.2.15 ");
  enter("What it is", "Workshop gateway");
  await submit("Add");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("not_saved");
  const field = screen.getByRole("textbox", { name: "Address" });
  expect(field instanceof HTMLInputElement && field.value).toBe(" 192.0.2.15 ");
  expect(input).toEqual({ network: "192.0.2.15", name: "Workshop gateway" });
});

test("trusting Tailscale serve confirms first and groups both immutable loopback inputs", async () => {
  let proxies: ReturnType<typeof proxy>[] = [];
  mount(
    settings(async (url, init) => {
      if (url === tailPath) return noToken();
      if (url === proxyPath) return body(proxies);
      if (url === `${proxyPath}/tailscale-serve` && init.method === "POST") {
        proxies = [proxy("loopback-v4", "127.0.0.1"), proxy("loopback-v6", "::1")];
        return status(201);
      }
      return status(404);
    }),
  );
  await click("Trust Tailscale serve");
  const dialog = await screen.findByRole("alertdialog", { name: "Trust Tailscale serve?" });
  expect(screen.queryByRole("article", { name: "Tailscale serve" })).toBeNull();
  fireEvent.click(within(dialog).getByRole("button", { name: "Trust" }));
  expect(await screen.findAllByRole("article", { name: "Tailscale serve" })).toHaveLength(1);
  expect(screen.queryByRole("button", { name: "Trust Tailscale serve" })).toBeNull();
});

test("a grouped proxy removal shows partial failure and retains the surviving address", async () => {
  let proxies = [proxy("loopback-v4", "127.0.0.1"), proxy("loopback-v6", "::1")];
  mount(
    settings(async (url) => {
      if (url === tailPath) return noToken();
      if (url === proxyPath) return body(proxies);
      if (url === `${proxyPath}/loopback-v4`) {
        proxies = [proxy("loopback-v6", "::1")];
        return status(204);
      }
      return status(503);
    }),
  );
  await click("Remove Tailscale serve");
  const dialog = await screen.findByRole("alertdialog", { name: "Stop trusting Tailscale serve?" });
  fireEvent.click(within(dialog).getByRole("button", { name: "Stop trusting" }));
  expect((await within(dialog).findByRole("alert")).dataset["code"]).toBe("not_saved");
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  await screen.findByRole("button", { name: "Trust Tailscale serve" });
  expect(screen.getAllByRole("article", { name: "Tailscale serve" })).toHaveLength(1);
});

test("a refused token remains in the draft and a successful OAuth retry clears it", async () => {
  let reject = true;
  let submitted: unknown;
  let connection: typeof tailnet | null = null;
  const fetch: FetchApi = async (url, init) => {
    if (url === proxyPath) return body();
    if (init.method !== "PUT") return Response.json({ connection });
    if (typeof init.body === "string") submitted = JSON.parse(init.body);
    if (reject) return Response.json({ error: "Device read refused." }, { status: 422 });
    connection = tailnet;
    return Response.json({ connection });
  };
  const context = settings(fetch);
  const element = mount(context);
  await click("Add a token");
  enter("Access token or OAuth client secret", "example-secret");
  enter("OAuth client ID, only for an OAuth client", "example-id");
  await submit("Save");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("not_saved");
  element.settings = { ...context, visible: false };
  await element.updateComplete;
  element.settings = context;
  await element.updateComplete;
  reject = false;
  await submit("Save");
  await screen.findByRole("button", { name: "Replace token" });
  expect(screen.queryByLabelText("Access token or OAuth client secret")).toBeNull();
  expect(submitted).toEqual({ secret: "example-secret", client_id: "example-id" });
});

test("a lost token removal answer refreshes the connection and is not treated as confirmed", async () => {
  let saved = true;
  mount(
    settings(async (url, init) => {
      if (url === proxyPath) return body();
      if (init.method === "DELETE") {
        saved = false;
        throw new Error("Disconnected");
      }
      return saved ? Response.json({ connection: tailnet }) : noToken();
    }),
  );
  await click("Remove token");
  await screen.findByRole("button", { name: "Add a token" });
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("unconfirmed");
  await waitFor(() => expect(screen.queryByRole("button", { name: "Remove token" })).toBeNull());
});

test("an empty proxy form can be corrected and saves the named address", async () => {
  let rows: ReturnType<typeof proxy>[] = [];
  mount(
    settings(async (url, init) => {
      if (url === tailPath) return noToken();
      if (url !== proxyPath) return status(404);
      if (init.method === "POST") {
        rows = [proxy("proxy-a", "192.0.2.15", "Workshop gateway")];
        return status(201);
      }
      return body(rows);
    }),
  );
  await click("Add a proxy");
  await submit("Add");
  await waitFor(() => expect(screen.getByRole("alert").dataset["code"]).toBe("no_address"));
  enter("Address", "192.0.2.15");
  await submit("Add");
  await waitFor(() => expect(screen.getByRole("alert").dataset["code"]).toBe("no_name"));
  enter("What it is", "Workshop gateway");
  await submit("Add");
  await screen.findByRole("article", { name: "Workshop gateway" });
  expect(screen.queryByRole("textbox", { name: "Address" })).toBeNull();
});

test("a token draft requires a credential before contacting the service", async () => {
  let attempted = false;
  mount(
    settings(async (url, init) => {
      if (url === proxyPath) return body();
      if (init.method === "PUT") attempted = true;
      return noToken();
    }),
  );
  await click("Add a token");
  await submit("Save");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("no_credential");
  expect(attempted).toBe(false);
});

test("Network hides before returning a signed-out Admin to Settings sign-in", async () => {
  const next = "/settings?category=filament";
  const destination = await signInReturn(next, async () => {
    mount(settings(async (url) => (url === proxyPath ? status(401) : noToken())));
  });
  expect(destination).toBe(`/login?next=${encodeURIComponent(next)}`);
  expect(screen.queryByRole("region", { name: "Network" })).toBeNull();
});

test("copying the observed address passes the exact value, and a blocked clipboard leaves it selectable", async () => {
  let address = "";
  const copy = spyOn(navigator.clipboard, "writeText").mockImplementation(async (value) => {
    address = value;
  });
  try {
    mount(settings(async (url) => (url === proxyPath ? body() : noToken())));
    const button = await screen.findByRole("button", { name: "Copy address seen" });
    fireEvent.click(button);
    await waitFor(() => expect(address).toBe("192.0.2.4"));
    copy.mockRejectedValue(new Error("Clipboard permission denied"));
    fireEvent.click(button);
    // A clipboard error must leave the exact address present for manual copy.
    await waitFor(() => expect(screen.getByRole("code").textContent).toBe("192.0.2.4"));
  } finally {
    copy.mockRestore();
  }
});
