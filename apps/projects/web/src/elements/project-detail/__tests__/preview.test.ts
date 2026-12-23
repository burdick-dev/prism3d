import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { traceRevision } from "../../../project-files/trace";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import { detail, fixture, history, mesh, part, project, sliced } from "./fixture";

afterEach(cleanupProjectsFixture);

test("an on-demand preview renders exact machine instructions as inert text", async () => {
  const bytes = "; some actual instructions\nG28\n<script>unexpected markup</script>";
  const path = `${detail}/revisions/slice/original`;
  const { ui, sent } = fixture({
    routes: {
      [`GET ${path}`]: { body: new Blob([bytes]), headers: { "Content-Type": "application/octet-stream" } },
    },
  });
  const button = await ui.findByRole("button", { name: "Preview job.gcode, revision 1" });
  expect(sent("GET", path)).toHaveLength(0);
  fireEvent.click(button);
  const preview = within(await ui.findByRole("dialog", { name: "Preview job.gcode, revision 1" }));
  const text = await preview.findByRole<HTMLTextAreaElement>("textbox", { name: "Revision text" });
  expect(text.readOnly).toBe(true);
  expect(text.value).toBe(bytes);
  expect(preview.getByRole("link", { name: "Download original" }).getAttribute("href")).toBe(path);
});

test("trace follows the recorded input and reveals that exact revision instead of its newer sibling", async () => {
  const { ui, root } = fixture({ record: { ...project, can_move: false } });
  fireEvent.click(await ui.findByRole("button", { name: "Trace job.gcode, revision 1" }));
  const trace = within(await ui.findByRole("dialog", { name: "Revision lineage" }));
  fireEvent.click(trace.getByRole("button", { name: "Follow Clamp · wide.obj, revision 2" }));
  await root.updateComplete;
  fireEvent.click(trace.getByRole("button", { name: "Open in history" }));
  const row = await ui.findByRole("group", { name: "wide.obj, revision 2" });
  // Happy DOM dispatches the real location hash change asynchronously.
  await root.updateComplete;
  expect(document.location.hash).toBe("#revision-wide");
  expect(ui.queryByRole("dialog", { name: "Revision lineage" })).toBeNull();
  expect(within(row).getByRole("link", { name: "Download wide.obj, revision 2" }).getAttribute("href")).toBe(
    `${detail}/revisions/wide/original`,
  );
});

test("trace keeps an unavailable dependency in the graph and does not invent a latest replacement", () => {
  const revised = {
    ...history,
    files: history.files.map((file) =>
      file.id === "job"
        ? {
            ...file,
            revisions: [{ ...sliced, derivation: { revision_ids: ["missing", mesh.id], tool: null, settings: null } }],
          }
        : file,
    ),
  };
  const trace = traceRevision(revised, sliced.id);
  expect(trace?.inputs.map(({ id, distance, unavailable, usedIn }) => ({ id, distance, unavailable, usedIn }))).toEqual(
    [
      { id: "missing", distance: 1, unavailable: true, usedIn: ["Project files · job.gcode, revision 1"] },
      { id: "clip", distance: 1, unavailable: undefined, usedIn: ["Project files · job.gcode, revision 1"] },
    ],
  );
  expect(traceRevision(revised, "missing")).toBeUndefined();
});

test("a failed preview continues to offer the exact download, and closing aborts a pending read", async () => {
  const path = `${detail}/revisions/slice/original`;
  const { ui, route } = fixture({
    routes: { [`GET ${path}`]: { body: new Blob(["not an attachment"]), headers: { "Content-Type": "text/html" } } },
  });
  const trigger = await ui.findByRole("button", { name: "Preview job.gcode, revision 1" });
  fireEvent.click(trigger);
  const dialog = within(await ui.findByRole("dialog", { name: "Preview job.gcode, revision 1" }));
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("invalid");
  expect(dialog.getByRole("link", { name: "Download original" }).getAttribute("href")).toBe(path);
  fireEvent.click(dialog.getByRole("button", { name: "Close" }));
  await waitFor(() => expect(document.activeElement).toBe(trigger));
  const pendingPath = `${detail}/revisions/clip/original`;
  const running = Promise.withResolvers<AbortSignal | null | undefined>();
  const reply = Promise.withResolvers<{ body: Blob }>();
  route(`GET ${pendingPath}`, (_, init) => {
    running.resolve(init.signal);
    return reply.promise;
  });
  fireEvent.click(await ui.findByRole("button", { name: "Preview clip.obj, revision 1" }));
  const meshDialog = within(await ui.findByRole("dialog", { name: "Preview clip.obj, revision 1" }));
  const signal = await running.promise;
  expect(signal?.aborted).toBe(false);
  fireEvent.click(meshDialog.getByRole("button", { name: "Close" }));
  await waitFor(() => expect(signal?.aborted).toBe(true));
  reply.resolve({ body: new Blob(["ignored"]) });
  expect(ui.queryByRole("dialog")).toBeNull();
});

