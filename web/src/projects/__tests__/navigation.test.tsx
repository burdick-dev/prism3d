import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { setReleaseFixture } from "../../__tests__/release-fixture";
import { ProjectsRoute } from "../../lit-slice/projects-route";
import { project } from "./directory-fixtures";
import { settings, settingsPath } from "./fixtures";

const library = "GET /api/projects/library";
const workspace = "/workspace";
const noDesigns = { "GET /api/projects/designs": { body: { scope: "ada", revision: "one", items: [] } } };

function open(path: string, standalone = false) {
  if (standalone) setReleaseFixture(["projects", "settings"]);
  window.history.replaceState(null, "", path);
  const user = userEvent.setup();
  render(<ProjectsRoute standalone={standalone} />);
  return user;
}

test.each(["/library/discover", "/projects", "/projects/", "/projects/discover"])(
  "%s opens Discover in Library",
  async (path) => {
    fakeApi({ [`GET ${settingsPath}`]: { body: settings }, [library]: { body: { projects: [] } } });
    const user = open(path);
    expect(await screen.findByRole("searchbox", { name: "Search model sites" })).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Library", level: 1 })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Library", current: "page" })).toBeTruthy();
    const sections = within(screen.getByRole("navigation", { name: "Library" }));
    expect(sections.getByRole("link", { name: "Discover", current: "page" })).toBeTruthy();
    await user.click(sections.getByRole("link", { name: "Projects" }));
    expect(await screen.findByRole("heading", { name: "No saved projects yet" })).toBeTruthy();
    expect(window.location.pathname).toBe("/library");
  },
);

test.each([
  ["/library?from=menu", library],
  ["/library/import?source=listing", library],
  ["/projects/library/bracket#revision-one", `${library}/bracket`],
])("an expired session on %s offers sign-in with the exact return address", async (path, request) => {
  fakeApi({ [request]: { status: 401 } });
  open(path);
  expect(await screen.findByText(/Library requires sign-in/)).toBeTruthy();
  const link = screen.getByRole("link", { name: "Sign in" });
  expect(link.getAttribute("href")).toBe(`/login?next=${encodeURIComponent(path)}`);
  expect(screen.queryByRole("heading", { name: "No saved projects yet" })).toBeNull();
});

test("Workspace links to saved projects without treating them as personal designs", async () => {
  fakeApi({
    ...noDesigns,
    [library]: { body: { projects: [project, { ...project, id: "other", title: "Other" }] } },
    "GET /api/projects/library/bracket": { body: project },
  });
  const user = open(`${workspace}?from=bookmark`);
  expect(screen.getByRole("heading", { name: "Workspace", level: 1 })).toBeTruthy();
  expect(await screen.findByRole("link", { name: "Workspace", current: "page" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "My Designs", current: "page" })).toBeTruthy();
  expect(screen.queryByText("Production Queue")).toBeNull();
  const saved = within(await screen.findByRole("region", { name: "In your Library" }));
  expect(await saved.findByText("2 projects")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Add a design" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "What would you like to make?" })).toBeTruthy();
  await user.click(saved.getByRole("link", { name: project.title }));
  expect(await screen.findByRole("heading", { name: project.title })).toBeTruthy();
  expect(await screen.findByRole("link", { name: "Library", current: "page" })).toBeTruthy();
  act(() => window.history.back());
  await waitFor(() => expect(window.location.pathname).toBe(workspace));
  expect(window.location.search).toBe("?from=bookmark");
  expect(await screen.findByRole("heading", { name: "Workspace" })).toBeTruthy();
});

test("standalone Projects offers Library, Workspace and Settings without workshop destinations", async () => {
  fakeApi({ ...noDesigns, [library]: { body: { projects: [] } } });
  const user = open(workspace, true);
  const menu = within(await screen.findByRole("navigation", { name: "Main" }));
  expect(menu.getAllByRole("link").map((link) => link.textContent)).toEqual(["Library", "Workspace"]);
  expect(screen.getByRole("link", { name: "Settings" }).getAttribute("href")).toBe("/settings");
  expect(await screen.findByText("0 projects")).toBeTruthy();
  await user.click(screen.getByRole("link", { name: "Browse Library" }));
  expect(await screen.findByRole("heading", { name: "No saved projects yet" })).toBeTruthy();
  expect(await menu.findByRole("link", { name: "Library", current: "page" })).toBeTruthy();
  act(() => window.history.back());
  const browse = await screen.findByRole("link", { name: "Browse Library" });
  expect(document.activeElement).toBe(browse);
});

test("a standalone Settings bookmark mounts the common Settings app inside the Projects frame", async () => {
  open("/settings", true);
  const categories = within(await screen.findByRole("navigation", { name: "Settings categories" }));
  expect(categories.getByRole("link", { name: "General", current: "page" })).toBeTruthy();
  expect(categories.queryByRole("link", { name: "Printers" })).toBeNull();
  expect(categories.queryByRole("link", { name: "Filament" })).toBeNull();
  expect(screen.getByRole("link", { name: "Settings", current: "page" })).toBeTruthy();
  expect(await screen.findByRole("radiogroup", { name: "Theme" })).toBeTruthy();
});

test("a Library failure leaves My Designs accessible and doesn't imply an empty Library", async () => {
  const api = fakeApi({ ...noDesigns, [library]: { status: 503 } });
  const user = open(workspace);
  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(screen.queryByText("0 projects")).toBeNull();
  expect(screen.getByRole("link", { name: "Browse Library" })).toBeTruthy();
  api.route(library, { body: { projects: [project] } });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("1 project")).toBeTruthy();
});

