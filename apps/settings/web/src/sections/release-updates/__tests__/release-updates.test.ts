import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { fireEvent, waitFor } from "@testing-library/dom";
import type { SectionContext, SettingsSession } from "../../../../../../../shared/web/src/settings";
import { cleanup, click, place, runtime, screen, settings, status } from "../../sign-in/__tests__/fixture";
import type { Release, ReleaseSettings } from "../api";
import { SettingsReleaseUpdates } from "../section";

const path = "/api/settings/release-updates";
const checked = "2026-12-20T09:00:00Z";
const off: ReleaseSettings = { enabled: false, installed: "2026.12.0-alpha.1", result: null };
const enabled = { ...off, enabled: true };
const update: Release = {
  version: "2026.12.0-alpha.2",
  notes: "https://github.com/prism3d-app/prism3d/releases/tag/v2026.12.0-alpha.2",
  upgrade: {
    breaking_changes: true,
    backup_required: true,
    supported_from: ["2026.12.0-alpha.1"],
    migration: "Use the migration tool before restarting.",
    manual_steps: "Preserve a copy of your keys.",
    recovery: "Restore the old keys and database together.",
  },
};
const firstCheck = { checked_at: checked, stale: false, update };
const published = { ...enabled, result: firstCheck };
const current = { ...enabled, result: { checked_at: "2026-12-21T09:00:00Z", stale: false, update: null } };
const member: SettingsSession = {
  epoch: 2,
  access: { role: "member", profile: "amy", version: 1, printer_ids: [] },
};

beforeEach(() => {
  const clock = spyOn(Date, "now").mockReturnValue(Date.parse("2026-12-22T09:00:00Z"));
  return () => clock.mockRestore();
});
afterEach(cleanup);

function mount(context: SectionContext) {
  const element = new SettingsReleaseUpdates();
  element.settings = context;
  return place(element);
}

function state(name: string) {
  return document.querySelector(`[data-state="${name}"]`);
}

function toggle() {
  return screen.findByRole("switch", { name: "Check for new releases" });
}

function notes() {
  return screen.queryByRole("link", { name: "Release notes" });
}

test("consent stays off until explicitly saved and neither cancel nor enabling checks a release", async () => {
  const writes: { url: string; method: string; body: unknown }[] = [];
  let saved: ReleaseSettings = off;
  mount(
    settings(async (url, init) => {
      if (init.method && typeof init.body === "string") {
        writes.push({ url, method: init.method, body: JSON.parse(init.body) });
        saved = enabled;
      }
      return Response.json(saved);
    }),
  );
  const control = await toggle();
  expect(control.getAttribute("aria-checked")).toBe("false");
  fireEvent.click(control);
  await screen.findByRole("button", { name: "Turn on" });
  expect(screen.getAllByRole("listitem")).toHaveLength(5);
  expect(control.getAttribute("aria-checked")).toBe("false");
  await click("Cancel");
  expect(screen.queryByRole("button", { name: "Turn on" })).toBeNull();
  expect(writes).toEqual([]);
  fireEvent.click(control);
  await click("Turn on");
  await screen.findByRole("button", { name: "Check now" });
  expect(control.getAttribute("aria-checked")).toBe("true");
  expect(state("unchecked")).not.toBeNull();
  expect(writes).toEqual([{ url: path, method: "PUT", body: { enabled: true } }]);
});

test("a failed consent write leaves checks off and retry still needs explicit approval", async () => {
  mount(settings(async (_url, init) => (init.method === "PUT" ? status(503) : Response.json(off))));
  fireEvent.click(await toggle());
  await click("Turn on");
  expect((await screen.findByRole("alert")).getAttribute("data-code")).toBe("save_failed");
  expect((await toggle()).getAttribute("aria-checked")).toBe("false");
  fireEvent.click(await toggle());
  await screen.findByRole("button", { name: "Turn on" });
  expect(screen.queryByRole("button", { name: "Check now" })).toBeNull();
});

