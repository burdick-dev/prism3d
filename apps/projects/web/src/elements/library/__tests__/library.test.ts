import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { cleanupProjectsFixture, projectsFixture } from "../../../screen/__tests__/fixture";
import { element } from "../library";

afterEach(cleanupProjectsFixture);

const path = "/api/projects/library";
const bracket = {
  id: "proj-1",
  title: "Desk bracket",
  source_url: "https://models.example/listings/printable-42",
  creator: "Ada Workshop",
  license: "CC BY-SA",
  file_name: "desk-bracket.3mf",
  revision_id: "rev-1",
  location_id: "workshop",
  location_revision: "r1",
  location_name: "Workshop Library",
  can_move: false,
};
const clip = { ...bracket, id: "proj-2", title: "Cable clip", creator: null, license: null, source_url: null };
const list = (...projects: object[]) => ({ body: { storage_configured: true, projects } });

test("empty Library offers the existing import and does not read destinations or search settings", async () => {
  const api = projectsFixture({ [`GET ${path}`]: list() });
  api.mount("projects-library", element);
  await screen.findByRole("heading", { name: "No saved projects yet" });
  expect(screen.getByRole("link", { name: "Add to Library" }).getAttribute("href")).toBe("/library/import");
  expect(api.requests.map(({ path }) => path)).toEqual([path]);
});

test("saved metadata remains visible when storage is not configured", async () => {
  const api = projectsFixture({ [`GET ${path}`]: { body: { storage_configured: false, projects: [bracket] } } });
  api.mount("projects-library", element);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("no_storage_location");
  expect(screen.getByRole("link", { name: "Set up Library" }).getAttribute("href")).toBe(
    "https://github.com/burdick-dev/prism3d/blob/main/docs/guides/projects-library.md",
  );
  expect(screen.getByRole("link", { name: bracket.title }).getAttribute("href")).toBe("/library/proj-1");
  expect(screen.queryByRole("link", { name: "Add to Library" })).toBeNull();
  expect(screen.queryByRole("img")).toBeNull();
});

test("Library does not place revision-policy controls or request Settings resources", async () => {
  const api = projectsFixture({ [`GET ${path}`]: list({ ...bracket, can_move: true }) });
  api.mount("projects-library", element);
  await screen.findByRole("link", { name: bracket.title });
  expect(screen.queryByRole("button", { name: "Revision policies" })).toBeNull();
  expect(api.requests.map(({ path }) => path)).toEqual([path]);
});

test("a failed Library read can recover and isn't mistaken for an empty Library", async () => {
  const api = projectsFixture({ [`GET ${path}`]: { status: 503 } });
  api.mount("projects-library", element);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  expect(screen.queryByRole("heading", { name: "No saved projects yet" })).toBeNull();
  api.route(`GET ${path}`, list(bracket));
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect((await screen.findByRole("link", { name: bracket.title })).getAttribute("href")).toBe("/library/proj-1");
});

test("a failed refresh retains the saved rows but a profile refusal hides them", async () => {
  const api = projectsFixture({ [`GET ${path}`]: list(bracket) });
  const view = api.mount("projects-library", element);
  await screen.findByRole("link", { name: bracket.title });
  api.route(`GET ${path}`, { status: 503 });
  view.remove();
  api.mount("projects-library", element);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("refresh_failed");
  expect(screen.getByRole("link", { name: bracket.title }).getAttribute("href")).toBe("/library/proj-1");
  api.route(`GET ${path}`, { status: 401 });
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect((await screen.findByRole("link", { name: "Sign in" })).getAttribute("href")).toBe("/login?next=%2Flibrary");
  expect(screen.queryByRole("link", { name: bracket.title })).toBeNull();
});

test("Library searches title, creator, license and source, and clearing returns focus to the filter", async () => {
  const api = projectsFixture({ [`GET ${path}`]: list(bracket, clip) });
  api.mount("projects-library", element);
  const input = await screen.findByRole("searchbox", { name: "Search projects" });
  for (const value of ["DESK", "ada workshop", "cc by-sa", "printable-42"]) {
    fireEvent.input(input, { target: { value } });
    await waitFor(() => expect(screen.queryByRole("link", { name: clip.title })).toBeNull());
    expect(screen.getByRole("link", { name: bracket.title }).getAttribute("href")).toBe("/library/proj-1");
  }
  fireEvent.input(input, { target: { value: "no such project" } });
  await screen.findByRole("heading", { name: "No matching projects" });
  fireEvent.click(screen.getByRole("button", { name: "Clear search" }));
  expect((await screen.findByRole("link", { name: clip.title })).getAttribute("href")).toBe("/library/proj-2");
  expect(document.activeElement).toBe(input);
});

test("cover fallback is trusted and uses the runtime's prefixed API for the saved cover", async () => {
  const prefix = "/api/hassio_ingress/fixture";
  const saved = {
    ...bracket,
    details: { has_cover: true },
    discovery: {
      thumbnail_url: "https://imgs.search.brave.com/cover",
    },
  };
  const api = projectsFixture({ [`GET ${prefix}${path}`]: list(saved) }, { ingressPath: prefix });
  api.mount("projects-library", element);
  const image = await screen.findByRole("img", { name: `Cover for ${bracket.title}` });
  expect(image.getAttribute("src")).toBe(`${prefix}${path}/proj-1/cover`);
  expect(image.getAttribute("referrerpolicy")).toBe("no-referrer");
  fireEvent.error(image);
  await waitFor(() => expect(image.getAttribute("src")).toBe(saved.discovery.thumbnail_url));
  fireEvent.error(image);
  await waitFor(() => expect(screen.queryByRole("img")).toBeNull());
});

test("a missing owner and a signed-out profile make no request", async () => {
  const absent = projectsFixture({}, { installed: false });
  const first = absent.mount("projects-library", element);
  await screen.findByRole("alert");
  expect(absent.requests).toEqual([]);
  first.remove();
  const anonymous = projectsFixture({}, { session: null });
  anonymous.mount("projects-library", element);
  await screen.findByRole("link", { name: "Sign in" });
  expect(anonymous.requests).toEqual([]);
});
