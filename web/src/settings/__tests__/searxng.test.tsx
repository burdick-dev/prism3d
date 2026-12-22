import { expect, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { enginesPath, settings, settingsPath, testPath } from "../../projects/__tests__/fixtures";
import { Settings } from "../settings";

const example = "One engine";
const other = "Another engine";
const available = [example, other];
const get = `GET ${enginesPath}`;
const put = `PUT ${enginesPath}`;
const manageName = "Built-in search (SearXNG)";
const pickerName = "Choose search engines";
const catalog = { body: { available, selected: [] } };

function region(name: string) {
  return within(screen.getByRole("region", { name }));
}

async function manage(user: ReturnType<typeof userEvent.setup>) {
  const row = within(await screen.findByRole("group", { name: "SearXNG" }));
  await user.click(row.getByRole("button", { name: "Manage" }));
  return region(manageName);
}

test("the engine catalog is read when Library is visible, not on General settings", async () => {
  const api = fakeApi({ [`GET ${settingsPath}`]: { body: settings }, [get]: catalog });
  window.history.replaceState(null, "", "/settings");
  const user = userEvent.setup();
  await act(async () => render(<Settings />));
  expect(api.sent("GET", enginesPath)).toEqual([]);

  await user.click(screen.getByRole("link", { name: "Library" }));
  const overview = await manage(user);
  expect(await overview.findByText("None selected")).toBeTruthy();
  expect(api.sent("GET", enginesPath)).toHaveLength(1);
});

test("the Settings link opens the picker, keeps Save off while loading, and preserves the draft across categories", async () => {
  const pending = Promise.withResolvers<typeof catalog>();
  fakeApi({ [`GET ${settingsPath}`]: { body: settings }, [get]: () => pending.promise });
  window.history.replaceState(null, "", "/settings?category=projects#searxng-engines");
  const user = userEvent.setup();
  render(<Settings />);
  const picker = within(await screen.findByRole("region", { name: pickerName }));
  expect(picker.getByText("Loading SearXNG engines…")).toBeTruthy();
  expect(picker.getByRole("button", { name: "Save" })).toHaveProperty("disabled", true);
  pending.resolve(catalog);
  await user.click(await picker.findByRole("checkbox", { name: example }));
  await user.click(screen.getByRole("link", { name: "General" }));
  expect(screen.queryByRole("region", { name: pickerName })).toBeNull();
  await user.click(screen.getByRole("link", { name: "Library" }));
  expect(region(pickerName).getByRole("checkbox", { name: example })).toHaveProperty("checked", true);
});

test("a catalog 404 removes the built-in controls, without changing hosted search", async () => {
  fakeApi({ [`GET ${settingsPath}`]: { body: settings }, [get]: { status: 404 } });
  window.history.replaceState(null, "", "/settings?category=projects");
  render(<Settings />);
  expect(await screen.findByText("Not installed on this server")).toBeTruthy();
  const row = within(screen.getByRole("group", { name: "SearXNG" }));
  expect(row.queryByRole("button", { name: "Manage" })).toBeNull();
  const hosted = within(screen.getByRole("group", { name: "Brave Search" }));
  expect(hosted.getByRole("button", { name: "Manage" })).toBeTruthy();
});

test("engine edits can be cancelled or retried; only a successful save replaces the saved selection", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [get]: catalog,
    [put]: { status: 422, body: { error: "provider details" } },
  });
  window.history.replaceState(null, "", "/settings?category=projects");
  const user = userEvent.setup();
  render(<Settings />);
  const overview = await manage(user);
  await user.click(overview.getByRole("button", { name: "Choose engines" }));
  let picker = region(pickerName);
  expect(picker.getByRole("button", { name: "Save" })).toHaveProperty("disabled", true);
  await user.click(picker.getByRole("checkbox", { name: example }));
  await user.click(picker.getByRole("button", { name: "Cancel" }));
  expect(region(manageName).getByText("None selected")).toBeTruthy();
  expect(api.sent("PUT", enginesPath)).toEqual([]);
  expect(document.activeElement).toBe(region(manageName).getByRole("heading"));

  await user.click(region(manageName).getByRole("button", { name: "Choose engines" }));
  picker = region(pickerName);
  expect(document.activeElement).toBe(picker.getByRole("heading"));
  expect(picker.getByRole("checkbox", { name: example })).toHaveProperty("checked", false);
  await user.click(picker.getByRole("checkbox", { name: other }));
  await user.click(picker.getByRole("button", { name: "Save" }));
  expect((await picker.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect(picker.getByRole("checkbox", { name: other })).toHaveProperty("checked", true);
  api.route(put, { status: 204 });
  await user.click(picker.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("SearXNG engines saved.")).toBeTruthy();
  expect(region(manageName).getByText(other)).toBeTruthy();
  expect(api.sent("PUT", enginesPath).map(({ body }) => body)).toEqual([{ engines: [other] }, { engines: [other] }]);
  expect(api.sent("PUT", settingsPath)).toEqual([]);
  await user.click(region(manageName).getByRole("button", { name: "Back to search providers" }));
  const row = within(screen.getByRole("group", { name: "SearXNG" }));
  expect(row.getByText(`Built in · No key · Engines: ${other}`)).toBeTruthy();
  expect(document.activeElement).toBe(row.getByRole("button", { name: "Manage" }));
});

