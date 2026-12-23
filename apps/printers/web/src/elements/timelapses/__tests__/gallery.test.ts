import { expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { admin, library, path, status, vase, visit } from "./fixture";

test("reload recovers a failed read and offers capture setup when there are no recordings", async () => {
  const view = visit([], { ingress: "/supervisor/session", initialRead: () => status(503) });
  const { screen } = view;
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  view.route("GET", "", () => library([]));
  await view.click("Reload");
  await screen.findByRole("heading", { name: "No timelapses yet" });
  expect(screen.getByRole("link", { name: "Capture settings" }).getAttribute("href")).toBe(
    "/supervisor/session/timelapses?view=settings",
  );
  expect(screen.getByRole("link", { name: "Printers" }).getAttribute("href")).toBe("/supervisor/session/");
  expect(view.sent("GET")).toHaveLength(2);
});

test("the filter includes old printers and covers both ready and unlinked recordings", async () => {
  const view = visit([
    vase,
    { ...vase, state: "review", id: "other", name: "Case" },
    { ...vase, id: "box", printer_id: "old", printer_name: "Previous printer", name: "Box", kind: "layers" },
  ]);
  const { screen } = view;
  const filter = await view.click("Previous printer");
  expect(filter.getAttribute("aria-pressed")).toBe("true");
  expect(screen.queryByRole("article", { name: vase.name })).toBeNull();
  expect(screen.queryByRole("button", { name: "Review files" })).toBeNull();
  await view.click("View print");
  await view.click("Timelapses");
  expect(screen.getByRole("button", { name: "Previous printer" }).getAttribute("aria-pressed")).toBe("true");
  await view.click("All printers");
  expect(screen.getByRole("button", { name: "Review files" })).toBeDefined();
});

test("view a print, adjust native playback and navigate to the editor with ingress URLs", async () => {
  const view = visit([vase], { ingress: "/supervisor/session" });
  const { screen } = view;
  await view.click("View print");
  expect(screen.getByRole("heading", { name: vase.name })).toBeDefined();
  expect(screen.getByRole("heading", { name: "Print details" })).toBeDefined();
  const url = `/supervisor/session${path}/vase/video?revision=original%2F1%2B2%3D`;
  const download = screen.getByRole("link", { name: "Download MP4" });
  expect(download.getAttribute("href")).toBe(`${url}&download=true`);
  expect(download.hasAttribute("download")).toBe(true);
  const video = screen.getByLabelText<HTMLVideoElement>(vase.name);
  expect(video.getAttribute("src")).toBe(url);
  expect(video.controls).toBe(true);
  await view.select("Playback speed", "2");
  expect(video.playbackRate).toBe(2);
  video.playbackRate = 1.25;
  fireEvent.rateChange(video);
  await view.element.updateComplete;
  expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "Playback speed" }).value).toBe("1.25");
  await view.click("Edit timelapse");
  expect(screen.getByRole("combobox", { name: "Video speed" })).toBeDefined();
  expect(video.hasAttribute("src")).toBe(false);
  await view.click("Timelapses");
  expect(screen.getByRole("heading", { name: "Timelapses" })).toBeDefined();
});