test("a check sends an empty JSON object once and prevents changes until it finishes", async () => {
  const pending = Promise.withResolvers<Response>();
  const requests: unknown[] = [];
  let saved: ReleaseSettings = enabled;
  mount(
    settings(async (url, init) => {
      if (!init.method) return Response.json(saved);
      requests.push([url, init.method, new Headers(init.headers).get("Content-Type"), init.body]);
      return pending.promise;
    }),
  );
  const check = await screen.findByRole("button", { name: "Check now" });
  fireEvent.click(check);
  fireEvent.click(check);
  await waitFor(() => expect(state("checking")).not.toBeNull());
  expect(check.hasAttribute("disabled")).toBe(true);
  expect((await toggle()).hasAttribute("disabled")).toBe(true);
  saved = published;
  pending.resolve(Response.json(saved));
  await screen.findByRole("button", { name: "Check again" });
  expect(requests).toEqual([[`${path}/check`, "POST", "application/json", "{}"]]);
  expect(notes()?.getAttribute("href")).toBe(update.notes);
  expect(state("available")?.querySelector("time")?.dateTime).toBe(checked);
  expect(screen.getByText(update.version).tagName).toBe("SPAN");
  expect(screen.getByText(update.upgrade.manual_steps).tagName).toBe("LI");
  expect(screen.getAllByRole("listitem")).toHaveLength(7);
});

test("standalone Filament shows its own release guidance and does not suggest a workshop upgrade", async () => {
  const upgrade = { ...update.upgrade, supported_from: [], migration: "fresh install only" };
  const result = { ...firstCheck, update: { ...update, upgrade } };
  mount(settings(async () => Response.json({ ...enabled, result }), { standaloneFilament: true }));
  await screen.findByRole("link", { name: "Release notes" });
  expect(screen.getByText(/^Use the standalone Filament package/).tagName).toBe("LI");
  expect(screen.getByText("Migration: fresh install only").tagName).toBe("LI");
  expect(screen.queryByText(/^Upgrade the workshop/)).toBeNull();
});

test("a failed recheck keeps the previous notice and advice until a successful retry replaces both", async () => {
  let saved: ReleaseSettings = published;
  let failure = true;
  mount(
    settings(async (_url, init) => {
      if (init.method === "POST") {
        if (failure) return status(502);
        saved = current;
      }
      return Response.json(saved);
    }),
  );
  await click("Check again");
  expect((await screen.findByRole("alert")).getAttribute("data-code")).toBe("check_failed");
  expect(notes()?.getAttribute("href")).toBe(update.notes);
  expect(state("available")?.querySelector("time")?.dateTime).toBe(checked);
  expect(screen.getAllByRole("listitem")).toHaveLength(7);
  failure = false;
  await click("Try again");
  await waitFor(() => expect(state("current")?.querySelector("time")?.dateTime).toBe("2026-12-21T09:00:00Z"));
  expect(screen.queryByRole("alert")).toBeNull();
  expect(notes()).toBeNull();
  expect(screen.queryByRole("list")).toBeNull();
});

test("turning off removes the result and retry action even after a failed check", async () => {
  let saved: ReleaseSettings = published;
  const changes: unknown[] = [];
  mount(
    settings(async (url, init) => {
      if (init.method === "POST") throw new Error("offline");
      if (init.method === "PUT") {
        changes.push([url, init.body]);
        saved = off;
      }
      return Response.json(saved);
    }),
  );
  await click("Check again");
  await screen.findByRole("button", { name: "Try again" });
  fireEvent.click(await toggle());
  await waitFor(() => expect(state("cleared")).not.toBeNull());
  expect(changes).toEqual([[path, '{"enabled":false}']]);
  expect((await toggle()).getAttribute("aria-checked")).toBe("false");
  expect(notes()).toBeNull();
  expect(document.querySelector("time")).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
});

test.each([
  { ...firstCheck, stale: true, update: null },
  { ...firstCheck, checked_at: "2026-12-15T09:00:00Z" },
])("a stale result keeps only the time and a manual recheck", async (result) => {
  mount(settings(async () => Response.json({ ...enabled, result })));
  await screen.findByRole("button", { name: "Check again" });
  expect(state("stale")?.querySelector("time")?.dateTime).toBe(result.checked_at);
  expect(notes()).toBeNull();
  expect(screen.queryByRole("list")).toBeNull();
  expect(state("current")).toBeNull();
});

test.each([
  { ...update, notes: "https://example.org/releases/tag/v2026.12.0-alpha.2" },
  { ...update, notes: "https://github.com/prism3d-app/prism3d/releases/tag/v2026.12.0-alpha.3" },
  { ...update, version: "2026.01.1", notes: "https://github.com/prism3d-app/prism3d/releases/tag/v2026.01.1" },
  { ...update, upgrade: { ...update.upgrade, recovery: null } },
])("untrusted release metadata never creates a link or upgrade advice", async (candidate) => {
  mount(settings(async () => Response.json({ ...enabled, result: { ...firstCheck, update: candidate } })));
  expect((await screen.findByRole("alert")).getAttribute("data-code")).toBe("read_failed");
  expect(notes()).toBeNull();
  expect(screen.queryByRole("list")).toBeNull();
});

