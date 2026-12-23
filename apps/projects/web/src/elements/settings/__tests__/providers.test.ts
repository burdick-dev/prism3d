import { afterEach, expect, test } from "bun:test";
import { screen, waitFor, within } from "@testing-library/dom";
import {
  alertCode,
  cleanup,
  click,
  discover,
  empty,
  enginesPath,
  place,
  region,
  row,
  searxng,
  settingsPath,
  tavily,
  testPath,
} from "./fixture";

afterEach(cleanup);

const pickerTitle = "Choose a default search provider";
const summaryTitle = "Default search provider";
const engineTitle = "Choose search engines";
const overviewTitle = "Built-in search (SearXNG)";

test("default provider opens from its bookmark and retains the rejected choice across categories", async () => {
  const view = place({ hash: "#discover-default-provider" });
  view.route("GET", settingsPath, Response.json({ ...discover, default_provider: "brave" }));
  const heading = await screen.findByRole("heading", { name: summaryTitle });
  expect(document.activeElement).toBe(heading);
  click("Change default", region(summaryTitle));
  await screen.findByRole("heading", { name: pickerTitle });
  const picker = region(pickerTitle);
  expect(picker.getByRole("radio", { name: "Tavily" })).toHaveProperty("disabled", true);
  expect(picker.getByRole("radio", { name: "Brave Search" })).toHaveProperty("checked", true);
  picker.getByRole("radio", { name: "No default" }).click();
  await view.visible(false);
  expect(screen.queryByRole("heading", { name: pickerTitle })).toBeNull();
  await view.visible(true);
  expect(picker.getByRole("radio", { name: "No default" })).toHaveProperty("checked", true);
  view.route("PUT", settingsPath, empty(422));
  click("Save", picker);
  expect(await alertCode()).toBe("default_rejected");
  expect(picker.getByRole("radio", { name: "No default" })).toHaveProperty("checked", true);
  click("Cancel", picker);
  const defaultRow = within(await screen.findByRole("group", { name: "Default for Discover" }));
  const opener = await defaultRow.findByRole("button", { name: "Change" });
  expect(document.activeElement).toBe(opener);
  click("Change", defaultRow);
  await screen.findByRole("heading", { name: pickerTitle });
  expect(region(pickerTitle).getByRole("radio", { name: "Brave Search" })).toHaveProperty("checked", true);
});

test("saving and clearing a default writes only its preference and keeps unavailable providers disabled", async () => {
  const view = place({ hash: "#discover-default-provider" });
  await screen.findByRole("heading", { name: pickerTitle });
  const picker = region(pickerTitle);
  expect(picker.getByRole("button", { name: "Save" })).toHaveProperty("disabled", true);
  expect(picker.getAllByRole<HTMLInputElement>("radio").map(({ value }) => value)).toEqual([
    "",
    "searxng",
    "brave",
    "tavily",
  ]);
  expect(picker.getByRole("radio", { name: "Tavily" })).toHaveProperty("disabled", true);
  const pending = Promise.withResolvers<Response>();
  view.route("PUT", settingsPath, () => pending.promise);
  picker.getByRole("radio", { name: "Brave Search" }).click();
  await view.tagged.updateComplete;
  click("Save", picker);
  expect(await picker.findByRole("button", { name: "Saving…" })).toHaveProperty("disabled", true);
  expect(picker.getByRole("button", { name: "Cancel" })).toHaveProperty("disabled", true);
  view.route("GET", settingsPath, Response.json({ ...discover, default_provider: "brave" }));
  pending.resolve(empty(204));
  await screen.findByRole("heading", { name: summaryTitle });
  const summary = region(summaryTitle);
  expect((await summary.findByRole("status")).getAttribute("data-state")).toBe("default-saved");
  expect(document.activeElement).toBe(summary.getByRole("heading"));
  view.route("PUT", settingsPath, () => {
    view.route("GET", settingsPath, Response.json(discover));
    return empty(204);
  });
  click("Clear default", summary);
  await waitFor(() =>
    expect(summary.getByRole("button", { name: "Choose default" })).toHaveProperty("disabled", false),
  );
  click("Back to Search providers", summary);
  await view.tagged.updateComplete;
  const opener = row("Default for Discover").getByRole("button", { name: "Change" });
  expect(document.activeElement).toBe(opener);
  opener.click();
  click("Choose default", within(await screen.findByRole("region", { name: summaryTitle })));
  expect(await screen.findByRole("radio", { name: "No default" })).toHaveProperty("checked", true);
  expect(view.requests.filter(({ method }) => method !== "GET").map(({ url, body }) => ({ url, body }))).toEqual([
    { url: settingsPath, body: { action: "set_default_provider", default_provider: "brave" } },
    { url: settingsPath, body: { action: "set_default_provider", default_provider: null } },
  ]);
});

