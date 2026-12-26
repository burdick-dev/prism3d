import { afterEach, expect, test } from "bun:test";
import { BrowserRuntime, type InstalledApp } from "@prism3d/shared/runtime";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { fakeApi, resetFakeApi } from "../../../../../../../shared/web/__tests__/fake-api";
import { convertHelpPage } from "../../../../../../../shared/web/src/help/convert";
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
  const contents = view.getByRole("navigation");
  expect(Array.from(contents.querySelectorAll("summary"), (summary) => summary.textContent)).toEqual([
    "General",
    "Filament",
  ]);
  expect(contents.querySelector("details[open]")).toBeNull();
  expect(Array.from(contents.querySelectorAll("a"), (link) => link.getAttribute("href"))).toEqual([
    "/help/help/start",
    "/help/filament/spools",
    "/help/filament/places",
  ]);
  expect(
    within(view.getByRole("region", { name: "General" }))
      .getByRole("link")
      .getAttribute("href"),
  ).toBe("/help/help/start");
});

test("body search is local, independent of failed groups and opens a result by keyboard", async () => {
  const api = fakeApi({ [generalIndex]: { status: 503 }, [filamentIndex]: { body: [spools, places] } });
  const { view } = await open([general, filament]);
  await view.findByRole("alert");
  const box = view.getByRole("searchbox");
  fireEvent.input(box, { target: { value: " SHELF " } });
  const match = await view.findByRole("link", { name: "Places · Filament" });
  expect(match.getAttribute("href")).toBe("/help/filament/places");
  fireEvent.keyDown(box, { key: "Enter" });
  expect(api.navigations()).toEqual(["/help/filament/places"]);
  api.route(generalIndex, { body: [{ ...start, title: "Shelf" }] });
  fireEvent.click(view.getByRole("button"));
  await view.findByRole("link", { name: "Shelf · General" });
  fireEvent.keyDown(box, { key: "Enter" });
  expect(api.navigations()).toEqual(["/help/filament/places", "/help/help/start"]);
  fireEvent.input(box, { target: { value: "" } });
  await view.findByRole("region", { name: "Filament" });
});

