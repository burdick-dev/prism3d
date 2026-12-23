import { expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import type { Render } from "../library";
import { library, path, renderRequest, status, vase, visit } from "./fixture";

const render: Render = { id: "cut", state: "running", progress: 64, error: null };

test("render a trimmed selection with music and cancel the background work from the gallery", async () => {
  const view = visit([vase]);
  const { screen } = view;
  await view.click("Edit");
  await view.slide("Start", 2);
  await view.slide("End", 16);
  const preview = screen.getByLabelText<HTMLVideoElement>(vase.name);
  await preview.play();
  expect(preview.currentTime).toBe(2);
  preview.currentTime = 16;
  fireEvent.timeUpdate(preview);
  expect(preview.paused).toBe(true);
  await view.select("Video speed", "2");
  expect(screen.getByRole("status").getAttribute("data-duration")).toBe("7");
  const track = new File(["music"], "track.mp3", { type: "audio/mpeg" });
  await view.upload(track);
  await view.slide("Volume", 35);
  await view.click("Render copy");
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("render_failed");
  view.route("POST", "/vase/render", () => status(202));
  view.route("GET", "", () => library([{ ...vase, render }]));
  await view.click("Render copy");
  await screen.findByRole("heading", { name: "Rendering a copy" });
  await waitFor(() => expect(screen.getByRole("progressbar").getAttribute("value")).toBe("64"));
  const request = renderRequest(view);
  expect(request.headers.get("X-Prism3D-Timelapse")).toBe("1");
  expect(request.headers.get("X-Prism3D-Timelapse-Revision")).toBe(vase.revision);
  expect(Object.fromEntries(request.body)).toEqual({
    start: "2",
    end: "16",
    speed: "2",
    volume: "35",
    replace: "false",
    music: track,
  });
  await view.click("Gallery");
  expect(screen.getByRole("progressbar").getAttribute("value")).toBe("64");
  await view.click("Cancel render");
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("cancel_failed");
  view.route("POST", "/vase/cancel", () => status(204));
  view.route("GET", "", () => library([vase]));
  await view.click("Cancel render");
  await screen.findByRole("button", { name: "Edit" });
  expect(screen.queryByRole("progressbar")).toBeNull();
  expect(view.sent("POST", "/vase/cancel").at(-1)?.body).toEqual({ render_id: "cut" });
});

test("a four-frame recording keeps its exact endpoint and a fast copy stays in the gallery", async () => {
  const duration = 4 / 24;
  const view = visit([{ ...vase, duration }]);
  await view.click("Edit");
  expect(view.screen.getByRole("status").getAttribute("data-duration")).toBe(String(duration));
  view.route("POST", "/vase/render", () => status(202));
  view.route("GET", "", () =>
    library([
      { ...vase, duration },
      { ...vase, id: "copy", name: "New copy", kind: "edited" },
    ]),
  );
  await view.click("Render copy");
  await view.screen.findByRole("article", { name: "New copy" });
  const { body } = renderRequest(view);
  expect(body.get("start")).toBe("0");
  expect(body.get("end")).toBe(String(duration));
});

test("an unknown duration waits for finite media metadata before allowing a render", async () => {
  const view = visit([{ ...vase, duration: null }]);
  await view.click("Edit");
  const submit = view.screen.getByRole<HTMLButtonElement>("button", { name: "Render copy" });
  expect(submit.disabled).toBe(true);
  expect(view.screen.getByRole("status").getAttribute("data-result")).toBe("waiting_for_metadata");
  const video = view.screen.getByLabelText<HTMLVideoElement>(vase.name);
  Object.defineProperty(video, "duration", { value: 12 });
  fireEvent.loadedMetadata(video);
  await view.element.updateComplete;
  expect(submit.disabled).toBe(false);
  expect(view.screen.getByRole<HTMLInputElement>("slider", { name: "End" }).value).toBe("12");
});

test("replacing the original needs confirmation each time and can be cancelled while queued", async () => {
  const view = visit([vase]);
  const { screen } = view;
  await view.click("Edit");
  await view.select("Save as", "replace");
  await view.click("Replace original");
  await view.click("Cancel", within(screen.getByRole("alertdialog", { name: "Replace original?" })));
  expect(view.sent("POST", "/vase/render")).toHaveLength(0);
  await view.click("Replace original");
  const modal = within(screen.getByRole("alertdialog", { name: "Replace original?" }));
  await view.click("Replace", modal);
  expect((await modal.findByRole("alert")).getAttribute("data-error")).toBe("render_failed");
  view.route("POST", "/vase/render", () => status(202));
  view.route("GET", "", () => library([{ ...vase, render: { ...render, state: "queued", progress: 0 } }]));
  await view.click("Replace", modal);
  await screen.findByRole("heading", { name: "Replacing original" });
  const { body } = renderRequest(view);
  expect(body.has("music")).toBe(false);
  expect(body.get("replace")).toBe("true");
  view.route("POST", "/vase/cancel", () => status(204));
  view.route("GET", "", () => library([vase]));
  await waitFor(() =>
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Cancel render" }).disabled).toBe(false),
  );
  await view.click("Cancel render");
  await screen.findByRole("button", { name: "Edit" });
});

test("failed edits leave the original available, while invalid trims and music block a render", async () => {
  const view = visit([{ ...vase, render: { ...render, state: "failed", error: "Music unreadable" } }]);
  const card = within(await view.screen.findByRole("article", { name: vase.name }));
  expect(card.getByRole("status").getAttribute("data-result")).toBe("render_failed");
  expect(view.screen.getByRole("button", { name: "View print" })).toBeDefined();
  await view.click("Edit");
  const submit = view.screen.getByRole<HTMLButtonElement>("button", { name: "Render copy" });
  await view.slide("Start", 5);
  await view.slide("End", 4);
  expect(view.screen.getByRole("slider", { name: "End" }).getAttribute("aria-invalid")).toBe("true");
  expect(submit.disabled).toBe(true);
  await view.slide("End", 6);
  expect(submit.disabled).toBe(false);
  await view.upload(new File([new Uint8Array(16 * 1024 * 1024 + 1)], "long.wav", { type: "audio/wav" }));
  expect(submit.disabled).toBe(true);
  expect(view.screen.getByLabelText("Music track").getAttribute("aria-invalid")).toBe("true");
  await view.click("Remove music");
  expect(submit.disabled).toBe(false);
  await view.upload(new File(["short"], "short.wav", { type: "audio/wav" }));
  expect(submit.disabled).toBe(false);
});

test("a revision change closes an open confirmation rather than carrying an edit to new media", async () => {
  const view = visit([vase, { ...vase, id: "box", state: "capturing" }]);
  await view.click("Edit");
  await view.slide("Start", 3);
  await view.select("Save as", "replace");
  await view.click("Replace original");
  expect(view.screen.getByRole("alertdialog")).toBeDefined();
  view.route("GET", "", () => library([{ ...vase, revision: "next", duration: 6 }]));
  expect((await view.screen.findByRole("alert", {}, { timeout: 4_000 })).getAttribute("data-error")).toBe(
    "clip_changed",
  );
  expect(view.screen.queryByRole("alertdialog")).toBeNull();
  expect(view.sent("POST", "/vase/render")).toHaveLength(0);
  await view.click("Edit");
  expect(view.screen.getByRole<HTMLInputElement>("slider", { name: "Start" }).value).toBe("0");
  expect(view.screen.getByLabelText(vase.name).getAttribute("src")).toBe(`${path}/vase/video?revision=next`);
});

test("a render conflict closes confirmation and refreshes even if the same revision is still listed", async () => {
  const view = visit([vase]);
  await view.click("Edit");
  await view.select("Save as", "replace");
  await view.click("Replace original");
  view.route("POST", "/vase/render", () => status(409));
  view.route("GET", "", () => library([{ ...vase, render }]));
  await view.click("Replace", within(view.screen.getByRole("alertdialog")));
  await view.screen.findByRole("progressbar");
  expect(view.screen.getByRole("alert").getAttribute("data-error")).toBe("clip_changed");
  expect(view.screen.queryByRole("alertdialog")).toBeNull();
  expect(view.screen.queryByRole("combobox", { name: "Save as" })).toBeNull();
  expect(renderRequest(view).headers.get("X-Prism3D-Timelapse-Revision")).toBe(vase.revision);
});

test("a media error reloads the listing and detaches the superseded revision", async () => {
  const view = visit([vase]);
  await view.click("Edit");
  const video = view.screen.getByLabelText<HTMLVideoElement>(vase.name);
  view.route("GET", "", () => library([{ ...vase, revision: "replacement" }]));
  fireEvent.error(video);
  await waitFor(() => expect(view.screen.getByRole("alert").getAttribute("data-error")).toBe("clip_changed"));
  expect(view.screen.queryByRole("combobox", { name: "Save as" })).toBeNull();
  expect(video.hasAttribute("src")).toBe(false);
});