test("SearXNG is read only after Library is shown and its picker preserves a draft while hidden", async () => {
  const view = place({ visible: false, hash: "#searxng-engines" });
  await view.tagged.updateComplete;
  expect(view.requests.some(({ url }) => url === enginesPath)).toBe(false);
  const pending = Promise.withResolvers<Response>();
  view.route("GET", enginesPath, () => pending.promise);
  await view.visible(true);
  await screen.findByRole("heading", { name: engineTitle });
  const picker = region(engineTitle);
  expect(picker.getByRole("button", { name: "Save" })).toHaveProperty("disabled", true);
  pending.resolve(Response.json({ available: ["Engine one", "Engine two"], selected: ["Engine one"] }));
  const option = await picker.findByRole("checkbox", { name: "Engine two" });
  option.click();
  await view.visible(false);
  await view.visible(true);
  expect(picker.getByRole("checkbox", { name: "Engine two" })).toHaveProperty("checked", true);
  click("Cancel", picker);
  await screen.findByRole("heading", { name: overviewTitle });
  expect(document.activeElement).toBe(region(overviewTitle).getByRole("heading"));
  click("Change engines", region(overviewTitle));
  await screen.findByRole("heading", { name: engineTitle });
  expect(region(engineTitle).getByRole("checkbox", { name: "Engine two" })).toHaveProperty("checked", false);
});

test("a failed SearXNG save preserves the draft and reload discards only retired choices", async () => {
  const view = place({ hash: "#searxng-engines" });
  await screen.findByRole("checkbox", { name: "Engine two" });
  const picker = region(engineTitle);
  picker.getByRole("checkbox", { name: "Engine two" }).click();
  expect(picker.getByRole("checkbox", { name: "Engine two" })).toHaveProperty("checked", true);
  await view.tagged.updateComplete;
  view.route("PUT", enginesPath, empty(503));
  click("Save", picker);
  expect(await alertCode()).toBe("save_failed");
  view.route("GET", enginesPath, Response.json({ available: ["Engine two"], selected: [] }));
  click("Reload engine list", picker);
  await waitFor(() => expect(Boolean(picker.queryByRole("checkbox", { name: "Engine one" }))).toBe(false));
  expect(picker.getByRole("checkbox", { name: "Engine two" })).toHaveProperty("checked", true);
  view.route("PUT", enginesPath, () => {
    view.route("GET", enginesPath, Response.json({ available: ["Engine two"], selected: ["Engine two"] }));
    return empty(204);
  });
  click("Save", picker);
  await screen.findByRole("heading", { name: overviewTitle });
  expect(
    region(overviewTitle)
      .getAllByRole("status")
      .map((status) => status.getAttribute("data-state")),
  ).toContainEqual("engines-saved");
  expect(view.requests.filter(({ method }) => method === "PUT").at(-1)?.body).toEqual({ engines: ["Engine two"] });
});

