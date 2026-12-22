import { expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";
import { copySourceStatus } from "../result-card";
import { brave, configuredEngines, emptyPage, searchPath, settings, settingsPath, tavily } from "./fixtures";
import { chooseProvider, providerPicker } from "./provider-picker";

function openPage(path = "/projects/") {
  window.history.replaceState(null, "", path);
  const user = userEvent.setup();
  render(<ProjectsApp />);
  return user;
}

test("submits only on request with the selected domains and offers the original source", async () => {
  const url = "https://models.example/cable-guide";
  const api = fakeApi({
    ...configuredEngines,
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${searchPath}`]: {
      body: {
        ...emptyPage,
        results: [{ title: "Cable guide", url, domain: "models.example", snippet: "A printable guide." }],
      },
    },
  });
  const user = openPage();
  const sections = within(screen.getByRole("navigation", { name: "Library" }));
  expect(sections.getByRole("link", { name: "Discover" }).getAttribute("aria-current")).toBe("page");
  const input = await screen.findByRole("searchbox", { name: "Search model sites" });
  await user.type(input, " cable guide ");
  await user.click(screen.getByRole("button", { name: "Printables" }));
  expect(api.sent("POST", searchPath)).toHaveLength(0);

  await user.click(screen.getByRole("button", { name: "Search" }));
  expect(api.sent("POST", searchPath).map((request) => request.body)).toEqual([
    { provider: "searxng", query: "cable guide", domains: ["models.example"] },
  ]);
  expect(await screen.findByRole("heading", { name: "Cable guide" })).toBeTruthy();
  expect(screen.getByText("models.example")).toBeTruthy();
  expect(screen.getByText("A printable guide.")).toBeTruthy();
  const open = screen.getByRole("link", { name: /open on site/i });
  expect(open.getAttribute("href")).toBe(url);
  expect(open.getAttribute("target")).toBe("_blank");
  expect(open.getAttribute("rel")).toContain("noreferrer");
  expect(screen.queryByRole("img")).toBeNull();

  await user.click(screen.getByRole("button", { name: "Copy source link" }));
  expect(await navigator.clipboard.readText()).toBe(url);
  expect(await screen.findByText("Source link copied.")).toBeTruthy();
});

test("a failed copy reports failure instead of claiming the source link was copied", async () => {
  const status = await copySourceStatus(() => Promise.reject(new Error("Write denied")));
  expect(status).toBe("Could not copy the source link.");
});

test("Discover shows available thumbnails and falls back to text if an image fails", async () => {
  const thumbnail = "https://imgs.search.brave.com/cable-guide-preview";
  const source = "https://models.example/cable-guide";
  fakeApi({
    ...configuredEngines,
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${searchPath}`]: {
      body: {
        ...emptyPage,
        results: [
          {
            title: "Cable guide",
            url: source,
            domain: "models.example",
            snippet: null,
            thumbnail_url: thumbnail,
            engine_count: 2,
          },
          { title: "Cable bracket", url: "https://models.example/bracket", domain: "models.example", snippet: null },
        ],
      },
    },
  });
  const user = openPage();
  await user.type(await screen.findByRole("searchbox"), "cable{Enter}");
  const card = within(await screen.findByRole("article", { name: "Cable guide" }));
  expect(card.getByText(/found by 2 engines/i)).toBeTruthy();
  const image = card.getByAltText("");
  expect(image.getAttribute("src")).toBe(thumbnail);
  expect(image.getAttribute("loading")).toBe("lazy");
  expect(image.getAttribute("referrerpolicy")).toBe("no-referrer");
  const textOnly = within(screen.getByRole("article", { name: "Cable bracket" }));
  expect(textOnly.queryByAltText("")).toBeNull();

  fireEvent.error(image);
  expect(card.queryByAltText("")).toBeNull();
  expect(card.getByRole("link", { name: /open on site/i }).getAttribute("href")).toBe(source);
});

