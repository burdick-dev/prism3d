import { afterEach, expect, test } from "bun:test";
import type { ReadValue } from "@prism3d/shared/runtime";
import {
  decodeProject,
  destinationsResource,
  errorMessage,
  type Library,
  libraryResource,
  type Project,
  projectDownload,
  projectResource,
} from "../library";
import { projectsHref } from "../owner";
import { cleanupProjectsFixture, projectsFixture } from "./fixture";

afterEach(cleanupProjectsFixture);

const project = {
  id: "part 1",
  title: "Mount",
  file_name: "mount.step",
  revision_id: "rev/2",
  location_id: "workshop",
  location_revision: "one",
  location_name: "Workshop Library",
  source_url: null,
  creator: null,
  license: null,
  can_move: true,
};

test("only a whole Project response can replace a detail; download addresses preserve ids", () => {
  expect(decodeProject(project)).toEqual({ ...project, discovery: null });
  expect(decodeProject(null)).toBeUndefined();
  expect(decodeProject({ id: project.id, title: project.title })).toBeUndefined();
  expect(decodeProject({ ...project, creator: false })).toBeUndefined();
  expect(decodeProject({ ...project, kind: "source", details: { has_cover: true } })).toEqual({
    ...project,
    kind: "source",
    details: null,
    details_pending: false,
    discovery: null,
  });
  expect(projectDownload(project, "original")).toBe("library/part%201/revisions/rev%2F2/original");
  expect(projectDownload(project, "rebuilt")).toBe("library/part%201/revisions/rev%2F2/download");
  expect(errorMessage(" Request refused ", "fallback")).toBe("Request refused");
  expect(errorMessage(null, "fallback")).toBe("fallback");
});

test("a project detail uses the owning API and a refusal has no cached project", async () => {
  const api = projectsFixture({ "GET /api/projects/library/part%201": { status: 403 } });
  const failed = Promise.withResolvers<ReadValue<Project>>();
  const reader = api.runtime.watch(projectResource(project.id), (value) => {
    if (value.status === "failed") failed.resolve(value);
  });
  expect(await failed.promise).toMatchObject({ status: "failed", error: { status: 403 }, data: undefined });
  reader.unsubscribe();
  expect(api.requests.map(({ path }) => path)).toEqual(["/api/projects/library/part%201"]);
});

test("the Library read carries the scope returned by the service and uses one copy of the destination path", async () => {
  const api = projectsFixture({
    "GET /api/projects/library": {
      body: { projects: [project], storage_configured: true },
      headers: { "X-Prism3D-Import-Scope": "scope-one" },
    },
    "GET /api/projects/storage/destinations": {
      body: {
        locations: [{ id: "nas", name: "NAS", kind: "filesystem", is_default: false, available: true, private: "/" }],
      },
    },
  });
  const answer = Promise.withResolvers<unknown>();
  const library = api.runtime.watch(libraryResource(), (value) => {
    if (value.status === "ready") answer.resolve(value.data);
  });
  expect(await answer.promise).toEqual({
    projects: [{ ...project, discovery: null }],
    storage_configured: true,
    importScope: "scope-one",
  });
  library.unsubscribe();

  const destinations = Promise.withResolvers<unknown>();
  const reader = api.runtime.watch(destinationsResource(), (value) => {
    if (value.status === "ready") destinations.resolve(value.data);
  });
  expect(await destinations.promise).toEqual([
    { id: "nas", name: "NAS", kind: "filesystem", is_default: false, available: true },
  ]);
  reader.unsubscribe();
  expect(api.requests.map(({ path }) => path)).toEqual(["/api/projects/library", "/api/projects/storage/destinations"]);
});

test("a Guest cannot contact the Library or the exact project endpoint", async () => {
  const api = projectsFixture({}, { session: { epoch: 1, access: { role: "guest" } } });
  const reads = [libraryResource(), projectResource(project.id)];
  for (const resource of reads) {
    const failure = Promise.withResolvers<unknown>();
    const reader = api.runtime.watch<Library | Project>(
      { owner: resource.owner, key: resource.key, read: resource.read },
      (value) => {
        if (value.status === "failed") failure.resolve(value.error);
      },
    );
    expect(await failure.promise).toMatchObject({ status: 401 });
    reader.unsubscribe();
  }
  expect(api.requests).toEqual([]);
});

test("only root-relative Prism3D links receive a validated prefix", () => {
  const prefix = "/api/hassio_ingress/test";
  projectsFixture({}, { ingressPath: prefix });
  expect(projectsHref(document, "/library")).toBe(`${prefix}/library`);
  expect(projectsHref(document, `${prefix}/library`)).toBe(`${prefix}/library`);
  expect(projectsHref(document, "https://models.example/")).toBe("https://models.example/");
  expect(projectsHref(document, "#files")).toBe("#files");
  expect(projectsHref(document, "//models.example/")).toBe("//models.example/");
});