test("an absent app and a missing page share the docs link and installed-only search", async () => {
  window.history.replaceState(null, "", "/help/filament/spools");
  fakeApi({ [generalIndex]: { body: [start] } });
  const { view } = await open([general]);
  await view.findByRole("link", { name: "Start" });
  expect(view.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual([
    "/help/help/start",
    "/help",
    "https://prism3d.app/docs/",
  ]);
  const box = view.getByRole("searchbox", { name: "Search for another page" });
  fireEvent.input(box, { target: { value: "Spools" } });
  await view.findByRole("status");
  expect(view.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual(["/help/help/start"]);
  fireEvent.input(box, { target: { value: "start" } });
  expect((await view.findByRole("link", { name: "Start · General" })).getAttribute("href")).toBe("/help/help/start");
});

const pagePath = "GET /filament/assets/apps/filament/help/filament.spools/index.html";
function fragment(body: string) {
  return { body: new Blob([body], { type: "text/html" }) };
}

test("dense paragraphs and list items keep their words and group only installed destinations", async () => {
  window.history.replaceState(null, "", "/help/filament/spools");
  const publication = convertHelpPage(`---
id: filament.spools
title: Spools
---
Open [Start](help:help.start) or **[Places](help:filament.places)**.

- [Shelf](help:filament.places) and [Setup](help:help.start#setup)
- [Here](help:filament.spools) or [Connect](help:printers.connect)

[One](help:help.start) [Two](help:filament.places)
`);
  if (!publication.ok) throw new Error("Invalid fixture");
  fakeApi({
    [generalIndex]: { body: [start] },
    [filamentIndex]: { body: [spools, places] },
    [pagePath]: fragment(publication.page.html),
  });
  const { view } = await open([filament, general]);
  const article = within(await view.findByRole("article"));
  const groups = article.getAllByRole("group").map((group) => within(group).getAllByRole("link"));
  expect(groups.map((links) => links.map((link) => link.getAttribute("href")))).toEqual([
    ["/help/help/start", "/help/filament/places"],
    ["/help/filament/places", "/help/help/start#setup"],
    ["/help/help/start", "/help/filament/places"],
  ]);
  expect(article.getAllByRole("paragraph")[0]?.textContent).toBe("Open Start or Places.");
  expect(within(article.getByRole("list")).getAllByRole("group")).toHaveLength(1);
  expect(article.getAllByRole("link")).toHaveLength(8);
  const exit = article.getByRole("link", { name: "Connect" });
  expect(exit.getAttribute("rel")).toBe("noopener noreferrer");
  expect(exit.getAttribute("href")).toBe("https://prism3d.app/docs/printers/connect/");
});

test("a bookmark keeps contents and ingress-aware section links without a previous or next footer", async () => {
  document.documentElement.dataset["filamentHost"] = "home-assistant";
  document.documentElement.dataset["ingressPath"] = "/ingress";
  window.history.replaceState(null, "", "/ingress/help/filament/spools#storage");
  const publication = convertHelpPage(`---
id: filament.spools
title: Spools
---
## Storage

### Shelves

1. **Shelf**
2. *Rack*

- Case

| Name | Tag |
| --- | --- |
| Red | A |

\`\`\`sh
echo example
\`\`\`

![Label](label.png "Sticker")

> [!NOTE]
> Example

> [!WARNING]
> Example

[Start](help:help.start#setup) [Connect](help:printers.connect#setup) [Guide](site:guides/start#test)

[Watch](site:films/setup)

[Vendor](https://example.org/guide)
`);
  if (!publication.ok) throw new Error("Invalid fixture");
  fakeApi({
    [generalIndex]: { body: [start] },
    [filamentIndex]: { body: [spools, places] },
    [pagePath]: fragment(publication.page.html),
    "GET /filament/assets/apps/filament/help/filament.spools/label.png": {
      body: new Blob(["fixture"], { type: "image/png" }),
    },
  });
  const { view } = await open([filament, general]);
  const article = within(await view.findByRole("article", { name: "Spools" }));
  expect(article.getAllByRole("heading").map((h) => h.id)).toEqual(["", "storage", "shelves"]);
  expect(article.getAllByRole("listitem")).toHaveLength(3);
  expect(article.getAllByRole("cell")).toHaveLength(2);
  expect(article.getAllByRole("note").map((note) => note.getAttribute("data-callout"))).toEqual(["note", "warning"]);
  expect(article.getByRole("code").textContent).toBe("echo example\n");
  expect(article.getByRole("img").getAttribute("alt")).toBe("Label");
  expect(article.getByRole("figure").childElementCount).toBe(2);
  expect(article.getAllByRole("link").map((link) => [link.getAttribute("href"), link.getAttribute("target")])).toEqual([
    ["/ingress/help/help/start#setup", null],
    ["https://prism3d.app/docs/printers/connect/#setup", "_blank"],
    ["https://prism3d.app/guides/start/#test", "_blank"],
    ["https://prism3d.app/films/setup/", "_blank"],
    ["https://example.org/guide", "_blank"],
  ]);
  expect(view.getAllByRole("navigation")).toHaveLength(1);
  expect(
    view
      .getAllByRole("link")
      .map((link) => link.getAttribute("rel"))
      .filter((rel) => rel === "prev" || rel === "next"),
  ).toEqual([]);
  const contents = within(view.getByRole("navigation", { name: "Help contents" }));
  expect(contents.getByText("Filament").closest("details")?.open).toBe(true);
  expect(contents.getByText("General").closest("details")?.open).toBe(false);
  expect(contents.getByRole("link", { current: "page" }).getAttribute("href")).toBe("/ingress/help/filament/spools");
});

test.each([
  '<a data-external href="javascript:alert(1)">X</a>',
  '<p onclick="alert(1)">X</p>',
  '<p is="my-widget">X</p>',
  '<img src="https://example.org/x.png">',
  '<iframe src="https://example.org/"></iframe>',
  '<a data-help="help.start" data-section="../bad">X</a>',
])("untrusted article content is not placed and retry can recover: %s", async (body) => {
  window.history.replaceState(null, "", "/help/filament/spools");
  const api = fakeApi({ [filamentIndex]: { body: [spools, places] }, [pagePath]: fragment(body) });
  const { view } = await open([{ id: "help", apiBase: "/api/help/" }, filament]);
  await view.findByRole("alert");
  expect(view.queryByRole("article")).toBeNull();
  expect(api.sent("GET", "/x.png")).toEqual([]);
  api.route(pagePath, fragment("<p>Spool.</p>"));
  fireEvent.click(view.getByRole("button"));
  await view.findByRole("article", { name: "Spools" });
  expect(view.queryByRole("alert")).toBeNull();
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
