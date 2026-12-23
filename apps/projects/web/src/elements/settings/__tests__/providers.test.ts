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
  settingsPath,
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
  const pending = Promise.withResolvers<Response>();
  view.route("PUT", settingsPath, () => pending.promise);
  picker.getByRole("radio", { name: "Brave Search" }).click();
  await view.tagged.updateComplete;
  click("Save", picker);
  expect(await picker.findByRole("button", { name: "Saving…" })).toHaveProperty("disabled", true);
  view.route("GET", settingsPath, Response.json({ ...discover, default_provider: "brave" }));
  pending.resolve(empty(204));
  await screen.findByRole("heading", { name: summaryTitle });
  const summary = region(summaryTitle);
  expect((await summary.findByRole("status")).getAttribute("data-state")).toBe("default-saved");
  view.route("PUT", settingsPath, () => {
    view.route("GET", settingsPath, Response.json(discover));
    return empty(204);
  });
  click("Clear default", summary);
  await waitFor(() => expect(Boolean(summary.queryByRole("button", { name: "Clear default" }))).toBe(false));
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
  ).toContain("engines-saved");
  expect(view.requests.filter(({ method }) => method === "PUT").at(-1)?.body).toEqual({ engines: ["Engine two"] });
});

test("a partial built-in check tests the saved selection without saving or sending a hosted key", async () => {
  const view = place();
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
    expect(overview.getAllByRole("status").map((status) => status.getAttribute("data-state"))).toContain("partial");
  });
  expect(view.requests.filter(({ method }) => method !== "GET").map(({ body }) => body)).toEqual([
    { provider: "searxng" },
  ]);
});
