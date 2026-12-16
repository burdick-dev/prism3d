import { expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { ProjectsApp } from "../app";
import { searchPath, settings, settingsPath } from "./fixtures";

function openPage(path = "/projects/") {
  window.history.replaceState(null, "", path);
  const user = userEvent.setup();
  render(<ProjectsApp />);
  return user;
}

test("submits only on request with the selected domains and offers the original source", async () => {
  const url = "https://models.example/cable-guide";
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${searchPath}`]: {
      body: {
        results: [{ title: "Cable guide", url, domain: "models.example", snippet: "A printable guide." }],
      },
    },
  });
  const user = openPage();
  const sections = within(screen.getByRole("navigation", { name: "Projects" }));
  expect(sections.getByRole("link", { name: "Discover" }).getAttribute("aria-current")).toBe("page");
  const input = await screen.findByRole("searchbox", { name: "Search model sites" });
  await user.type(input, " cable guide ");
  await user.click(screen.getByRole("button", { name: "Printables" }));
  expect(api.sent("POST", searchPath)).toHaveLength(0);

  await user.click(screen.getByRole("button", { name: "Search" }));
  expect(api.sent("POST", searchPath).map((request) => request.body)).toEqual([
    { query: "cable guide", domains: ["models.example"] },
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
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${searchPath}`]: { body: { results: [] } },
  });
  const user = openPage();
  const input = await screen.findByRole("searchbox");
  await user.type(input, "bracket");
  await user.click(screen.getByRole("button", { name: "Model Club" }));
  await user.click(screen.getByRole("button", { name: "Search" }));
  expect(await screen.findByRole("heading", { name: "No results from Printables" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Edit search" }));
  expect(document.activeElement).toBe(input);
  await user.click(screen.getByRole("button", { name: "Search all model sites" }));
  expect(api.sent("POST", searchPath).map((request) => request.body)).toEqual([
    { query: "bracket", domains: ["printables.com"] },
    { query: "bracket", domains: ["printables.com", "models.example"] },
  ]);
  expect(await screen.findByRole("heading", { name: "No results found" })).toBeTruthy();
});

test("an HTTP search error can retry the same submitted search without losing the input", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${searchPath}`]: { status: 503 },
  });
  const user = openPage();
  const input = await screen.findByRole<HTMLInputElement>("searchbox");
  await user.type(input, "bracket{Enter}");
  expect(await screen.findByRole("heading", { name: "Web search is unavailable" })).toBeTruthy();
  expect(input.value).toBe("bracket");
  expect(screen.getByRole("link", { name: "Go to Library" }).getAttribute("href")).toBe("/projects/library");
  api.route(`POST ${searchPath}`, { body: { results: [] } });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("heading", { name: "No results found" })).toBeTruthy();
  expect(api.sent("POST", searchPath)).toHaveLength(2);
  expect(api.sent("POST", searchPath)[1].body).toEqual({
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
  api.route(`POST ${searchPath}`, { body: { results: [] } });
  await user.click(screen.getByRole("button", { name: "Search" }));
  expect(await screen.findByRole("heading", { name: "No results from Printables" })).toBeTruthy();
});

test.each([undefined, null, { code: "other_validation_error" }])(
  "uncoded or unrelated 422 replies are not treated as an overlong scope (%p)",
  async (body) => {
    fakeApi({
      [`GET ${settingsPath}`]: { body: settings },
      [`POST ${searchPath}`]: { status: 422, body },
    });
    const user = openPage();
    await user.type(await screen.findByRole("searchbox"), "bracket{Enter}");
    expect(await screen.findByRole("heading", { name: "Web search is unavailable" })).toBeTruthy();
  },
);

test("setup guidance is plain text when no provider is configured", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, provider: null, has_api_key: false } },
  });
  openPage();
  const guidance = await screen.findByRole("region", { name: "Set up Discover" });
  expect(within(guidance).getByText(/settings → projects → discover/i)).toBeTruthy();
  expect(within(guidance).queryByRole("link")).toBeNull();
  expect(screen.queryByRole("combobox")).toBeNull();
  expect(api.sent("POST", searchPath)).toHaveLength(0);
});

test("a stored key that needs replacement shows setup guidance instead of search", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, key_needs_replacement: true } },
  });
  openPage();
  const guidance = await screen.findByRole("region", { name: "Set up Discover" });
  expect(within(guidance).getByText(/replace your saved API key/i)).toBeTruthy();
  expect(within(guidance).getByText(/settings → projects → discover/i)).toBeTruthy();
  expect(within(guidance).queryByRole("link")).toBeNull();
  expect(screen.queryByRole("searchbox")).toBeNull();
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

test("the Library chip is a placeholder and makes no Discover requests", () => {
  const api = fakeApi();
  openPage("/projects/library");
  const sections = within(screen.getByRole("navigation", { name: "Projects" }));
  expect(sections.getByRole("link", { name: "Library" }).getAttribute("aria-current")).toBe("page");
  expect(sections.getByRole("link", { name: "Discover" }).getAttribute("href")).toBe("/projects/");
  expect(screen.getByRole("heading", { name: /library is not available/i })).toBeTruthy();
  expect(api.sent("GET", settingsPath)).toHaveLength(0);
});

test("examples fill the search without sending it, and results cannot open non-web URLs", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${searchPath}`]: {
      body: {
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
  await user.click(await screen.findByRole("button", { name: "Snap-fit enclosure" }));
  expect(api.sent("POST", searchPath)).toHaveLength(0);
  await user.keyboard("{Enter}");
  expect(await screen.findByRole("heading", { name: "Example model" })).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "Invalid model" })).toBeNull();
  expect(screen.queryByRole("heading", { name: "Credentialed URL" })).toBeNull();
  expect(screen.queryByRole("heading", { name: "Malformed URL" })).toBeNull();
  expect(api.sent("POST", searchPath)[0].body).toEqual({
    query: "Snap-fit enclosure",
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
