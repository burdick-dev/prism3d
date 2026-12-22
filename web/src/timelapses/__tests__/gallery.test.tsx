import { expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { Timelapses } from "../timelapses";
import { path, printers, vase, visit } from "./fixtures";

test("reload recovers a failed read and offers capture setup when there are no recordings", async () => {
  const api = fakeApi();
  render(<Timelapses />);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  api.route(`GET ${path}`, { body: { printers, clips: [] } });
  await userEvent.click(screen.getByRole("button", { name: "Reload" }));
  await screen.findByText(/No timelapses/);
  expect(screen.getByRole("link", { name: "Capture settings" }).getAttribute("href")).toBe("/timelapses?view=settings");
  expect(screen.getByRole("link", { name: "Printers" }).getAttribute("href")).toBe("/");
});

test("printer filter applies to ready clips and unlinked recordings", async () => {
  const { user } = visit([
    vase,
    { ...vase, state: "review", id: "other", name: "Case" },
    { ...vase, id: "box", printer_id: "bench", printer_name: "Bench", name: "Box", kind: "layers", layers: null },
  ]);
  await user.click(await screen.findByRole("button", { name: "Bench" }));
  expect(screen.queryByText(vase.name)).toBeNull();
  expect(screen.queryByText("Review files")).toBeNull();
  screen.getByText("Layer capture");
  await user.click(screen.getByRole("button", { name: "All printers" }));
  screen.getByText("Review files");
  const card = within(screen.getByRole("article", { name: vase.name }));
  await user.click(card.getByRole("button", { name: "View print" }));
  screen.getByText("284");
  expect(screen.getByRole("link", { name: "Download MP4" }).getAttribute("href")).toBe(
    `${path}/vase/video?revision=original%2F1%2B2%3D&download=true`,
  );
  const video = screen.getByLabelText<HTMLVideoElement>(vase.name);
  expect(video.getAttribute("src")).toBe(`${path}/vase/video?revision=original%2F1%2B2%3D`);
  expect(video.controls).toBe(true);
  await user.selectOptions(screen.getByLabelText("Playback speed"), "2");
  expect(video.playbackRate).toBe(2);
  await user.click(screen.getByText("Edit timelapse"));
  screen.getByLabelText("Video speed");
  await user.click(screen.getByRole("button", { name: "Timelapses" }));
  screen.getByText("Box");
});

test("saving future capture settings checks prior modes; a failed save keeps the draft", async () => {
  const { user, api } = visit([], true);
  const atlas = await screen.findByRole("combobox", { name: "Atlas" });
  expect(screen.getByRole("link", { name: "Timelapses" }).getAttribute("href")).toBe("/timelapses");
  expect(within(screen.getByLabelText("Bench")).queryByText("Import Bambu video")).toBeNull();
  screen.getByText(/slicer/);
  await user.selectOptions(atlas, "bambu");
  await user.selectOptions(screen.getByLabelText("Bench"), "off");
  const apply = screen.getByText("Apply to new prints");
  await user.click(apply);
  await screen.findByRole("alert");
  expect((atlas as HTMLSelectElement).value).toBe("bambu");
  api.route(`PUT ${path}/settings`, { status: 204 });
  api.route(`GET ${path}`, {
    body: {
      printers: [
        { ...printers[0], mode: "bambu" },
        { ...printers[1], mode: "off" },
      ],
      clips: [],
    },
  });
  await user.click(apply);
  await screen.findByText("Capture settings saved.");
  expect(api.sent("PUT", `${path}/settings`).at(-1)?.body).toEqual({
    printers: [
      { id: "atlas", mode: "bambu", expected: "off" },
      { id: "bench", mode: "off", expected: "layers" },
    ],
  });
  await user.selectOptions(atlas, "layers");
  expect(screen.queryByText("Capture settings saved.")).toBeNull();
});

test("a settings conflict discards stale edits and waits for a new choice against the refreshed mode", async () => {
  const { user, api } = visit([], true);
  const atlas = await screen.findByLabelText<HTMLSelectElement>("Atlas");
  const apply = screen.getByRole<HTMLButtonElement>("button", { name: "Apply to new prints" });
  expect(apply.disabled).toBe(true);
  await user.selectOptions(atlas, "bambu");
  await user.selectOptions(atlas, "off");
  expect(apply.disabled).toBe(true);
  await user.selectOptions(atlas, "bambu");
  api.route(`PUT ${path}/settings`, { status: 409 });
  api.route(`GET ${path}`, { body: { printers: [{ ...printers[0], mode: "layers" }, printers[1]], clips: [] } });
  await user.click(apply);
  await screen.findByText(/review/i);
  expect(atlas.value).toBe("layers");
  expect(apply.disabled).toBe(true);
  api.route(`PUT ${path}/settings`, { status: 204 });
  api.route(`GET ${path}`, { body: { printers: [{ ...printers[0], mode: "bambu" }, printers[1]], clips: [] } });
  await user.selectOptions(atlas, "bambu");
  await user.click(apply);
  await screen.findByText("Capture settings saved.");
  expect(api.sent("PUT", `${path}/settings`).map(({ body }) => body)).toEqual([
    { printers: [{ id: "atlas", mode: "bambu", expected: "off" }] },
    { printers: [{ id: "atlas", mode: "bambu", expected: "layers" }] },
  ]);
});

test("a failed conflict refresh keeps settings read-only until reload succeeds", async () => {
  const { user, api } = visit([], true);
  const atlas = await screen.findByLabelText<HTMLSelectElement>("Atlas");
  await user.selectOptions(atlas, "layers");
  api.route(`PUT ${path}/settings`, { status: 409 });
  api.route(`GET ${path}`, { status: 503 });
  await user.click(screen.getByText("Apply to new prints"));
  const reload = await screen.findByText("Reload");
  expect(atlas.disabled).toBe(true);
  api.route(`GET ${path}`, { body: { printers, clips: [] } });
  await user.click(reload);
  await waitFor(() => expect(atlas.disabled).toBe(false));
  expect(atlas.value).toBe("off");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Apply to new prints" }).disabled).toBe(true);
});

test("an incoming change to a drafted mode requires review before the first save", async () => {
  const { user, api } = visit([{ ...vase, state: "capturing" }], true);
  const atlas = await screen.findByLabelText<HTMLSelectElement>("Atlas");
  await user.selectOptions(atlas, "bambu");
  api.route(`GET ${path}`, { body: { printers: [{ ...printers[0], mode: "layers" }, printers[1]], clips: [] } });
  await screen.findByText(/review/i, {}, { timeout: 4000 });
  expect(atlas.value).toBe("layers");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Apply to new prints" }).disabled).toBe(true);
});

test("ambiguous imports stay unlinked until a specific recording is chosen", async () => {
  const choices = [
    { name: "a.mp4", id: "one" },
    { name: "b.mp4", id: "two" },
  ];
  const { api, user } = visit([{ ...vase, state: "review", choices }]);
  await user.click(await screen.findByText("Review files"));
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Attach to print" }).disabled).toBe(true);
  await user.click(screen.getByText("Leave unlinked"));
  expect(screen.queryByRole("dialog")).toBeNull();
  await user.click(screen.getByText("Review files"));
  await user.click(screen.getByRole("radio", { name: "b.mp4" }));
  await user.click(screen.getByText("Attach to print"));
  await screen.findByRole("alert");
  api.route(`POST ${path}/vase/attach`, { status: 202 });
  api.route(`GET ${path}`, { body: { printers, clips: [vase] } });
  await user.click(screen.getByText("Attach to print"));
  await screen.findByText("View print");
  expect(api.sent("POST", `${path}/vase/attach`).at(-1)?.body).toEqual({ choice_id: "two" });
});

test("failed capture retries can recover and clear the failure", async () => {
  const { user, api } = visit([{ ...vase, state: "failed", error: "Storage unavailable" }]);
  await screen.findByText(/Storage unavailable/);
  await user.click(screen.getByText("Retry"));
  await screen.findByRole("alert");
  api.route(`POST ${path}/vase/retry`, { status: 202 });
  api.route(`GET ${path}`, { body: { printers, clips: [vase] } });
  await user.click(screen.getByText("Retry"));
  await screen.findByText("View print");
  expect(screen.queryByText(/Storage unavailable/)).toBeNull();
  expect(api.sent("POST", `${path}/vase/retry`).at(-1)?.body).toEqual({});
});

test("one candidate still needs an explicit selection before attaching", async () => {
  const choices = [{ name: "only.mp4", id: "only" }];
  const { user } = visit([{ ...vase, state: "review", choices }]);
  await user.click(await screen.findByText("Review files"));
  screen.getByText("Review recording");
  const attach = screen.getByRole<HTMLButtonElement>("button", { name: "Attach to print" });
  expect(attach.disabled).toBe(true);
  await user.click(screen.getByRole("radio", { name: "only.mp4" }));
  expect(attach.disabled).toBe(false);
});

test("a capture limit warns in both the gallery and viewer without blocking playback", async () => {
  const { user } = visit([{ ...vase, incomplete: true, kind: "layers" }]);
  await screen.findByText(/incomplete.*limit/i);
  await user.click(screen.getByRole("button", { name: `Watch ${vase.name}` }));
  screen.getByText(/incomplete.*limit/i);
  screen.getByRole("link", { name: "Download MP4" });
});

test("failed layer captures without frames cannot retry and failures never show protocol codes", async () => {
  visit([
    { ...vase, state: "failed", kind: "layers", layers: null, error: "missing_frames" },
    { ...vase, state: "failed", name: "Box", id: "box", layers: null, error: "listing_failed" },
    { ...vase, name: "Lid", id: "lid", render: { id: "cut", state: "failed", progress: 0, error: "invalid_music" } },
  ]);
  const failed = within(await screen.findByRole("article", { name: vase.name }));
  expect(failed.getByRole<HTMLButtonElement>("button", { name: "Retry" }).disabled).toBe(true);
  failed.getByText(/no frames/i);
  const bambu = within(screen.getByRole("article", { name: "Box" }));
  expect(bambu.getByRole<HTMLButtonElement>("button", { name: "Retry" }).disabled).toBe(false);
  expect(screen.queryByText(/missing_frames|listing_failed|invalid_music/)).toBeNull();
});

test("active jobs update without reload and finished recordings offer playback", async () => {
  const { api } = visit([
    { ...vase, state: "capturing" },
    { ...vase, name: "Box", id: "box", state: "processing" },
  ]);
  await screen.findByText(/Capturing/);
  screen.getByText(/Processing/);
  api.route(`GET ${path}`, { body: { printers, clips: [vase] } });
  await screen.findByText("View print", {}, { timeout: 4000 });
  expect(screen.queryByText(/Capturing|Processing/)).toBeNull();
});

test("delete requires confirmation and a failed delete leaves the recording available", async () => {
  const { api, user } = visit([vase]);
  await user.click(await screen.findByText("View print"));
  await user.click(screen.getByText("Delete timelapse"));
  await user.click(screen.getByText("Cancel"));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  await user.click(screen.getByText("Delete timelapse"));
  await user.click(within(screen.getByRole("alertdialog")).getByText("Delete"));
  await screen.findByRole("alert");
  api.route(`DELETE ${path}/vase`, { status: 204 });
  api.route(`GET ${path}`, { body: { printers, clips: [] } });
  await user.click(screen.getByText("Delete"));
  await screen.findByText(/No timelapses/);
  expect(screen.queryByText(vase.name)).toBeNull();
});
