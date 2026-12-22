import { expect, test } from "bun:test";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import type { FileRevision } from "../data/file-api";
import { FileDialogs } from "../library/file-dialogs";
import { PreviewAction } from "../preview/preview-action";
import { workshop } from "./fixtures";

const project = {
  id: "clip",
  title: "Cable clip",
  source_url: "https://example.com/clip",
  creator: null,
  license: null,
  file_name: "clip.3mf",
  revision_id: "import",
  location_id: workshop.id,
  location_name: workshop.name,
  location_revision: "1",
  can_move: false,
};
const path = "/api/projects/library/clip/revisions/edit%202";
const original = `${path}/original`;

function show(name: string, changes: Partial<FileRevision> = {}, canMove = false) {
  const revision = {
    id: "edit 2",
    origin: "parent",
    saved_by: "ada",
    saved_at: "2026-04-03T13:12:11Z",
    file_name: name,
    size: null,
    sha256: null,
    parent_revision_id: "first",
    derivation: null,
    ...changes,
  } as FileRevision;
  const user = userEvent.setup();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <FileDialogs>
        <PreviewAction project={{ ...project, can_move: canMove }} revision={revision} number={2} />
      </FileDialogs>
    </QueryClientProvider>,
  );
  const label = `Preview ${name}, revision 2`;
  const trigger = () => screen.getByRole("button", { name: label });
  async function open() {
    await user.click(trigger());
    return within(await screen.findByRole("dialog", { name: label }));
  }
  return { user, trigger, open };
}

// fakeApi serializes every successful body as JSON. These routes serve attachment bytes instead.
function attachment(route: string, reply: (options: RequestInit) => Response | Promise<Response>) {
  globalThis.fetch = (async (input: RequestInfo | URL, options: RequestInit = {}) => {
    if (input !== route || (options.method ?? "GET") !== "GET") return new Response(null, { status: 404 });
    return reply(options);
  }) as typeof fetch;
}

function bytes(body: BodyInit) {
  return new Response(body, { headers: { "Content-Type": "application/octet-stream" } });
}