test("a mesh preview exposes rotation controls; unrelated keys do not consume keyboard navigation", async () => {
  const path = `${detail}/revisions/clip/original`;
  const blob = new Blob(["v 0 0 0\nv 0 1 0\nv 1 0 0\nf 1 2 3"]);
  const { ui, root } = fixture({
    files: { ...history, files: [{ ...part, revisions: [{ ...mesh, size: blob.size }] }] },
    routes: { [`GET ${path}`]: { body: blob, headers: { "Content-Type": "application/octet-stream" } } },
  });
  fireEvent.click(await ui.findByRole("button", { name: "Preview clip.obj, revision 1" }));
  const preview = within(await ui.findByRole("dialog", { name: "Preview clip.obj, revision 1" }));
  const canvas = await preview.findByRole("img", { name: "3D preview of clip.obj" });
  expect(canvas.getAttribute("tabindex")).toBe("0");
  expect(fireEvent.keyDown(canvas, { key: "Tab" })).toBe(true);
  expect(fireEvent.keyDown(canvas, { key: "ArrowLeft" })).toBe(false);
  await root.updateComplete;
  await preview.findByText("Turn 15° · Tilt 30°");
  fireEvent.click(preview.getByRole("button", { name: "Reset view" }));
  await preview.findByText("Turn 30° · Tilt 30°");
  fireEvent.pointerDown(canvas, { pointerId: 3, button: 0, clientX: 10, clientY: 10 });
  fireEvent.pointerMove(canvas, { pointerId: 4, clientX: 100, clientY: 100 });
  await root.updateComplete;
  await preview.findByText("Turn 30° · Tilt 30°");
  fireEvent.pointerMove(canvas, { pointerId: 3, clientX: 26, clientY: 22 });
  await preview.findByText("Turn 38° · Tilt 24°");
  fireEvent.pointerCancel(canvas, { pointerId: 3 });
  fireEvent.pointerMove(canvas, { pointerId: 3, clientX: 40, clientY: 40 });
  await root.updateComplete;
  await preview.findByText("Turn 38° · Tilt 24°");
  expect((await preview.findByRole("alert")).getAttribute("data-error")).toBe("draw_failed");
});

test("a rejected PNG decode leaves no image and keeps the selected revision's original download", async () => {
  const png = Uint8Array.from(
    atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII="),
    (char) => char.charCodeAt(0),
  );
  const path = `${detail}/revisions/clip/original`;
  const { ui } = fixture({
    files: {
      ...history,
      files: [
        {
          ...part,
          file_name: "plan.png",
          revisions: [{ ...mesh, file_name: "plan.png", size: png.byteLength }],
        },
      ],
    },
    routes: { [`GET ${path}`]: { body: new Blob([png]), headers: { "Content-Type": "application/octet-stream" } } },
  });
  fireEvent.click(await ui.findByRole("button", { name: "Preview plan.png, revision 1" }));
  const view = within(await ui.findByRole("dialog", { name: "Preview plan.png, revision 1" }));
  const image = await view.findByRole("img", { name: "plan.png" });
  expect(new URL(image.getAttribute("src") ?? "").protocol).toBe("blob:");
  fireEvent.error(image);
  expect((await view.findByRole("alert")).getAttribute("data-error")).toBe("decode_failed");
  expect(view.queryByRole("img", { name: "plan.png" })).toBeNull();
  expect(view.getByRole("link", { name: "Download original" }).getAttribute("href")).toBe(path);
});
