import { expect, test } from "bun:test";
import { fireEvent, screen, within } from "@testing-library/react";
import { nth } from "../../__tests__/items";
import { path, printers, vase, visit } from "./fixtures";

const render = { id: "cut", state: "running", progress: 64, error: null } as const;

function slide(name: string, value: string) {
  fireEvent.change(screen.getByRole("slider", { name }), { target: { value } });
}

test("render the trimmed selection with music; background work can be cancelled from the gallery", async () => {
  const { user, api } = visit([vase]);
  await user.click(await screen.findByText("Edit"));
  slide("Start", "2");
  slide("End", "16");
  const preview = screen.getByLabelText<HTMLVideoElement>(vase.name);
  await preview.play();
  expect(preview.currentTime).toBe(2);
  preview.pause();
  await user.selectOptions(screen.getByLabelText("Video speed"), "2");
  screen.getByText(/7 s · MP4/);
  const track = new File(["music"], "track.mp3", { type: "audio/mpeg" });
  await user.upload(screen.getByLabelText("Music track"), track);
  slide("Volume", "35");
  const submit = screen.getByText("Render copy");
  await user.click(submit);
  await screen.findByRole("alert");
  api.route(`POST ${path}/vase/render`, { status: 202 });
  api.route(`GET ${path}`, { body: { printers, clips: [{ ...vase, render }] } });
  await user.click(submit);
  await screen.findByText(/64%/);
  const request = api.sent("POST", `${path}/vase/render`).at(-1);
  expect(request?.headers.get("X-Prism3D-Timelapse")).toBe("1");
  expect(request?.headers.get("X-Prism3D-Timelapse-Revision")).toBe(vase.revision);
  const body = request?.body as FormData;
  expect(Object.fromEntries(body)).toEqual({
    start: "2",
    end: "16",
    speed: "2",
    volume: "35",
    replace: "false",
    music: track,
  });
  await user.click(screen.getByText("Gallery"));
  expect(screen.getByRole("progressbar").getAttribute("value")).toBe("64");
  await user.click(screen.getByText("Cancel render"));
  await screen.findByRole("alert");
  api.route(`POST ${path}/vase/cancel`, { status: 204 });
  api.route(`GET ${path}`, { body: { printers, clips: [vase] } });
  await user.click(screen.getByText("Cancel render"));
  await screen.findByText("Edit");
  expect(screen.queryByRole("progressbar")).toBeNull();
  expect(api.sent("POST", `${path}/vase/cancel`).at(-1)?.body).toEqual({ render_id: "cut" });
});

test("a four-frame recording keeps its exact endpoint when rendering without a trim", async () => {
  const duration = 4 / 24;
  const { api, user } = visit([{ ...vase, duration }]);
  await user.click(await screen.findByText("Edit"));
  screen.getByText(/0.167 s · MP4/);
  api.route(`POST ${path}/vase/render`, { status: 202 });
  api.route(`GET ${path}`, { body: { printers, clips: [vase, { ...vase, id: "copy", kind: "edited" }] } });
  await user.click(screen.getByText("Render copy"));
  await screen.findByText("Edited");
  const body = nth(api.sent("POST", `${path}/vase/render`), 0).body as FormData;
  expect(body.get("start")).toBe("0");
  expect(body.get("end")).toBe(String(duration));
});

test("an unknown duration waits for media metadata before offering render", async () => {
  const { user } = visit([{ ...vase, duration: null }]);
  await user.click(await screen.findByText("Edit"));
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Render copy" }).disabled).toBe(true);
  screen.getByText(/Waiting for video duration/);
});

