import { afterEach, expect, test } from "bun:test";
import type { FetchApi } from "@prism3d/shared/runtime";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import type { SectionContext } from "../../../../../../../shared/web/src/settings";
import { cleanup, click, enter, place, screen, settings, status, submit } from "../../sign-in/__tests__/fixture";
import { SettingsNetwork } from "../network";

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
