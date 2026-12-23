import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import type { Design } from "../../../designs/model";
import {
  alertCode,
  cleanup,
  click,
  clickCard,
  details,
  hinge,
  input,
  put,
  queue,
  read,
  requestAt,
  setup,
} from "./fixture";

afterEach(cleanup);

const item: Design = {
  ...hinge,
  details: { ...details, title: "Adapter", stage: "design", notes: "My note", priority: "high" },
};

test.each([
  { label: "Set aside", status: "set_aside", undo: "Resume", action: "resume", move: "set_aside" },
  { label: "Complete", status: "completed", undo: "Reopen", action: "reopen", move: "complete" },
] as const)("$label is independent of stage and reversible", async ({ label, status, undo, action, move }) => {
  const api = setup({ items: [item] });
  await clickCard("Adapter");
  await click(label);
  await click("Cancel");
  expect(api.sent("PUT")).toEqual([]);
  await click(label);
  api.route(read, queue([{ ...item, status }], "v2"));
  await click(label);
  await clickCard("Adapter", "View details");
  expect(screen.getByRole("button", { name: "Stage Design" })).toBeInstanceOf(HTMLButtonElement);
  api.route(read, queue([item], "v3"));
  api.route(put, { body: { revision: "v3" } });
  await click(undo);
  await screen.findByRole("article", { name: "Adapter" });
  expect(api.sent("PUT").map(({ body }) => body)).toEqual([
    { revision: "v1", change: { id: "one", action: move } },
    { revision: "v2", change: { id: "one", action } },
  ]);
});

test("Remove confirms and refreshes the empty queue", async () => {
  const api = setup({ items: [item] });
  await clickCard("Adapter");
  await click("Remove");
  await screen.findByRole("heading", { name: "Remove from My Designs?" });
  expect(api.sent("PUT")).toEqual([]);
  api.route(read, queue([], "v2"));
  await click("Remove");
  await screen.findByRole("heading", { name: "What would you like to make?" });
  expect(requestAt(api.sent("PUT")).body).toEqual({ revision: "v1", change: { action: "remove", id: "one" } });
});