test("unpublished builds do not offer controls or show a cached notice", async () => {
  mount(settings(async () => Response.json({ ...published, installed: null })));
  await waitFor(() => expect(state("unpublished")).not.toBeNull());
  expect(screen.queryByRole("switch")).toBeNull();
  expect(screen.queryByRole("button", { name: "Check again" })).toBeNull();
  expect(notes()).toBeNull();
});

test("a local read can fail and recover without checking GitHub", async () => {
  let failing = true;
  const requests: string[] = [];
  mount(
    settings(async (url, init) => {
      requests.push(`${init.method ?? "GET"} ${url}`);
      return failing ? status(503) : Response.json(enabled);
    }),
  );
  expect((await screen.findByRole("alert")).getAttribute("data-code")).toBe("read_failed");
  expect(screen.queryByRole("switch")).toBeNull();
  failing = false;
  await click("Retry");
  await screen.findByRole("button", { name: "Check now" });
  expect(screen.queryByRole("alert")).toBeNull();
  expect(requests).toEqual([`GET ${path}`, `GET ${path}`]);
});

test("members see a disabled switch without reading private workshop results", async () => {
  const requests: string[] = [];
  mount(
    settings(
      async (url) => {
        requests.push(url);
        return Response.json(published);
      },
      {},
      member.access,
    ),
  );
  expect((await toggle()).hasAttribute("disabled")).toBe(true);
  expect(notes()).toBeNull();
  expect(requests).toEqual([]);
});

test("Supervisor ingress delegates updates to Home Assistant without reading settings", async () => {
  const requests: string[] = [];
  mount(
    settings(
      async (url) => {
        requests.push(url);
        return Response.json(enabled);
      },
      { ingressPath: "/api/hassio_ingress/example" },
    ),
  );
  await waitFor(() => expect(state("supervisor")).not.toBeNull());
  expect(screen.queryByRole("switch")).toBeNull();
  expect(requests).toEqual([]);
});

test("denial during a check hides previous private results and all actions", async () => {
  mount(settings(async (_url, init) => (init.method === "POST" ? status(403) : Response.json(published))));
  await click("Check again");
  expect((await screen.findByRole("alert")).getAttribute("data-code")).toBe("denied");
  expect(screen.queryByRole("switch")).toBeNull();
  expect(notes()).toBeNull();
});

test("opening another category skips the read; leaving during the first read cancels it", async () => {
  const pending = Promise.withResolvers<Response>();
  const started = Promise.withResolvers<AbortSignal | null | undefined>();
  const requests: string[] = [];
  const context = settings(
    async (url, init) => {
      requests.push(url);
      started.resolve(init.signal);
      return pending.promise;
    },
    { visible: false },
  );
  const element = mount(context);
  await element.updateComplete;
  expect(requests).toEqual([]);
  element.settings = { ...context, visible: true };
  const signal = await started.promise;
  await waitFor(() => expect(state("loading")).not.toBeNull());
  expect(screen.queryByRole("switch")).toBeNull();
  element.remove();
  expect(signal?.aborted).toBe(true);
  pending.resolve(Response.json(published));
});

test("a refused background refresh retains the result for an outage but hides it after access loss", async () => {
  let reply: number | undefined;
  mount(
    settings(async (_url, init) => {
      if (init.method === "POST") {
        reply = 503;
        return Response.json(published);
      }
      return reply ? status(reply) : Response.json(enabled);
    }),
  );
  await click("Check now");
  expect((await screen.findByRole("alert")).getAttribute("data-code")).toBe("read_failed");
  expect(notes()?.getAttribute("href")).toBe(update.notes);
  expect((await toggle()).hasAttribute("disabled")).toBe(true);
  reply = 401;
  await click("Retry");
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-code")).toBe("denied"));
  expect(notes()).toBeNull();
  expect(screen.queryByRole("switch")).toBeNull();
});

test("a late answer cannot follow an Admin into a Member session or start a Member read", async () => {
  const pending = Promise.withResolvers<Response>();
  const started = Promise.withResolvers<AbortSignal | null | undefined>();
  const reads: string[] = [];
  const context = settings(async (url, init) => {
    if (init.method === "POST") {
      started.resolve(init.signal);
      return pending.promise;
    }
    reads.push(url);
    return Response.json(enabled);
  });
  const element = mount(context);
  await click("Check now");
  const signal = await started.promise;
  runtime().setSession(member);
  element.settings = { ...context, session: member };
  pending.resolve(Response.json(published));
  await element.updateComplete;
  expect(signal?.aborted).toBe(true);
  expect((await toggle()).hasAttribute("disabled")).toBe(true);
  expect(notes()).toBeNull();
  expect(reads).toEqual([path]);
});