test("refuses an empty selection instead of broadening the search", async () => {
  const api = fakeApi({ [`GET ${settingsPath}`]: { body: settings } });
  const user = openPage();
  const input = await screen.findByRole("searchbox");
  await user.type(input, "bracket");
  await user.click(screen.getByRole("button", { name: "Model Club" }));
  await user.click(screen.getByRole("button", { name: "Printables" }));
  expect(screen.getByText(/select at least one community/i)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Search" }));
  await user.click(input);
  await user.keyboard("{Enter}");
  expect(api.sent("POST", searchPath)).toHaveLength(0);
});

test("an empty scoped search can be edited or explicitly retried across all communities", async () => {
  const api = fakeApi({
    ...configuredEngines,
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${searchPath}`]: { body: emptyPage },
  });
  const user = openPage();
  const input = await screen.findByRole("searchbox");
  await user.type(input, "bracket");
  await user.click(screen.getByRole("button", { name: "Model Club" }));
  await user.click(screen.getByRole("button", { name: "Search" }));
  expect(await screen.findByRole("heading", { name: "No results from Printables" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Edit search" }));
  expect(document.activeElement).toBe(input);
  await chooseProvider(user, "Brave Search");
  await user.click(screen.getByRole("button", { name: "Search all model sites" }));
  expect(api.sent("POST", searchPath).map((request) => request.body)).toEqual([
    { provider: "searxng", query: "bracket", domains: ["printables.com"] },
    { provider: "searxng", query: "bracket", domains: ["printables.com", "models.example"] },
  ]);
  expect(await screen.findByRole("heading", { name: "No results found" })).toBeTruthy();
  expect(providerPicker().value).toBe("brave");
  await user.click(screen.getByRole("button", { name: "Search" }));
  expect(await screen.findByText("Brave Search: “bracket”")).toBeTruthy();
});

test("an HTTP search error can retry the same submitted search without losing the input", async () => {
  const api = fakeApi({
    ...configuredEngines,
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${searchPath}`]: { status: 503 },
  });
  const user = openPage();
  const input = await screen.findByRole<HTMLInputElement>("searchbox");
  await user.type(input, "bracket{Enter}");
  expect(await screen.findByRole("heading", { name: "Built-in search isn’t responding" })).toBeTruthy();
  expect(input.value).toBe("bracket");
  await user.click(screen.getByRole("button", { name: "Switch provider" }));
  expect(document.activeElement).toBe(providerPicker());
  await chooseProvider(user, "Brave Search");
  expect(api.sent("POST", searchPath)).toHaveLength(1);
  api.route(`POST ${searchPath}`, { body: emptyPage });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("heading", { name: "No results found" })).toBeTruthy();
  expect(api.sent("POST", searchPath)).toHaveLength(2);
  expect(nth(api.sent("POST", searchPath), 1).body).toEqual({
    provider: "searxng",
    query: "bracket",
    domains: ["printables.com", "models.example"],
  });
});

