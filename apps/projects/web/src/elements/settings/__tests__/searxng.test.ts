import { afterEach, expect, test } from "bun:test";
import { screen, waitFor, within } from "@testing-library/dom";
import { openSetupGuide } from "../../../__tests__/setup-guide";
import { DiscoverError, saveEngines } from "../../../settings/discover/api";
import {
  alertCode,
  cleanup,
  click,
  discover,
  empty,
  enginesPath,
  place,
  row,
  searxng,
  settingsPath,
  testPath,
} from "./fixture";

afterEach(cleanup);

const overviewName = "Built-in search (SearXNG)";
const pickerName = "Choose search engines";

test.each(["not declared", "catalog 404"] as const)(
  "absent built-in search (%s) leaves hosted search usable",
  async (reason) => {
    const view = place();
    if (reason === "not declared") {
      view.route(
        "GET",
        settingsPath,
        Response.json({
          ...discover,
          providers: discover.providers.filter(({ id }) => id !== searxng.id),
        }),
      );
    } else {
      view.route("GET", enginesPath, empty(404));
    }

    const guide = await screen.findByRole("button", { name: "Setup guide" });
    const builtIn = row("SearXNG");
    expect(builtIn.getAllByRole("button")).toEqual([guide]);
    expect(openSetupGuide(view.tagged, guide)).toEqual(["projects.model-communities#enable-search-as-an-operator"]);
    expect(row("Brave Search").getByRole("button", { name: "Manage" })).toHaveProperty("disabled", false);
    expect(row("Tavily").getByRole("button", { name: "Add" })).toHaveProperty("disabled", false);
    if (reason === "not declared") expect(view.requests.some(({ url }) => url === enginesPath)).toBe(false);
  },
);

test("an unsafe catalog preserves saved engines, then removes only the retired engine on a valid save", async () => {
  const view = place();
  view.route("GET", enginesPath, Response.json({ available: null, selected: ["Engine one", "Retired engine"] }));
  click("Manage", within(await screen.findByRole("group", { name: "SearXNG" })));
  const overview = within(await screen.findByRole("region", { name: overviewName }));
  expect(await alertCode()).toBe("catalog_unavailable");
  expect(overview.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", true);
  expect(overview.queryByRole("button", { name: "Change engines" })).toBeNull();

  view.route(
    "GET",
    enginesPath,
    Response.json({
      available: ["Engine one", "Engine two"],
      selected: ["Engine one", "Retired engine"],
    }),
  );
  click("Try again", overview);
  const change = await overview.findByRole("button", { name: "Change engines" });
  expect(overview.getByRole("alert").dataset["error"]).toBe("missing_engines");
  expect(overview.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", true);
  change.click();
  const picker = within(await screen.findByRole("region", { name: pickerName }));
  expect(document.activeElement).toBe(picker.getByRole("heading"));
  expect(picker.getByRole("checkbox", { name: "Engine one" })).toHaveProperty("checked", true);
  expect(picker.getByRole("checkbox", { name: "Retired engine", checked: true })).toHaveProperty("disabled", true);

  view.route("PUT", enginesPath, () => {
    view.route(
      "GET",
      enginesPath,
      Response.json({ available: ["Engine one", "Engine two"], selected: ["Engine one"] }),
    );
    return empty(204);
  });
  click("Save", picker);
  const saved = within(await screen.findByRole("region", { name: overviewName }));
  expect(saved.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", false);
  expect(saved.queryByRole("alert")).toBeNull();
  click("Back to search providers", saved);
  await view.tagged.updateComplete;
  const opener = row("SearXNG").getByRole("button", { name: "Manage" });
  expect(document.activeElement).toBe(opener);
  expect(view.requests.filter(({ method }) => method !== "GET")).toEqual([
    { method: "PUT", url: enginesPath, body: { engines: ["Engine one"] } },
  ]);
});

test("built-in checks and community editing remain usable when the hosted vault is unavailable", async () => {
  const view = place();
  view.route("GET", settingsPath, Response.json({ ...discover, credentials_available: false }));
  view.route("POST", testPath, empty(204));
  click("Manage", within(await screen.findByRole("group", { name: "SearXNG" })));
  const overview = within(await screen.findByRole("region", { name: overviewName }));
  await waitFor(() =>
    expect(overview.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", false),
  );
  click("Test connection", overview);
  await waitFor(() => expect(overview.getByRole("status").dataset["state"]).toBe("ready"));
  expect(screen.getByRole("button", { name: "Remove Model Club" })).toHaveProperty("disabled", false);
  expect(view.requests.filter(({ method }) => method !== "GET")).toEqual([
    { method: "POST", url: testPath, body: { provider: "searxng" } },
  ]);
});

test("the engine adapter can clear the saved list even though the Settings picker requires a selection", async () => {
  const view = place({ visible: false });
  view.route("PUT", enginesPath, empty(204));
  view.route("GET", enginesPath, Response.json({ available: ["Engine one"], selected: [] }));
  expect(await view.runtime.mutate(saveEngines, [])).toEqual({
    state: "fresh",
    data: { available: ["Engine one"], selected: [] },
  });
  expect(view.requests.filter(({ method }) => method !== "GET")).toEqual([
    { method: "PUT", url: enginesPath, body: { engines: [] } },
  ]);
  view.route("PUT", enginesPath, empty(422));
  const refusal: unknown = await view.runtime.mutate(saveEngines, ["Engine one"]).catch((error: unknown) => error);
  expect(refusal).toBeInstanceOf(DiscoverError);
  expect(refusal).toMatchObject({ status: 422 });
});
