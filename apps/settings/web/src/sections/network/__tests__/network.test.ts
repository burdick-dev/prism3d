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
import { proxyRows } from "../proxy-view";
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
const tailnet: Connection = {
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

test("grouped proxy rows keep the first addition date and most recent forwarding date", () => {
  const later = "2026-12-13T10:00:00Z";
  const latest = "2026-12-15T10:00:00Z";
  expect(
    proxyRows({
      seen_from: null,
      proxies: [
        { ...proxy("v4", "127.0.0.1"), last_forwarded_at: later },
        { ...proxy("v6", "::1"), created_at: later, last_forwarded_at: latest },
      ],
    }),
  ).toEqual([{ name: "Tailscale serve", network: "127.0.0.1, ::1", ids: ["v4", "v6"], created: date, used: latest }]);
});

test("an empty trust list without an observed address offers setup without a copy control", async () => {
  mount(settings(async (url) => (url === proxyPath ? Response.json({ proxies: [], seen_from: null }) : noToken())));
  const panel = within(await screen.findByRole("region", { name: "Trusted proxies" }));
  await panel.findByRole("button", { name: "Add a proxy" });
  expect(panel.queryAllByRole("article")).toEqual([]);
  expect(panel.queryByRole("button", { name: "Copy address seen" })).toBeNull();
  expect(panel.getByRole("button", { name: "Trust Tailscale serve" })).toBeInstanceOf(HTMLButtonElement);
});

test("an unreadable proxy list never offers edit controls", async () => {
  mount(settings(async (url) => (url === proxyPath ? Response.json({ seen_from: null }) : noToken())));
  const panel = within(await screen.findByRole("region", { name: "Trusted proxies" }));
  expect((await panel.findByRole("alert")).dataset["code"]).toBe("unread");
  expect(panel.queryAllByRole("button")).toEqual([]);
});

test("keeps the Network card when one bundled endpoint is missing", async () => {
  const section = mount(settings(async (url) => (url === tailPath ? noToken() : status(404))));
  await screen.findByRole("button", { name: "Add a token" });
  expect(screen.getByRole("region", { name: "Network" })).toBeInstanceOf(HTMLElement);
  expect(screen.queryByRole("region", { name: "Trusted proxies" })).toBeNull();
  let entry: unknown;
  section.addEventListener("learn-more", (event) => {
    if (event instanceof CustomEvent) entry = event.detail;
  });
  await click("Tailscale guide");
  expect(entry).toBe("help.tailscale");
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

test("cancel keeps both loopbacks; confirmation removes the group even if one was removed elsewhere", async () => {
  const ipv4 = proxy("v4", "127.0.0.1");
  const ipv6 = proxy("v6", "::1");
  const gateway = proxy("gateway", "192.0.2.15", "Workshop gateway");
  let entries = [ipv4, ipv6, gateway];
  mount(
    settings(async (url, init) => {
      if (url === tailPath) return noToken();
      if (url === proxyPath) return body(entries);
      if (init.method !== "DELETE") return status(404);
      if (url === `${proxyPath}/v6`) {
        entries = entries.filter((entry) => entry.id !== "v6");
        return status(404);
      }
      entries = entries.filter((entry) => entry.id !== "v4");
      return status(204);
    }),
  );

  await click("Remove Tailscale serve");
  await click("Cancel");
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(entries).toEqual([ipv4, ipv6, gateway]);
  await click("Remove Tailscale serve");
  await click("Stop trusting");
  await screen.findByRole("button", { name: "Trust Tailscale serve" });
  expect(screen.queryByRole("article", { name: "Tailscale serve" })).toBeNull();
  expect(screen.getByRole("article", { name: gateway.name })).toBeInstanceOf(HTMLElement);
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("an unconfirmed Tailscale serve write rereads the proxies without reporting success", async () => {
  let entries: ReturnType<typeof proxy>[] = [];
  mount(
    settings(async (url) => {
      if (url === tailPath) return noToken();
      if (url === proxyPath) return body(entries);
      if (url === `${proxyPath}/tailscale-serve`) {
        entries = [proxy("v4", "127.0.0.1"), proxy("v6", "::1")];
        throw new TypeError("Disconnected");
      }
      return status(404);
    }),
  );
  await click("Trust Tailscale serve");
  await click("Trust");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("unconfirmed");
  await screen.findByRole("article", { name: "Tailscale serve" });
  expect(screen.getByRole("alertdialog", { name: "Trust Tailscale serve?" })).toBeInstanceOf(HTMLElement);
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

test("a dropped access-token save rereads the tailnet without redisplaying the credential", async () => {
  const secret = "invented-token-not-displayed";
  const saved = { ...tailnet, kind: "access_token", read_failure: "Device read failed." };
  let connection: typeof saved | null = null;
  let posted: unknown;
  mount(
    settings(async (url, init) => {
      if (url === proxyPath) return body();
      if (init.method !== "PUT") return Response.json({ connection });
      if (typeof init.body === "string") posted = JSON.parse(init.body);
      connection = saved;
      throw new TypeError("Disconnected");
    }),
  );
  await click("Add a token");
  enter("Access token or OAuth client secret", ` ${secret} `);
  await submit("Save");
  const panel = within(await screen.findByRole("region", { name: "Tailscale" }));
  await panel.findByRole("button", { name: "Replace token" });
  expect(posted).toEqual({ secret, client_id: null });
  expect(panel.getByRole("code").textContent).toBe("test-tailnet.example · 2 devices · not read yet");
  expect(panel.getAllByRole("alert").map((alert) => alert.dataset["code"])).toEqual(["unconfirmed", "read_failure"]);
  expect(panel.queryByLabelText("Access token or OAuth client secret")).toBeNull();
  expect(screen.getByRole("region", { name: "Tailscale" }).textContent).not.toContain(secret); // allow-text-assert: secret absence
});

test("a refused token deletion retains the settings; a confirmed deletion returns to setup", async () => {
  let accepted = false;
  mount(
    settings(async (url, init) => {
      if (url === proxyPath) return body();
      if (init.method === "DELETE") return status(accepted ? 204 : 503);
      return Response.json({ connection: tailnet });
    }),
  );
  await click("Remove token");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("not_saved");
  expect(screen.getByRole("button", { name: "Replace token" })).toBeInstanceOf(HTMLButtonElement);
  accepted = true;
  await click("Remove token");
  await screen.findByRole("button", { name: "Add a token" });
  expect(screen.queryByRole("button", { name: "Remove token" })).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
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

test.each(["save-token", "forget-token", "trust-serve"])(
  "an expired session during %s returns to the exact Settings bookmark",
  async (action) => {
    const next = "/settings?category=general#network";
    const destination = await signInReturn(next, async () => {
      mount(
        settings(async (url, init) => {
          if (init.method && init.method !== "GET") return status(401);
          if (url === proxyPath) return body();
          return action === "forget-token" ? Response.json({ connection: tailnet }) : noToken();
        }),
      );
      if (action === "forget-token") await click("Remove token");
      if (action === "trust-serve") {
        await click("Trust Tailscale serve");
        await click("Trust");
      }
      if (action === "save-token") {
        await click("Add a token");
        enter("Access token or OAuth client secret", "not-a-real-credential");
        await submit("Save");
      }
    });
    expect(destination).toBe(`/login?next=${encodeURIComponent(next)}`);
  },
);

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
