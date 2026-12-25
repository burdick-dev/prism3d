import { afterEach, expect, test } from "bun:test";
import { BrowserRuntime, type InstalledApp } from "@prism3d/shared/runtime";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { fakeApi, resetFakeApi } from "../../../../../../../shared/web/__tests__/fake-api";
import { element } from "../page";

customElements.define("help-page", element);

afterEach(resetFakeApi);

const general = {
  id: "help",
  apiBase: "/api/help/",
  help: { label: "General", index: "/assets/apps/help/help/index.json", ids: ["help.start"] },
};
const filament = {
  id: "filament",
  apiBase: "/api/filament/",
  help: {
    label: "Filament",
    index: "/filament/assets/apps/filament/help/index.json",
    ids: ["filament.spools", "filament.places"],
  },
};
const start = { id: "help.start", title: "Start", text: "Getting started." };
const spools = { id: "filament.spools", title: "Spools", text: "A spool." };
const places = { id: "filament.places", title: "Places", text: "A shelf." };
const generalIndex = `GET ${general.help.index}`;
const filamentIndex = `GET ${filament.help.index}`;

async function open(installed: readonly InstalledApp[]) {
  const home = new element();
  const runtime = new BrowserRuntime({ installed });
  runtime.setSession({ epoch: 0, access: { role: "guest" } });
  home.runtime = runtime;
  document.body.append(home);
  await home.updateComplete;
  return { home, view: within(home), runtime };
}

test("an empty Help home explains the absence of pages without reporting an error", async () => {
  const { view } = await open([{ id: "help", apiBase: "/api/help/" }]);
  expect(view.getByRole("heading", { level: 1 }).textContent?.trim().length).toBeGreaterThan(0);
  expect(view.getByRole("status").textContent?.trim().length).toBeGreaterThan(0);
  expect(view.queryByRole("alert")).toBeNull();
  expect(view.queryByRole("link")).toBeNull();
});

test("General appears first and page titles follow the manifest, not alphabetical order", async () => {
  fakeApi({ [generalIndex]: { body: [start] }, [filamentIndex]: { body: [spools, places] } });
  const { view } = await open([filament, general, { id: "settings", apiBase: "/api/settings/" }]);
  await waitFor(() => expect(view.getAllByRole("listitem")).toHaveLength(3));
  expect(view.getAllByRole("heading", { level: 2 }).map((item) => item.textContent)).toEqual(["General", "Filament"]);
  expect(view.getAllByRole("listitem").map((item) => item.textContent)).toEqual(["Start", "Spools", "Places"]);
  expect(view.queryByRole("link")).toBeNull();
});

test("a failed group retries independently without replacing a loaded group", async () => {
  const api = fakeApi({ [generalIndex]: { body: [start] }, [filamentIndex]: { status: 503 } });
  const { view } = await open([general, filament]);
  const retry = await view.findByRole("button", { name: "Try again" });
  const ready = view.getByRole("listitem");
  expect(ready.textContent).toBe("Start");
  expect(view.getAllByRole("alert")).toHaveLength(1);
  api.route(filamentIndex, { body: [spools, places] });
  fireEvent.click(retry);
  await waitFor(() => expect(view.getAllByRole("listitem")).toHaveLength(3));
  expect(view.getAllByRole("listitem")[0]).toBe(ready);
  expect(view.queryByRole("alert")).toBeNull();
  expect(api.sent("GET", general.help.index)).toHaveLength(1);
});

test.each([
  { body: {} },
  { body: [places] },
  { body: [places, spools] },
  { body: [null, places] },
  { body: [{ ...spools, title: " " }, places] },
  { body: [spools, { ...places, text: 2 }] },
])("an invalid index cannot publish partial or out-of-order results: %j", async (reply) => {
  fakeApi({ [filamentIndex]: reply });
  const { view } = await open([{ id: "help", apiBase: "/api/help/" }, filament]);
  await view.findByRole("alert");
  expect(view.queryByRole("listitem")).toBeNull();
  expect(view.getByRole("button").hasAttribute("disabled")).toBe(false);
});

test("an external index is refused without contacting it", async () => {
  const api = fakeApi();
  const { view } = await open([{ ...general, help: { ...general.help, index: "https://example.org/not-local" } }]);
  await view.findByRole("alert");
  expect(api.sent("GET", "/not-local")).toEqual([]);
});

test("a change of session discards the previous index before showing the new one", async () => {
  const api = fakeApi({ [generalIndex]: { body: [start] } });
  const { view, runtime } = await open([general]);
  await view.findByRole("listitem");
  runtime.setSession(null);
  await waitFor(() => expect(view.queryByRole("listitem")).toBeNull());
  api.route(generalIndex, { body: [{ ...start, title: "Updated" }] });
  runtime.setSession({ epoch: 1, access: { role: "guest" } });
  expect((await view.findByRole("listitem")).textContent).toBe("Updated");
});

test("a slow group does not block its peers, and disconnect cancels the outstanding read", async () => {
  let pending: AbortSignal | null | undefined;
  fakeApi({
    [generalIndex]: { body: [start] },
    [filamentIndex]: (_, init) => {
      pending = init?.signal;
      return new Promise(() => {});
    },
  });
  const { view, home } = await open([general, filament]);
  await view.findByRole("listitem");
  expect(view.getByRole("status").getAttribute("aria-busy")).toBe("true");
  expect(pending?.aborted).toBe(false);
  home.remove();
  expect(pending?.aborted).toBe(true);
});