test("unavailable links offer no stale Library actions and can be detached", async () => {
  const api = setup({ items: [{ ...item, status: "set_aside", target: { unavailable: true } }] });
  await clickCard("Adapter", "View details");
  expect(screen.queryByRole("link", { name: "Open project" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Resume" })).toBeNull();
  api.route(read, queue([{ ...item, status: "set_aside" }], "v2"));
  await click("Detach reference");
  await screen.findByRole("button", { name: "Resume" });
  expect(requestAt(api.sent("PUT")).body).toMatchObject({ change: { action: "link", id: "one", target: null } });
});

test("a stale confirmation reloads rather than replaying on a newer revision", async () => {
  const api = setup({ items: [item] });
  await clickCard("Adapter");
  await click("Complete");
  api.route(put, { status: 409 });
  await click("Complete");
  expect(await alertCode()).toBe("designs-changed");
  api.route(read, queue([{ ...item, details: { ...item.details, title: "Revised" } }], "v2"));
  await click("Refresh My Designs");
  await screen.findByRole("article", { name: "Revised" });
  expect(api.sent("PUT")).toHaveLength(1);
});

test("a failed list read is not an empty list and can be retried", async () => {
  const api = setup({ routes: { [read]: { status: 503 } } });
  expect(await alertCode()).toBe("designs-read");
  expect(screen.queryByRole("button", { name: "Add a design" })).toBeNull();
  api.route(read, queue([item]));
  await click("Refresh My Designs");
  await screen.findByRole("article", { name: "Adapter" });
});

test("a profile change during a write conceals the previous person's work while loading", async () => {
  const api = setup({ items: [item] });
  await clickCard("Adapter");
  await click("Remove");
  api.route(put, { status: 412 });
  const pending = Promise.withResolvers<ReturnType<typeof queue>>();
  const started = Promise.withResolvers<void>();
  api.route(read, () => {
    started.resolve();
    return pending.promise;
  });
  await click("Remove");
  await started.promise;
  await waitFor(() => expect(screen.queryByRole("heading", { name: "Adapter" })).toBeNull());
  pending.resolve(queue([], "other", "grace"));
  await screen.findByRole("heading", { name: "What would you like to make?" });
  expect(screen.queryByText("Adapter")).toBeNull();
  expect(requestAt(api.sent("PUT")).headers.get("X-Prism3D-Design-Scope")).toBe("ada");
});

test("Forward after completing a design opens its details, not its stale confirmation", async () => {
  const api = setup({ items: [item] });
  await clickCard("Adapter");
  await click("Complete");
  api.route(read, queue([{ ...item, status: "completed" }], "v2"));
  await click("Complete");
  await screen.findByRole("article", { name: "Adapter" });
  window.history.forward();
  await screen.findByRole("button", { name: "Reopen" });
  expect(screen.queryByRole("button", { name: "Complete" })).toBeNull();
});

async function editNote() {
  const api = setup({ items: [item] });
  await clickCard("Adapter");
  await click("Edit details");
  expect((await screen.findByRole<HTMLSelectElement>("combobox", { name: "Priority" })).value).toBe("high");
  input("Private note", "My note in progress");
  return api;
}

test("an unrelated concurrent edit preserves the note and uses the refreshed revision", async () => {
  const api = await editNote();
  api.route(read, queue([item, { ...item, id: "two" }], "v2"));
  fireEvent.focus(window);
  const draft = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Private note" });
  expect(draft.value).toBe("My note in progress");
  api.route(put, { body: { revision: "v3" } });
  api.route(read, queue([{ ...item, details: { ...item.details, notes: draft.value } }], "v3"));
  await click("Save changes");
  await screen.findByRole("button", { name: "Edit details" });
  expect(requestAt(api.sent("PUT")).body).toEqual({
    revision: "v2",
    change: { action: "edit", id: "one", details: { notes: "My note in progress" } },
  });
});

test("a rejected stale edit keeps the draft without replaying the save", async () => {
  const api = await editNote();
  api.route(put, { status: 409 });
  api.route(read, queue([item], "v2"));
  await click("Save changes");
  expect(await alertCode()).toBe("design-write-409");
  expect(screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Private note" }).value).toBe("My note in progress");
  expect(api.sent("PUT")).toHaveLength(1);
});

test("a concurrent edit to the same design requires explicit review", async () => {
  const api = await editNote();
  api.route(read, queue([{ ...item, details: { ...item.details, notes: "Other note" } }], "v2"));
  fireEvent.focus(window);
  expect(await alertCode()).toBe("edit-conflict");
  expect(screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Private note" }).value).toBe("My note in progress");
  expect(screen.getByRole("button", { name: "Save changes" })).toHaveProperty("disabled", true);
  await click("Keep my edits");
  await waitFor(() => expect(screen.getByRole("button", { name: "Save changes" })).toHaveProperty("disabled", false));
  expect(api.sent("PUT")).toEqual([]);
});

test("regaining focus conceals the list until profile and Library access have been rechecked", async () => {
  const api = setup({ items: [{ ...item, target: { project_id: "p", revision_id: "r" } }] });
  const card = await screen.findByRole("article", { name: "Adapter" });
  expect(within(card).getByRole("button", { name: "Resume" })).toBeInstanceOf(HTMLButtonElement);
  const pending = Promise.withResolvers<ReturnType<typeof queue>>();
  const started = Promise.withResolvers<void>();
  api.route(read, () => {
    started.resolve();
    return pending.promise;
  });
  fireEvent.focus(window);
  await started.promise;
  expect(screen.queryByRole("article", { name: "Adapter" })).toBeNull();
  pending.resolve(queue([{ ...item, target: { unavailable: true } }]));
  const current = await screen.findByRole("article", { name: "Adapter" });
  expect(within(current).queryByRole("button", { name: "Resume" })).toBeNull();
  expect(within(current).getByRole("button", { name: "View details" })).toBeInstanceOf(HTMLButtonElement);
});
