import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import {
  brave,
  enginesPath,
  searchPath,
  searxng,
  settings,
  settingsPath,
  tavily,
  testPath,
} from "../../../projects/__tests__/fixtures";
import type { DiscoverSettings } from "../../../projects/data/api";
import { Settings } from "../../settings";

const get = `GET ${settingsPath}`;
const put = `PUT ${settingsPath}`;
const engineGet = `GET ${enginesPath}`;
const category = "/settings?category=projects";
const link = `${category}#discover-default-provider`;
const pickerName = "Choose a default search provider";
const summaryName = "Default search provider";
const selected = ["DuckDuckGo", "Startpage"];
const catalog = { body: { available: selected, selected } };

function show(snapshot: DiscoverSettings, path = category) {
  window.history.replaceState(null, "", path);
  const api = fakeApi({ [get]: { body: snapshot }, [engineGet]: catalog });
  const user = userEvent.setup();
  render(<Settings />);
  return { api, user };
}

const picker = () => within(screen.getByRole("region", { name: pickerName }));
const summary = () => within(screen.getByRole("region", { name: summaryName }));
const row = () => within(screen.getByRole("group", { name: "Default for Discover" }));
const change = () => row().getByRole("button", { name: "Change" });

test("saves a usable default and clears it without running a search, a check, or a credential update", async () => {
  const { api, user } = show({ ...settings, default_provider: "searxng" });
  const pending = Promise.withResolvers<{ status: number }>();
  api.route(put, () => pending.promise);
  await screen.findByText("SearXNG · Discover opens with it");
  await user.click(change());

  expect(document.activeElement).toBe(picker().getByRole("heading"));
  const radios = picker().getAllByRole("radio") as HTMLInputElement[];
  expect(radios.map((radio) => radio.value)).toEqual(["", "searxng", "brave", "tavily"]);
  const builtIn = picker().getByRole("radio", { name: "SearXNG", description: /DuckDuckGo, Startpage · Current/ });
  expect(builtIn).toHaveProperty("checked", true);
  expect(picker().getByRole("radio", { name: "Tavily", description: /Not added/ })).toHaveProperty("disabled", true);
  expect(picker().getByRole("button", { name: "Save" })).toHaveProperty("disabled", true);
  await user.click(picker().getByRole("radio", { name: "Brave Search" }));
  await user.click(picker().getByRole("button", { name: "Save" }));
  expect(picker().getByRole("button", { name: "Saving…" })).toHaveProperty("disabled", true);
  expect(picker().getByRole("button", { name: "Cancel" })).toHaveProperty("disabled", true);
  api.route(get, { body: { ...settings, default_provider: "brave" } });
  pending.resolve({ status: 204 });

  await screen.findByText(
    "Saved. Your next Discover visit opens with Brave Search. Nothing was searched, and results already on screen stay as they are.",
  );
  expect(document.activeElement).toBe(summary().getByRole("heading"));
  api.route(put, () => {
    api.route(get, { body: { ...settings, default_provider: null } });
    return { status: 204 };
  });
  await user.click(summary().getByRole("button", { name: "Clear default" }));
  await summary().findByText("Discover opens with the first provider you can use, which is SearXNG right now.");
  await user.click(summary().getByRole("button", { name: "Back to Search providers" }));
  expect(row().getByText("None · Opens with the first provider you can use")).toBeTruthy();
  expect(document.activeElement).toBe(change());
  expect(api.sent("PUT", settingsPath).map(({ body }) => body)).toEqual([
    { action: "set_default_provider", default_provider: "brave" },
    { action: "set_default_provider", default_provider: null },
  ]);
  expect(api.sent("POST", searchPath)).toEqual([]);
  expect(api.sent("POST", testPath)).toEqual([]);
});