test("an unsafe catalog retains saved engines and a recovered catalog marks missing engines for removal", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [get]: { body: { available: null, selected: [example, "Retired engine"] } },
    [put]: { status: 204 },
  });
  window.history.replaceState(null, "", "/settings?category=projects");
  const user = userEvent.setup();
  render(<Settings />);
  const overview = await manage(user);
  expect((await overview.findByRole("alert")).getAttribute("data-error")).toBe("catalog_unavailable");
  expect(overview.getByText(`${example}, Retired engine`)).toBeTruthy();
  api.route(get, { body: { available, selected: [example, "Retired engine"] } });
  await user.click(overview.getByRole("button", { name: "Try again" }));
  expect(await overview.findByText(/no longer available: Retired engine/i)).toBeTruthy();
  expect(overview.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", true);
  await user.click(overview.getByRole("button", { name: "Change engines" }));
  const picker = region(pickerName);
  const removed = picker.getByRole("checkbox", { name: "Retired engine" });
  expect(removed).toHaveProperty("checked", true);
  expect(removed).toHaveProperty("disabled", true);
  expect(picker.getByText("Removed when you save")).toBeTruthy();
  await user.click(picker.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("SearXNG engines saved.")).toBeTruthy();
  expect(region(manageName).queryByText(/Retired engine/)).toBeNull();
  expect(nth(api.sent("PUT", enginesPath), 0).body).toEqual({ engines: [example] });
});

test("reloading a changed engine catalog after a failed save retains only draft choices still offered", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [get]: catalog,
    [put]: { status: 422 },
  });
  window.history.replaceState(null, "", "/settings?category=projects");
  const user = userEvent.setup();
  render(<Settings />);
  const overview = await manage(user);
  await user.click(overview.getByRole("button", { name: "Choose engines" }));
  const picker = region(pickerName);
  await user.click(picker.getByRole("checkbox", { name: example }));
  await user.click(picker.getByRole("checkbox", { name: other }));
  await user.click(picker.getByRole("button", { name: "Save" }));
  await picker.findByRole("alert");
  api.route(get, { body: { available: [other], selected: [] } });
  await user.click(picker.getByRole("button", { name: "Reload engine list" }));
  await picker.findByText(/1 selected/);
  expect(picker.queryByRole("checkbox", { name: example })).toBeNull();
  expect(picker.getByRole("checkbox", { name: other })).toHaveProperty("checked", true);
  api.route(put, { status: 204 });
  await user.click(picker.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("SearXNG engines saved.")).toBeTruthy();
  expect(region(manageName).getByText(other)).toBeTruthy();
});

test("the built-in test uses only saved engines and names failures without changing the selection", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [get]: { body: { available, selected: available } },
    [`POST ${testPath}`]: { body: { partial: true, failed_engines: [other] } },
  });
  window.history.replaceState(null, "", "/settings?category=projects");
  const user = userEvent.setup();
  render(<Settings />);
  const overview = await manage(user);
  await user.click(overview.getByRole("button", { name: "Test connection" }));
  expect(await overview.findByText("Partly available")).toBeTruthy();
  expect(overview.getByText(`Did not answer: ${other}. Your saved selection hasn’t changed.`)).toBeTruthy();
  expect(overview.getByText(available.join(", "))).toBeTruthy();
  expect(nth(api.sent("POST", testPath), 0).body).toEqual({ provider: "searxng" });
  expect(api.sent("PUT", enginesPath)).toEqual([]);
});