test("Back restores the empty-state Discover link rather than the Discover tab", async () => {
  fakeApi({ [`GET ${settingsPath}`]: { body: settings }, [library]: { body: { projects: [] } } });
  const user = open("/projects/library");
  await user.click(await screen.findByRole("link", { name: "Go to Discover" }));
  await screen.findByRole("searchbox", { name: "Search model sites" });
  act(() => window.history.back());
  const trigger = await screen.findByRole("link", { name: "Go to Discover" });
  expect(document.activeElement === trigger).toBe(true);
});

test("two visits to Library keep their own filters and return links", async () => {
  const second = { ...project, id: "other", title: "Cable clip" };
  fakeApi({
    [library]: { body: { projects: [project, second] } },
    "GET /api/projects/library/bracket": { body: project },
    "GET /api/projects/library/other": { body: second },
  });
  const user = open("/projects/library");
  const search = () => screen.findByRole<HTMLInputElement>("searchbox", { name: "Search projects" });
  await user.type(await search(), "Desk");
  await user.click(screen.getByRole("link", { name: project.title }));
  await user.click(await screen.findByRole("link", { name: "Back to Library" }));
  const field = await search();
  await user.clear(field);
  await user.type(field, "Cable");
  await user.click(screen.getByRole("link", { name: second.title }));
  await screen.findByRole("heading", { name: second.title });
  act(() => window.history.back());
  expect((await search()).value).toBe("Cable");
  act(() => window.history.back());
  await screen.findByRole("heading", { name: project.title });
  act(() => window.history.back());
  expect((await search()).value).toBe("Desk");
  expect(document.activeElement === screen.getByRole("link", { name: project.title })).toBe(true);
});

test("a return to a project after Forward still remembers the originating Library search", async () => {
  fakeApi({
    [library]: { body: { projects: [project] } },
    "GET /api/projects/library/bracket": { body: project },
  });
  const user = open("/projects/library");
  const search = () => screen.findByRole<HTMLInputElement>("searchbox", { name: "Search projects" });
  await user.type(await search(), "Desk");
  await user.click(screen.getByRole("link", { name: project.title }));
  await screen.findByRole("heading", { name: project.title });
  act(() => window.history.back());
  await search();
  act(() => window.history.forward());
  await user.click(await screen.findByRole("link", { name: "Back to Library" }));
  expect((await search()).value).toBe("Desk");
});

test("Workspace waits for a fresh Library before restoring a recent project link", async () => {
  const api = fakeApi({
    ...noDesigns,
    [library]: { body: { projects: [project] } },
    "GET /api/projects/library/bracket": { body: project },
  });
  const user = open(workspace);
  await user.click(await screen.findByRole("link", { name: project.title }));
  await screen.findByRole("heading", { name: project.title });
  const response = Promise.withResolvers<{ body: { projects: (typeof project)[] } }>();
  const started = Promise.withResolvers<void>();
  api.route(library, () => {
    started.resolve();
    return response.promise;
  });
  act(() => window.history.back());
  await screen.findByRole("region", { name: "In your Library" });
  await started.promise;
  expect(screen.queryByRole("link", { name: project.title })).toBeNull();
  response.resolve({ body: { projects: [project] } });
  const restored = await screen.findByRole("link", { name: project.title });
  expect(document.activeElement === restored).toBe(true);
});

test("Back focuses My Designs if the linked project is no longer available", async () => {
  const api = fakeApi({
    ...noDesigns,
    [library]: { body: { projects: [project] } },
    "GET /api/projects/library/bracket": { status: 404 },
  });
  const user = open(workspace);
  await user.click(await screen.findByRole("link", { name: project.title }));
  await screen.findByRole("heading", { name: "Project not found" });
  api.route(library, { body: { projects: [] } });
  act(() => window.history.back());
  await screen.findByText("0 projects");
  expect(screen.queryByRole("link", { name: project.title })).toBeNull();
  expect(document.activeElement === screen.getByRole("link", { name: "My Designs" })).toBe(true);
});