test("ambiguous imports stay unlinked until a specific recording is chosen; attachment can recover", async () => {
  const choices = [
    { name: "a.mp4", id: "one" },
    { name: "b.mp4", id: "two" },
  ];
  const view = visit([{ ...vase, state: "review", choices }]);
  const { screen } = view;
  const opener = await view.click("Review files");
  let review = screen.getByRole<HTMLDialogElement>("dialog", { name: "Review recordings" });
  expect(review.open).toBe(true);
  expect(view.doc.activeElement).toBe(within(review).getByRole("heading", { name: "Review recordings" }));
  expect(within(review).getByRole<HTMLButtonElement>("button", { name: "Attach to print" }).disabled).toBe(true);
  fireEvent(review, new Event("cancel", { cancelable: true }));
  await view.element.updateComplete;
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(view.doc.activeElement).toBe(opener);
  expect(view.sent("POST", "/vase/attach")).toHaveLength(0);
  await view.click("Review files");
  review = screen.getByRole("dialog", { name: "Review recordings" });
  const dialog = within(review);
  dialog.getByRole<HTMLInputElement>("radio", { name: "b.mp4" }).click();
  await view.element.updateComplete;
  await view.click("Attach to print", dialog);
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("attach_failed");
  view.route("POST", "/vase/attach", () => status(202));
  view.route("GET", "", () => library([vase]));
  await view.click("Attach to print", dialog);
  await screen.findByRole("button", { name: "View print" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(view.sent("POST", "/vase/attach").map(({ body }) => body)).toEqual([
    { choice_id: "two" },
    { choice_id: "two" },
  ]);
});

test("one candidate still needs an explicit choice; leaving unlinked makes no write", async () => {
  const view = visit([{ ...vase, state: "review", choices: [{ name: "only.mp4", id: "only" }] }]);
  await view.click("Review files");
  const dialog = within(view.screen.getByRole("dialog", { name: "Review recording" }));
  const attach = dialog.getByRole<HTMLButtonElement>("button", { name: "Attach to print" });
  expect(attach.disabled).toBe(true);
  dialog.getByRole<HTMLInputElement>("radio", { name: "only.mp4" }).click();
  await view.element.updateComplete;
  expect(attach.disabled).toBe(false);
  await view.click("Leave unlinked", dialog);
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.sent("POST", "/vase/attach")).toHaveLength(0);
});

test("failed capture retries recover and clear the failure", async () => {
  const view = visit([{ ...vase, state: "failed", error: "Storage unavailable" }]);
  const card = within(await view.screen.findByRole("article", { name: vase.name }));
  expect(card.getByRole("status").getAttribute("data-result")).toBe("recording_failed");
  await view.click("Retry");
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("retry_failed");
  view.route("POST", "/vase/retry", () => status(202));
  view.route("GET", "", () => library([vase]));
  await view.click("Retry");
  await view.screen.findByRole("button", { name: "View print" });
  expect(view.screen.queryByRole("status")).toBeNull();
  expect(view.sent("POST", "/vase/retry").at(-1)?.body).toEqual({});
});

test("capture limits warn in both the gallery and player without blocking playback", async () => {
  const view = visit([{ ...vase, incomplete: true, kind: "layers" }]);
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("capture_limit");
  await view.click(`Watch ${vase.name}`);
  expect(view.screen.getByRole("alert").getAttribute("data-error")).toBe("capture_limit");
  expect(view.screen.getByRole("link", { name: "Download MP4" })).toBeDefined();
});

test("failed captures without frames cannot retry; internal protocol codes are not shown", async () => {
  const view = visit([
    { ...vase, state: "failed", kind: "layers", layers: null, error: "missing_frames" },
    { ...vase, state: "failed", name: "Box", id: "box", layers: null, error: "listing_failed" },
    { ...vase, name: "Lid", id: "lid", render: { id: "cut", state: "failed", progress: 0, error: "invalid_music" } },
  ]);
  const { screen } = view;
  const failed = within(await screen.findByRole("article", { name: vase.name }));
  expect(failed.getByRole<HTMLButtonElement>("button", { name: "Retry" }).disabled).toBe(true);
  expect(failed.getByRole("status").getAttribute("data-result")).toBe("no_frames");
  const bambu = within(screen.getByRole("article", { name: "Box" }));
  expect(bambu.getByRole<HTMLButtonElement>("button", { name: "Retry" }).disabled).toBe(false);
  expect(bambu.getByRole("status").textContent).not.toContain("listing_failed");
  expect(failed.getByRole("status").textContent).not.toContain("missing_frames");
  expect(within(screen.getByRole("article", { name: "Lid" })).getByRole("status").textContent).not.toContain(
    "invalid_music",
  );
});

test("active jobs update without reload and finished recordings offer playback", async () => {
  const view = visit([
    { ...vase, state: "capturing" },
    { ...vase, name: "Box", id: "box", state: "processing" },
  ]);
  const { screen } = view;
  const capture = within(await screen.findByRole("article", { name: vase.name }));
  const processing = within(screen.getByRole("article", { name: "Box" }));
  expect(capture.getByRole("status").getAttribute("data-result")).toBe("capturing");
  expect(processing.getByRole("status").getAttribute("data-result")).toBe("processing");
  view.route("GET", "", () => library([vase]));
  await screen.findByRole("button", { name: "View print" }, { timeout: 4_000 });
  expect(screen.queryByRole("status")).toBeNull();
  expect(screen.queryByRole("article", { name: "Box" })).toBeNull();
});

test("delete needs confirmation, restores focus on cancel, and can recover from failure", async () => {
  const view = visit([vase]);
  const { screen } = view;
  await view.click("View print");
  const opener = await view.click("Delete timelapse");
  let dialog = within(screen.getByRole("alertdialog", { name: "Delete timelapse?" }));
  expect(view.doc.activeElement).toBe(dialog.getByRole("button", { name: "Cancel" }));
  await view.click("Cancel", dialog);
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(view.doc.activeElement).toBe(opener);
  expect(view.sent("DELETE", "/vase")).toHaveLength(0);
  await view.click("Delete timelapse");
  dialog = within(screen.getByRole("alertdialog", { name: "Delete timelapse?" }));
  await view.click("Delete", dialog);
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("delete_failed");
  expect(screen.getByRole("link", { name: "Download MP4" })).toBeDefined();
  view.route("DELETE", "/vase", () => status(204));
  view.route("GET", "", () => library([]));
  await view.click("Delete", dialog);
  await screen.findByRole("heading", { name: "No timelapses yet" });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.queryByRole("heading", { name: vase.name })).toBeNull();
});

test("a signed-out or downgraded session never requests or retains the admin library", async () => {
  const view = visit([vase], { session: null });
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("signed_out");
  expect(view.calls).toHaveLength(0);
  view.runtime.setSession(admin);
  await view.click("View print");
  const video = view.screen.getByLabelText<HTMLVideoElement>(vase.name);
  view.runtime.setSession({ epoch: 2, access: { role: "member", profile: "fixture", version: 1, printer_ids: null } });
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("forbidden");
  expect(view.screen.queryByLabelText(vase.name)).toBeNull();
  expect(video.hasAttribute("src")).toBe(false);
  expect(view.sent("GET")).toHaveLength(1);
});

test("an interrupted first read is aborted and cannot update a remounted route", async () => {
  const delayed = Promise.withResolvers<Response>();
  const view = visit([], { initialRead: () => delayed.promise });
  expect((await view.screen.findByRole("status")).getAttribute("data-result")).toBe("loading");
  const first = view.sent("GET")[0];
  if (!first) throw new Error("Expected first library read");
  view.element.remove();
  expect(first.init.signal?.aborted).toBe(true);
  view.route("GET", "", () => library([]));
  const next = within(view.mount("anything-other-than-settings"));
  await next.findByRole("heading", { name: "No timelapses yet" });
  delayed.resolve(library([vase]));
  await waitFor(() => expect(view.sent("GET")).toHaveLength(2));
  expect(next.queryByRole("article", { name: vase.name })).toBeNull();
});