test("an overlong search scope asks the user to shorten the query or select fewer communities", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${searchPath}`]: { status: 422, body: { code: "scope_too_long" } },
  });
  const user = openPage();
  const input = await screen.findByRole<HTMLInputElement>("searchbox");
  await user.type(input, "bracket{Enter}");
  expect((await screen.findByRole("alert")).textContent).toMatch(/shorten your query or select fewer communities/i);
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  expect(input.value).toBe("bracket");
  await user.click(screen.getByRole("button", { name: "Edit search" }));
  expect(document.activeElement === input).toBe(true);
  await user.click(screen.getByRole("button", { name: "Model Club" }));
  api.route(`POST ${searchPath}`, { body: emptyPage });
  await user.click(screen.getByRole("button", { name: "Search" }));
  expect(await screen.findByRole("heading", { name: "No results from Printables" })).toBeTruthy();
});

test.each([undefined, null, { code: "other_validation_error" }])(
  "uncoded or unrelated 422 replies are not treated as an overlong scope (%p)",
  async (body) => {
    fakeApi({
      [`GET ${settingsPath}`]: { body: { ...settings, providers: [brave, tavily] } },
      [`POST ${searchPath}`]: { status: 422, body },
    });
    const user = openPage();
    await user.type(await screen.findByRole("searchbox"), "bracket{Enter}");
    expect(await screen.findByRole("heading", { name: "Brave Search isn’t responding" })).toBeTruthy();
  },
);

test("setup links to Library settings when no provider is configured", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, providers: [tavily] } },
  });
  openPage();
  const guidance = await screen.findByRole("region", { name: "Discover needs a search provider" });
  expect(within(guidance).getByRole("link").getAttribute("href")).toBe("/settings?category=projects");
  expect(screen.queryByRole("combobox")).toBeNull();
  expect(api.sent("POST", searchPath)).toHaveLength(0);
});

test("a stored key that needs replacement shows setup guidance instead of search", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, providers: [{ ...brave, key_needs_replacement: true }] } },
  });
  openPage();
  const guidance = await screen.findByRole("region", { name: "Discover needs a search provider" });
  expect(within(guidance).getByText(/replace your saved API key/i)).toBeTruthy();
  expect(screen.queryByRole("searchbox")).toBeNull();
});

test("a signed-out Discover settings read returns to Projects after sign-in", async () => {
  const api = fakeApi({ [`GET ${settingsPath}`]: { status: 401 } });
  openPage("/projects/?entry=nav");
  await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2Fprojects%2F%3Fentry%3Dnav"]));
});

test("a signed-out search returns to Discover after signing in", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${searchPath}`]: { status: 401 },
  });
  const user = openPage("/projects/?entry=nav");
  await user.type(await screen.findByRole("searchbox"), "bracket{Enter}");
  await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2Fprojects%2F%3Fentry%3Dnav"]));
});

test("Discover opens without example searches and results cannot open non-web URLs", async () => {
  const api = fakeApi({
    ...configuredEngines,
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${searchPath}`]: {
      body: {
        ...emptyPage,
        results: [
          { title: "Example model", url: "https://models.example/case", domain: "models.example", snippet: null },
          { title: "Invalid model", url: "data:text/plain,result", domain: "models.example", snippet: null },
          {
            title: "Credentialed URL",
            url: "https://user@models.example/case",
            domain: "models.example",
            snippet: null,
          },
          { title: "Malformed URL", url: "/case", domain: "models.example", snippet: null },
        ],
      },
    },
  });
  const user = openPage("/projects/discover");
  const query = await screen.findByRole("searchbox", { name: "Search model sites" });
  expect(screen.queryByRole("heading", { name: "Try a search" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Snap-fit enclosure" })).toBeNull();
  await user.type(query, "globe");
  expect(api.sent("POST", searchPath)).toHaveLength(0);
  await user.keyboard("{Enter}");
  expect(await screen.findByRole("heading", { name: "Example model" })).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "Invalid model" })).toBeNull();
  expect(screen.queryByRole("heading", { name: "Credentialed URL" })).toBeNull();
  expect(screen.queryByRole("heading", { name: "Malformed URL" })).toBeNull();
  expect(nth(api.sent("POST", searchPath), 0).body).toEqual({
    provider: "searxng",
    query: "globe",
    domains: ["printables.com", "models.example"],
  });
});

test("Discover can reload unavailable settings without submitting a search", async () => {
  const api = fakeApi({ [`GET ${settingsPath}`]: { status: 503 } });
  const user = openPage();
  expect(await screen.findByRole("alert")).toBeTruthy();
  api.route(`GET ${settingsPath}`, { body: settings });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("searchbox")).toBeTruthy();
  expect(api.sent("POST", searchPath)).toHaveLength(0);
});