test.each(["part.SVG", "notes.md", "slice.gcode"])("readers get %s on demand as inert text only", async (name) => {
  const text = '<svg><image href="https://example.com/a"/><script>start()</script></svg>\nG28';
  const requests: RequestInit[] = [];
  attachment(original, (options) => {
    requests.push(options);
    return bytes(text);
  });
  const { open, user, trigger } = show(name, { size: text.length });
  expect(requests).toHaveLength(0);
  const dialog = await open();
  expect((await dialog.findByRole("region", { name: "Text preview" })).textContent).toBe(text);
  expect(dialog.queryByRole("img")).toBeNull();
  expect(requests.map((request) => request.redirect)).toEqual(["error"]);
  await user.click(dialog.getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(trigger());
});

test.each(["design.pdf", "clip.html", "script.js", "spacer.STEP", "clip.fcstd", "unknown", "map.bgcode"])(
  "%s does not offer a preview or fetch bytes",
  (name) => {
    const api = fakeApi();
    show(name);
    expect(screen.queryByRole("button", { name: /Preview/ })).toBeNull();
    expect(screen.getByText("Preview not supported")).toBeTruthy();
    expect(api.sent("GET", original)).toHaveLength(0);
  },
);

test.each([
  ["big.txt", 524289, "too_large"],
  ["large.stl", 8388609, "too_large"],
] as const)("%s stays downloadable without a preview request", async (name, size, problem) => {
  const api = fakeApi();
  const dialog = await show(name, { size }, true).open();
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe(problem);
  expect(dialog.getByRole("link", { name: "Download original" }).getAttribute("href")).toBe(original);
  expect(api.sent("GET", original)).toHaveLength(0);
});

test.each([
  [404, "not_available"],
  [422, "unpreviewable"],
  [503, "unavailable"],
] as const)("a %d mesh response leaves the legacy rebuild available", async (status, reason) => {
  const mesh = "/api/projects/library/clip/revisions/import/mesh";
  const api = fakeApi({ [`GET ${mesh}`]: { status } });
  const dialog = await show("clip.3mf", { id: "import", origin: "manual_import" }).open();
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe(reason);
  expect(dialog.getByRole("link", { name: "Download 3MF" }).getAttribute("href")).toBe(
    "/api/projects/library/clip/revisions/import/download",
  );
  expect(api.sent("GET", mesh)).toHaveLength(1);
});

test("closing aborts an in-flight request and a late response cannot replace the next preview", async () => {
  const pending = Promise.withResolvers<Response>();
  let signal: AbortSignal | null | undefined;
  attachment(original, (options) => {
    signal = options.signal;
    return pending.promise;
  });
  const { open, user } = show("notes.txt");
  const first = await open();
  await first.findByRole("status");
  await waitFor(() => expect(signal).toBeDefined());
  await user.click(first.getByRole("button", { name: "Close" }));
  expect(signal?.aborted).toBe(true);
  attachment(original, () => bytes("current"));
  const second = await open();
  await second.findByText("current");
  pending.resolve(bytes("stale"));
  await pending.promise;
  expect(second.getByRole("region", { name: "Text preview" }).textContent).toBe("current");
});

test("image preview uses local raster bytes and shows an error if the browser cannot decode them", async () => {
  const webp = Uint8Array.from(atob("UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA=="), (c) => c.charCodeAt(0));
  attachment(original, () => bytes(webp));
  const dialog = await show("clip.webp").open();
  const image = await dialog.findByRole("img", { name: "clip.webp" });
  expect(new URL(image.getAttribute("src") ?? "").protocol).toBe("blob:");
  fireEvent.error(image);
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("decode_failed");
  expect(dialog.queryByRole("img")).toBeNull();
});

test("the 3MF viewer reads only the selected mesh and rotates by key and button before resetting", async () => {
  const triangle = new Float32Array([0, 0, 0, 10, 0, 0, 0, 10, 0]);
  attachment(`${path}/mesh`, () => bytes(triangle));
  const { open, user } = show("plate.3mf", { size: 30_000_000 });
  const dialog = await open();
  const model = await dialog.findByRole("img", { name: "3D preview of plate.3mf" });
  expect(dialog.getByText("1 triangle")).toBeTruthy();
  const angles = dialog.getByText(/Turn .*°.*Tilt .*°/);
  const start = angles.textContent;
  await user.click(dialog.getByRole("button", { name: "Rotate left" }));
  expect(angles.textContent).not.toBe(start);
  fireEvent.keyDown(model, { key: "ArrowRight" });
  expect(angles.textContent).toBe(start);
  await user.click(dialog.getByRole("button", { name: "Rotate up" }));
  expect(angles.textContent).not.toBe(start);
  await user.click(dialog.getByRole("button", { name: "Reset view" }));
  expect(angles.textContent).toBe(start);
});

test("dragging a local OBJ rotates the view without reading materials", async () => {
  const requests: string[] = [];
  const obj = "mtllib https://example.com/asset.mtl\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4";
  globalThis.fetch = (async (input: RequestInfo | URL) => {
    requests.push(String(input));
    return bytes(obj);
  }) as typeof fetch;
  const dialog = await show("clip.obj").open();
  const model = await dialog.findByRole("img", { name: "3D preview of clip.obj" });
  expect(dialog.getByText("2 triangles")).toBeTruthy();
  const angles = dialog.getByText(/Turn .*°.*Tilt .*°/);
  const start = angles.textContent;
  fireEvent.pointerDown(model, { pointerId: 1, clientX: 10, clientY: 10 });
  fireEvent.pointerMove(model, { pointerId: 1, clientX: 50, clientY: 20 });
  expect(angles.textContent).not.toBe(start);
  fireEvent.pointerUp(model, { pointerId: 1 });
  const end = angles.textContent;
  fireEvent.pointerMove(model, { pointerId: 1, clientX: 100, clientY: 30 });
  expect(angles.textContent).toBe(end);
  expect(requests).toEqual([original]);
});

test("a broken mesh shows an error and not a partial model", async () => {
  attachment(original, () => bytes("solid bad\nfacet normal 1 0 0"));
  const dialog = await show("broken.stl").open();
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("invalid");
  expect(dialog.queryByRole("img")).toBeNull();
  expect(dialog.getByRole("link", { name: "Download original" })).toBeTruthy();
});
