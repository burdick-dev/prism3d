import { spyOn } from "bun:test";
import { fireEvent, screen } from "@testing-library/dom";
import type { FileRevision, ProjectHistory } from "../../project-files/file-api";
import { projectsFixture, type Sent } from "../../screen/__tests__/fixture";
import type { Project, StorageLocation } from "../../screen/library";
import { importScopeHeader } from "../../screen/upload";

export const library = "/api/projects/library";
export const grouped = `${library}/grouped`;
export const storage = "/api/projects/storage/destinations";
export const inbox = "/api/projects/inbox";
export const savedRevision = `${library}/from-revision`;
export const headers = { [importScopeHeader]: "scope-1" };
export const knownSaveId = "00122334-4556-4768-b98a-9bacbdcedfe0";

/** Fix only the entropy; the real generator must set the version and variant. */
export function withSaveIdEntropy(submit: () => void) {
  const sample = [0x00, 0x12, 0x23, 0x34, 0x45, 0x56, 0xb7, 0x68, 0x79, 0x8a, 0x9b, 0xac, 0xbd, 0xce, 0xdf, 0xe0];
  const random = spyOn(crypto, "getRandomValues").mockImplementationOnce((bytes: unknown) => {
    if (!(bytes instanceof Uint8Array) || bytes.length !== sample.length)
      throw new Error("Expected 16 bytes of entropy");
    bytes.set(sample);
    return bytes;
  });
  try {
    submit();
  } finally {
    random.mockRestore();
  }
}

export const workshop: StorageLocation = {
  id: "workshop",
  name: "Workshop",
  kind: "bundled",
  is_default: true,
  available: true,
};
export const archive: StorageLocation = {
  id: "archive",
  name: "Archive",
  kind: "filesystem",
  is_default: false,
  available: true,
};
export const offline: StorageLocation = {
  id: "offline",
  name: "Offsite",
  kind: "filesystem",
  is_default: false,
  available: false,
};
export const original: FileRevision = {
  id: "first",
  file_name: "clip.3mf",
  origin: "manual_import",
  parent_revision_id: null,
  derivation: null,
  size: 3,
  sha256: "a".repeat(64),
  saved_at: "2026-04-03T13:12:11Z",
  saved_by: "writer",
  attribution: {
    method: "local_upload",
    acquired_at: "2026-04-03T13:12:11Z",
    user: { source_url: "https://makerworld.com/models/23#profileId-220", creator: "Ada" },
    embedded: { profile_title: "Fine PETG", creator: "Bo" },
  },
};
export const alternate: FileRevision = {
  ...original,
  id: "alternate",
  parent_revision_id: "first",
  attribution: {
    method: "local_upload",
    acquired_at: "2026-04-03T13:12:11Z",
    user: { source_url: "https://makerworld.com/models/23#profileId-221" },
    embedded: { profile_title: "PLA" },
  },
};
export const project: Project = {
  id: "bracket",
  title: "Desk bracket",
  revision_id: original.id,
  file_name: original.file_name,
  file_count: 2,
  location_id: archive.id,
  location_revision: "binding",
  location_name: archive.name,
  can_move: true,
  source_url: null,
  creator: null,
  license: null,
  kind: "print",
};
export const history: ProjectHistory = {
  generation: 3,
  models: [{ name: "Bracket", id: "clamp" }],
  files: [
    { id: "plate", model_id: "clamp", file_name: original.file_name, kind: "print", revisions: [original, alternate] },
    {
      id: "part",
      model_id: "clamp",
      file_name: "clip.stl",
      kind: "mesh",
      revisions: [{ ...original, id: "mesh", file_name: "clip.stl", origin: "local_upload" }],
    },
  ],
};
export const files = `${library}/${project.id}/files`;
export const listing = {
  title: "Desk bracket",
  url: "https://makerworld.com/models/23#profileId-220",
  domain: "makerworld.com",
  listing_profile_id: "220",
  snippet: "A bracket for a desk.",
  thumbnail_url: "https://imgs.search.brave.com/image",
};
export const inboxReply = {
  body: { files: [{ name: "inbox.3mf", size: 5, modified_at: 0, version: "version-1" }], truncated: false },
};

const defaults: Parameters<typeof projectsFixture>[0] = {
  [`GET ${library}`]: { body: { storage_configured: true, projects: [project], inboxes: ["Incoming"] }, headers },
  [`GET ${storage}`]: { body: { locations: [workshop, archive, offline] } },
  [`GET ${library}/${project.id}`]: { body: project },
  [`GET ${files}`]: { body: history },
  [`GET ${inbox}`]: inboxReply,
};

export function fixture(overrides: Parameters<typeof projectsFixture>[0] = {}, path = "/library/import") {
  return projectsFixture({ ...defaults, ...overrides }, { path });
}

export function file(name: string, text = "mesh") {
  return new File([text], name);
}

export function choose(name: string, ...files: File[]) {
  fireEvent.change(screen.getByLabelText(name), { target: { files } });
}

export function value(label: string, value: string) {
  fireEvent.input(screen.getByLabelText(label), { target: { value } });
}

export function selectValue(label: string, value: string) {
  fireEvent.change(screen.getByRole("combobox", { name: label }), { target: { value } });
}

export function multipart(request?: Sent) {
  if (!(request?.body instanceof FormData)) throw new Error("Expected a multipart write");
  return request.body;
}

// Test transport parses app output, not production input. This shape lets
// fixture receipts echo the client's generated ID without assuming its value.
export function plan(request?: Sent): {
  import_id: string;
  location_id: string;
  destination: object;
  discovery?: object;
  entries: { id: string; target: object; attribution?: object; inbox?: object; member?: string }[];
} {
  const json = multipart(request).get("plan");
  if (typeof json !== "string") throw new Error("Expected a reviewed selection");
  return JSON.parse(json);
}

export function receiptEntry(id: string) {
  return { id, file_id: "saved-file", revision_id: "saved-revision" };
}