test("a partial built-in check leaves all selected engines saved without sending a hosted key", async () => {
  const view = place();
  const selected = ["Engine one", "Engine two"];
  view.route("GET", enginesPath, Response.json({ available: selected, selected }));
  await screen.findByRole("group", { name: "SearXNG" });
  click("Manage", row("SearXNG"));
  await screen.findByRole("heading", { name: overviewTitle });
  const overview = region(overviewTitle);
  view.route("POST", testPath, Response.json({ partial: true, failed_engines: ["Engine one"] }));
  await waitFor(() =>
    expect(overview.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", false),
  );
  click("Test connection", overview);
  await waitFor(() => {
    expect(overview.getAllByRole("status").map((status) => status.getAttribute("data-state"))).toContainEqual(
      "partial",
    );
  });
  click("Change engines", overview);
  const picker = within(await screen.findByRole("region", { name: engineTitle }));
  expect(picker.getByRole("checkbox", { name: "Engine one" })).toHaveProperty("checked", true);
  expect(picker.getByRole("checkbox", { name: "Engine two" })).toHaveProperty("checked", true);
  expect(view.requests.filter(({ method }) => method !== "GET").map(({ body }) => body)).toEqual([
    { provider: "searxng" },
  ]);
});

test("invalid engines cannot be saved; recovery lists retired choices without enabling them", async () => {
  const view = place({ hash: "#searxng-engines" });
  view.route("GET", enginesPath, Response.json({ available: [null], selected: ["Engine one"] }));
  expect(await alertCode()).toBe("catalog_unavailable");
  const picker = region(engineTitle);
  expect(picker.getByRole("button", { name: "Save" })).toHaveProperty("disabled", true);
  expect(picker.queryByRole("checkbox")).toBeNull();
  view.route("GET", enginesPath, Response.json({ available: ["Engine two"], selected: ["Engine one"] }));
  click("Try again", picker);
  const retired = await picker.findByRole("checkbox", { name: "Engine one" });
  expect(retired).toHaveProperty("checked", true);
  expect(retired).toHaveProperty("disabled", true);
  const current = picker.getByRole("checkbox", { name: "Engine two" });
  expect(current).toHaveProperty("checked", false);
  current.click();
  await view.tagged.updateComplete;
  expect(picker.getByRole("button", { name: "Save" })).toHaveProperty("disabled", false);
  current.click();
  await view.tagged.updateComplete;
  expect(picker.getByRole("button", { name: "Save" })).toHaveProperty("disabled", true);
});

test("a malformed SearXNG check can be retried without discarding its installed state", async () => {
  const view = place();
  await screen.findByRole("group", { name: "SearXNG" });
  click("Manage", row("SearXNG"));
  await screen.findByRole("heading", { name: overviewTitle });
  const overview = region(overviewTitle);
  view.route("POST", testPath, Response.json({ partial: true, failed_engines: false }));
  await waitFor(() =>
    expect(overview.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", false),
  );
  click("Test connection", overview);
  await overview.findByRole("button", { name: "Retry" });
  expect(overview.getByRole("status").getAttribute("data-state")).toBe("unreachable");
  view.route("POST", testPath, empty(429));
  click("Retry", overview);
  expect(await alertCode()).toBe("rate_limited");
  expect(overview.getByRole("status").getAttribute("data-state")).toBe("unchecked");
  view.route("POST", testPath, empty(204));
  click("Test connection", overview);
  await waitFor(() => expect(overview.getByRole("status").getAttribute("data-state")).toBe("ready"));
  expect(screen.queryByRole("alert")).toBeNull();
  expect(view.requests.filter(({ method }) => method === "PUT")).toEqual([]);
});

test.each([
  { id: "serper", name: "Serper" },
  { id: "retired-provider", name: "Saved search provider" },
])("a removed default ($id) stays selected but cannot be chosen or managed", async ({ id, name }) => {
  const view = place();
  view.route("GET", settingsPath, Response.json({ ...discover, default_provider: id }));
  await screen.findByRole("group", { name: "Default for Discover" });
  click("Change", row("Default for Discover"));

  const summary = within(await screen.findByRole("region", { name: summaryTitle }));
  expect(summary.queryByRole("button", { name: `Manage ${name}` })).toBeNull();
  expect(summary.getByRole("button", { name: "Clear default" })).toHaveProperty("disabled", false);
  click("Change default", summary);

  const picker = within(await screen.findByRole("region", { name: pickerTitle }));
  const removed = picker.getByRole("radio", { name });
  expect(removed).toHaveProperty("value", id);
  expect(removed).toHaveProperty("checked", true);
  expect(removed).toHaveProperty("disabled", true);
  const alternative = picker.getByRole("radio", { name: "Brave Search" });
  expect(alternative).toHaveProperty("checked", false);
  expect(alternative).toHaveProperty("disabled", false);
  expect(picker.getByRole("button", { name: "Save" })).toHaveProperty("disabled", true);
});

test("an unavailable hosted default opens its saved connection even when credentials cannot be used", async () => {
  const view = place({ hash: "#discover-default-provider" });
  view.route(
    "GET",
    settingsPath,
    Response.json({ ...discover, default_provider: "brave", credentials_available: false }),
  );

  const summary = within(await screen.findByRole("region", { name: summaryTitle }));
  click("Manage Brave Search", summary);

  const dialog = within(await screen.findByRole("dialog", { name: "Manage Brave Search" }));
  expect(dialog.getByRole("alert").getAttribute("data-error")).toBe("vault_disabled");
  expect(dialog.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", true);
  expect(dialog.getByRole("button", { name: "Edit connection" })).toHaveProperty("disabled", true);
  expect(dialog.getByRole("button", { name: "Remove key" })).toHaveProperty("disabled", false);
});

test("repairing a built-in default's engine selection makes it usable without changing the default", async () => {
  const view = place({ hash: "#discover-default-provider" });
  view.route("GET", settingsPath, Response.json({ ...discover, default_provider: "searxng" }));
  view.route("GET", enginesPath, Response.json({ available: ["Engine two"], selected: ["Engine one"] }));

  const manage = await screen.findByRole("button", { name: "Manage SearXNG" });
  manage.click();
  const overview = within(await screen.findByRole("region", { name: overviewTitle }));
  expect(overview.getByRole("alert").getAttribute("data-error")).toBe("missing_engines");
  click("Change engines", overview);

  const engines = within(await screen.findByRole("region", { name: engineTitle }));
  expect(engines.getByRole("checkbox", { name: "Engine one" })).toHaveProperty("disabled", true);
  engines.getByRole("checkbox", { name: "Engine two" }).click();
  view.route("PUT", enginesPath, () => {
    view.route("GET", enginesPath, Response.json({ available: ["Engine two"], selected: ["Engine two"] }));
    return empty(204);
  });
  await view.tagged.updateComplete;
  click("Save", engines);

  await screen.findByRole("region", { name: overviewTitle });
  click("Back to search providers", region(overviewTitle));
  await screen.findByRole("group", { name: "Default for Discover" });
  click("Change", row("Default for Discover"));
  const picker = within(await screen.findByRole("region", { name: pickerTitle }));
  const builtIn = picker.getByRole("radio", { name: "SearXNG" });
  expect(builtIn).toHaveProperty("checked", true);
  expect(builtIn).toHaveProperty("disabled", false);
  expect(view.requests.filter(({ method }) => method === "PUT")).toEqual([
    { method: "PUT", url: enginesPath, body: { engines: ["Engine two"] } },
  ]);
});

test("a bookmarked default with no usable provider leads back to provider setup", async () => {
  const view = place({ hash: "#discover-default-provider" });
  view.route("GET", settingsPath, Response.json({ ...discover, providers: [searxng, tavily] }));
  const pending = Promise.withResolvers<Response>();
  view.route("GET", enginesPath, () => pending.promise);

  const summary = within(await screen.findByRole("region", { name: summaryTitle }));
  expect(summary.queryByRole("radio")).toBeNull();
  expect(summary.queryByRole("button", { name: "Choose default" })).toBeNull();
  expect(summary.queryByRole("button", { name: "Clear default" })).toBeNull();
  pending.resolve(Response.json({ available: ["Engine one"], selected: [] }));
  await waitFor(() => expect(Boolean(summary.queryByRole("status"))).toBe(false));
  expect(summary.queryByRole("button", { name: "Choose default" })).toBeNull();
  click("Back to Search providers", summary);

  const hosted = within(await screen.findByRole("group", { name: "Tavily" }));
  expect(hosted.getByRole("button", { name: "Add" })).toHaveProperty("disabled", false);
});

test("the default bookmark keeps configured SearXNG eligible during a catalog outage", async () => {
  const view = place({ hash: "#discover-default-provider" });
  view.route("GET", enginesPath, Response.json({ available: null, selected: ["Engine one"] }));
  const picker = within(await screen.findByRole("region", { name: pickerTitle }));
  expect(picker.getByRole("radio", { name: "SearXNG" })).toHaveProperty("disabled", false);
});