test("replacing the original needs confirmation each time and can be cancelled while queued", async () => {
  const { user, api } = visit([vase]);
  await user.click(await screen.findByText("Edit"));
  await user.selectOptions(screen.getByLabelText("Save as"), "replace");
  await user.click(screen.getByRole("button", { name: "Replace original" }));
  await user.click(screen.getByText("Cancel"));
  expect(api.sent("POST", `${path}/vase/render`)).toHaveLength(0);
  await user.click(screen.getByRole("button", { name: "Replace original" }));
  const modal = within(screen.getByRole("alertdialog"));
  await user.click(modal.getByText("Replace"));
  await modal.findByRole("alert");
  api.route(`POST ${path}/vase/render`, { status: 202 });
  api.route(`GET ${path}`, { body: { printers, clips: [{ ...vase, render: { ...render, state: "queued" } }] } });
  await user.click(modal.getByText("Replace"));
  await screen.findByText(/Queued/);
  const form = api.sent("POST", `${path}/vase/render`).at(-1)?.body as FormData;
  expect(form.has("music")).toBe(false);
  expect(form.get("replace")).toBe("true");
  api.route(`POST ${path}/vase/cancel`, { status: 204 });
  api.route(`GET ${path}`, { body: { printers, clips: [vase] } });
  await user.click(screen.getByText("Cancel render"));
  await screen.findByText("Edit");
});

test("failed edits leave the original available for another edit; invalid trims and music block render", async () => {
  const { user } = visit([{ ...vase, render: { ...render, state: "failed", error: "Music unreadable" } }]);
  await screen.findByText(/Music unreadable/);
  screen.getByText("View print");
  await user.click(screen.getByText("Edit"));
  const submit = screen.getByRole<HTMLButtonElement>("button", { name: "Render copy" });
  slide("Start", "5");
  slide("End", "4");
  expect(submit.disabled).toBe(true);
  slide("End", "6");
  expect(submit.disabled).toBe(false);
  const track = screen.getByLabelText("Music track");
  await user.upload(track, new File([new Uint8Array(16 * 1024 * 1024 + 1)], "long.wav", { type: "audio/wav" }));
  expect(submit.disabled).toBe(true);
  await user.click(screen.getByText("Remove music"));
  expect(submit.disabled).toBe(false);
  await user.upload(track, new File(["short"], "short.wav", { type: "audio/wav" }));
  expect(submit.disabled).toBe(false);
});

test("a revision change while confirming dismisses the edit instead of moving it to the new video", async () => {
  const { api, user } = visit([vase, { ...vase, id: "box", state: "capturing" }]);
  await user.click(await screen.findByText("Edit"));
  slide("Start", "3");
  await user.selectOptions(screen.getByLabelText("Save as"), "replace");
  await user.click(screen.getByRole("button", { name: "Replace original" }));
  screen.getByRole("alertdialog");
  const updated = { ...vase, revision: "next", duration: 6 };
  api.route(`GET ${path}`, { body: { printers, clips: [updated] } });
  await screen.findByText(/timelapse changed/i, {}, { timeout: 4000 });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  await user.click(screen.getByText("Edit"));
  expect(screen.getByLabelText<HTMLInputElement>("Start").value).toBe("0");
  expect(screen.getByLabelText<HTMLVideoElement>(vase.name).getAttribute("src")).toBe(
    `${path}/vase/video?revision=next`,
  );
});

test("a render conflict closes the confirmation and refreshes even if the same revision is still listed", async () => {
  const { api, user } = visit([vase]);
  await user.click(await screen.findByText("Edit"));
  await user.selectOptions(screen.getByLabelText("Save as"), "replace");
  await user.click(screen.getByRole("button", { name: "Replace original" }));
  api.route(`POST ${path}/vase/render`, { status: 409 });
  api.route(`GET ${path}`, { body: { printers, clips: [{ ...vase, render }] } });
  await user.click(within(screen.getByRole("alertdialog")).getByText("Replace"));
  await screen.findByRole("progressbar");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.queryByLabelText("Save as")).toBeNull();
  expect(
    api.sent("POST", `${path}/vase/render`).map(({ headers }) => headers.get("X-Prism3D-Timelapse-Revision")),
  ).toEqual([vase.revision]);
});

test("an interrupted media stream checks for a replacement before another edit", async () => {
  const { api, user } = visit([vase]);
  await user.click(await screen.findByText("Edit"));
  const video = screen.getByLabelText<HTMLVideoElement>(vase.name);
  api.route(`GET ${path}`, { body: { printers, clips: [{ ...vase, revision: "replacement" }] } });
  fireEvent.error(video);
  await screen.findByText(/timelapse changed/i);
  expect(screen.queryByLabelText("Save as")).toBeNull();
  expect(video.hasAttribute("src")).toBe(false);
});
