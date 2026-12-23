import { afterEach, expect, test } from "bun:test";
import { ADD_DESIGN, LIBRARY, navigateProjects, projectId, projectPath, signInHref, WORKSPACE } from "../navigation";
import { RouteMemory, type Visit, visit } from "../route-memory";
import { cleanupProjectsFixture, projectsFixture } from "./fixture";

afterEach(cleanupProjectsFixture);

const page = (path: string, entry: string): Visit => ({ path, entry, arrived: true });

test("each Library visit retains its own filter and trigger across a detail and Back", () => {
  const memory = new RouteMemory();
  const first = page(LIBRARY, "initial");
  const detail = page("/library/bracket", "1");
  const second = page(LIBRARY, "2");
  const clip = page("/library/clip", "3");
  memory.filter = "Desk";
  memory.move(first, detail, 13, { trigger: detail.path, importContext: undefined });
  memory.move(detail, second, 0, { trigger: LIBRARY, importContext: undefined });
  expect(second.point).toEqual({ trigger: detail.path, top: 13, filter: "Desk" });
  memory.filter = "Cable";
  memory.move(second, clip, 7, { trigger: clip.path, importContext: undefined });
  memory.move(clip, second, 0);
  expect(second.point).toEqual({ trigger: clip.path, top: 7, filter: "Cable" });
  memory.move(second, detail, 0);
  memory.move(detail, first, 0);
  expect(first.point).toEqual({ trigger: detail.path, top: 13, filter: "Desk" });
});

test("a cancelled My Designs handoff restores the detail action without overwriting the Library return", () => {
  const memory = new RouteMemory();
  const library = page(LIBRARY, "initial");
  const detail = page("/library/bracket", "1");
  const workspace = page(WORKSPACE, "2");
  memory.filter = "Bracket";
  memory.move(library, detail, 300, { trigger: detail.path, importContext: undefined });
  memory.move(detail, workspace, 100, { trigger: ADD_DESIGN, importContext: undefined });
  memory.move(workspace, detail, 0);
  expect(detail.point).toEqual({ trigger: ADD_DESIGN, top: 100, filter: "Bracket" });
  memory.move(detail, library, 0);
  expect(library.point).toEqual({ trigger: detail.path, top: 300, filter: "Bracket" });
});

test("a scope change clears remembered link, focus and filter; checking the same scope does not", () => {
  const memory = new RouteMemory();
  const workspace = page(WORKSPACE, "one");
  const bookmark = { url: "https://models.example/listing", title: "Personal link" };
  const library = page(LIBRARY, "initial");
  memory.scope(library, "ada");
  memory.filter = "private filter";
  memory.move(library, workspace, 40, { trigger: WORKSPACE, importContext: { bookmark } });
  memory.scope(workspace, "ada");
  expect(workspace.importContext).toEqual({ bookmark });
  memory.scope(workspace, "bob");
  expect(workspace.importContext).toBeUndefined();
  memory.move(workspace, library, 0);
  expect(library.point).toBeUndefined();
  expect(memory.filter).toBe("");
});

test("the bookmark retains the exact legacy query and fragment, and only an opaque id is stored in history", () => {
  const prefix = "/api/hassio_ingress/test";
  projectsFixture({}, { path: "/projects/library/part%201?from=direct#revision-one", ingressPath: prefix });
  expect(projectPath(window.location.pathname)).toBe("/library/part%201");
  expect(projectId(projectPath(window.location.pathname))).toBe("part 1");
  expect(projectId("/library/%xyz")).toBeNull();
  expect(signInHref()).toBe(`${prefix}/login?next=%2Fprojects%2Flibrary%2Fpart%25201%3Ffrom%3Ddirect%23revision-one`);
  navigateProjects(WORKSPACE, true, { bookmark: { url: "https://models.example/", title: "My link" } });
  expect(window.location.pathname).toBe(`${prefix}${WORKSPACE}`);
  expect(Object.keys(window.history.state)).toEqual(["projectEntry"]);
  expect(visit(document, true).entry).toBe(window.history.state.projectEntry);
});
