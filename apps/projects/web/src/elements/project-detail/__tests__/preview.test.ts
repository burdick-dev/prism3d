import { afterEach, expect, test } from "bun:test";
import { fireEvent, within } from "@testing-library/dom";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import { detail, fixture, project } from "./fixture";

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