test("keeps the draft across categories and a rejected save, and restores opener focus on cancel", async () => {
  const { api, user } = show({ ...settings, default_provider: "brave" }, link);
  api.route(put, { status: 422 });
  await screen.findByRole("heading", { name: summaryName });
  expect(document.activeElement).toBe(summary().getByRole("heading"));
  await user.click(summary().getByRole("button", { name: "Change default" }));

  await user.tab();
  expect(document.activeElement).toBe(picker().getByRole("radio", { name: "Brave Search" }));
  await user.click(picker().getByRole("radio", { name: "No default" }));
  await user.click(screen.getByRole("link", { name: "General" }));
  expect(screen.queryByRole("region", { name: pickerName })).toBeNull();
  await user.click(screen.getByRole("link", { name: "Library" }));
  expect(picker().getByRole("radio", { name: "No default" })).toHaveProperty("checked", true);

  await user.click(picker().getByRole("button", { name: "Save" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("default_rejected");
  expect(picker().getByRole("radio", { name: "No default" })).toHaveProperty("checked", true);
  await user.click(picker().getByRole("button", { name: "Cancel" }));
  expect(row().getByText("Brave Search · Discover opens with it")).toBeTruthy();
  expect(document.activeElement).toBe(change());
  await user.click(change());
  expect(picker().getByRole("radio", { name: "Brave Search" })).toHaveProperty("checked", true);

  api.route(put, { status: 204 });
  api.route(get, { body: { ...settings, default_provider: null } });
  await user.click(picker().getByRole("radio", { name: "No default" }));
  await user.click(picker().getByRole("button", { name: "Save" }));
  expect(await screen.findByText(/Discover opens with the first provider you can use, which is SearXNG/)).toBeTruthy();
  await user.click(summary().getByRole("button", { name: "Choose default" }));
  expect(picker().getByRole("radio", { name: "No default" })).toHaveProperty("checked", true);
});

test("an unavailable saved provider stays named and Manage opens the existing connection screen", async () => {
  const { user } = show({
    ...settings,
    default_provider: "brave",
    providers: [searxng, { ...brave, key_refused: true }],
  });
  await screen.findByText("Brave Search · Unavailable · Discover does not switch for you");
  await user.click(change());
  expect(summary().getByText("Unavailable")).toBeTruthy();
  expect(summary().getByText("Brave Search")).toBeTruthy();
  await user.click(summary().getByRole("button", { name: "Change default" }));
  const refused = picker().getByRole("radio", { name: "Brave Search", description: /Replace it in Search providers/ });
  expect(refused).toHaveProperty("disabled", true);
  expect(refused).toHaveProperty("checked", true);
  await user.click(picker().getByRole("button", { name: "Cancel" }));
  await user.click(change());
  await user.click(summary().getByRole("button", { name: "Manage Brave Search" }));
  expect(await screen.findByRole("dialog", { name: /Brave Search/ })).toBeTruthy();
});

test("deep linking with no usable provider leads back to provider setup", async () => {
  const { api, user } = show({ ...settings, providers: [searxng, tavily] }, link);
  const pending = Promise.withResolvers<{ body: { available: string[]; selected: string[] } }>();
  api.route(engineGet, () => pending.promise);
  await screen.findByText("Loading search engines…");
  pending.resolve({ body: { available: selected, selected: [] } });
  expect(await screen.findByText("No provider you can use")).toBeTruthy();
  expect(summary().queryByRole("button", { name: "Choose default" })).toBeNull();
  await user.click(summary().getByRole("button", { name: "Back to Search providers" }));
  expect(within(screen.getByRole("group", { name: "SearXNG" })).getByRole("button", { name: "Manage" })).toBeTruthy();
  expect(within(screen.getByRole("group", { name: "Tavily" })).getByRole("button", { name: "Add" })).toBeTruthy();
});

test("deep linking while SearXNG is temporarily down still offers its configured engines", async () => {
  const { api } = show(settings, link);
  api.route(engineGet, { body: { available: null, selected } });
  await screen.findByRole("heading", { name: pickerName });
  expect(picker().getByRole("radio", { name: "SearXNG", description: /DuckDuckGo, Startpage/ })).toHaveProperty(
    "disabled",
    false,
  );
});

test("a removed provider keeps its saved name, with Change and Clear but no nonexistent Manage action", async () => {
  const { user } = show({ ...settings, default_provider: "brave", providers: [searxng, tavily] }, link);
  await screen.findByRole("heading", { name: summaryName });
  expect(summary().getByText("Brave Search")).toBeTruthy();
  expect(summary().queryByRole("button", { name: "Manage Brave Search" })).toBeNull();
  expect(summary().getByRole("button", { name: "Clear default" })).toBeTruthy();
  await user.click(summary().getByRole("button", { name: "Change default" }));
  expect(picker().getByRole("radio", { name: "Brave Search", description: /No longer available/ })).toHaveProperty(
    "disabled",
    true,
  );
});
