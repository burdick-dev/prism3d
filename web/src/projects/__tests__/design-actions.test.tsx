import { expect, test } from "bun:test";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";

const path = "/api/projects/designs";
const read = `GET ${path}`;
const put = `PUT ${path}`;
const item = {
  id: "one",
  status: "active",
  target: null,
  details: {
    title: "Adapter",
    notes: "My note",
    priority: "high",
    stage: "design",
    material: null,
    printer_type: null,
    source_url: null,
  },
};
const list = (items: unknown[], revision = "r1") => ({ body: { items, revision, scope: "ada" } });

function setup(reply: { body?: unknown; status?: number }) {
  const api = fakeApi({
    [read]: reply,
    [put]: { body: { revision: "r2" } },
    "GET /api/projects/library": { body: { projects: [] } },
  });
  window.history.replaceState(null, "", "/projects/workspace");
  const user = userEvent.setup();
  render(<ProjectsApp standalone />);
  const click = async (name: string) => user.click(await screen.findByRole("button", { name }));
  return { api, user, click };
}

test.each([
  ["Set aside", "set_aside", "Resume", "resume"],
  ["Complete", "completed", "Reopen", "reopen"],
])("%s is independent of stage and reversible", async (label, status, undo, action) => {
  const { api, click } = setup(list([item]));
  await click("Resume");
  await click(label);
  await click("Cancel");
  expect(api.sent("PUT", path)).toHaveLength(0);
  await click(label);
  api.route(read, list([{ ...item, status }], "r2"));
  await click(label);
  await click("View details");
  expect(screen.getByText("My note")).toBeTruthy();
  expect(screen.getByText("Design")).toBeTruthy();
  api.route(read, list([item], "r3"));
  api.route(put, { body: { revision: "r3" } });
  await click(undo);
  await screen.findByRole("article", { name: "Adapter" });
  expect(api.sent("PUT", path).map(({ body }) => body)).toEqual([
    { revision: "r1", change: { id: "one", action: label === "Complete" ? "complete" : "set_aside" } },
    { revision: "r2", change: { id: "one", action } },
  ]);
});

test("Remove confirms that only personal work is affected and refreshes the empty queue", async () => {
  const { api, click } = setup(list([item]));
  await click("Resume");
  await click("Remove");
  expect(screen.getByRole("heading", { name: "Remove from My Designs?" })).toBeTruthy();
  expect(screen.getByText(/project and every file stay available/i)).toBeTruthy();
  api.route(read, list([], "r2"));
  await click("Remove");
  await screen.findByRole("heading", { name: "What would you like to make?" });
  expect(nth(api.sent("PUT", path), 0).body).toEqual({ revision: "r1", change: { action: "remove", id: "one" } });
});

test("unavailable links never offer stale Library actions and can be detached", async () => {
  const { api, click } = setup(list([{ ...item, status: "set_aside", target: { unavailable: true } }]));
  await click("View details");
  expect(screen.getByText("Reference unavailable")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Resume" })).toBeNull();
  api.route(read, list([{ ...item, status: "set_aside" }], "r2"));
  await click("Detach reference");
  await screen.findByRole("button", { name: "Resume" });
  expect(nth(api.sent("PUT", path), 0).body).toMatchObject({ change: { action: "link", id: "one", target: null } });
});

test("a stale write reloads the queue rather than replaying against a new revision", async () => {
  const { api, click } = setup(list([item]));
  await click("Resume");
  await click("Complete");
  api.route(put, { status: 409 });
  await click("Complete");
  expect(await screen.findByRole("alert")).toBeTruthy();
  api.route(read, list([{ ...item, details: { ...item.details, title: "Revised" } }], "r2"));
  await click("Refresh My Designs");
  await screen.findByRole("article", { name: "Revised" });
  expect(api.sent("PUT", path)).toHaveLength(1);
});

test("a failed read is not an empty list and can be retried", async () => {
  const { api, click } = setup({ status: 503 });
  await screen.findByRole("alert");
  expect(screen.queryByRole("heading", { name: "What would you like to make?" })).toBeNull();
  api.route(read, list([item]));
  await click("Refresh My Designs");
  expect(await screen.findByRole("article", { name: "Adapter" })).toBeTruthy();
});

test("a profile change during a write clears the previous person's work before reloading", async () => {
  const { api, click } = setup(list([item]));
  await click("Resume");
  await click("Remove");
  api.route(put, { status: 412 });
  const pending = Promise.withResolvers<ReturnType<typeof list>>();
  api.route(read, () => pending.promise);
  await click("Remove");
  await waitFor(() => expect(screen.queryByRole("heading", { name: "Adapter" })).toBeNull());
  pending.resolve({ body: { scope: "grace", revision: "other", items: [] } });
  await screen.findByRole("heading", { name: "What would you like to make?" });
  expect(screen.queryByText("Adapter")).toBeNull();
  expect(nth(api.sent("PUT", path), 0).headers.get("X-Prism3D-Design-Scope")).toBe("ada");
});

test("Forward after completing a design opens its details, not a stale confirmation", async () => {
  const { api, click } = setup(list([item]));
  await click("Resume");
  await click("Complete");
  api.route(read, list([{ ...item, status: "completed" }], "r2"));
  await click("Complete");
  await screen.findByRole("article", { name: "Adapter" });
  act(() => window.history.forward());
  expect(await screen.findByRole("button", { name: "Reopen" })).toBeTruthy();
});

test("editing Material and cancelling returns focus to Material", async () => {
  const { user, click } = setup(list([item]));
  await click("Resume");
  const material = () => screen.getByRole("button", { name: /^Material/ });
  await user.click(material());
  await click("Cancel");
  expect(document.activeElement === material()).toBe(true);
});

test("changing another design in a second tab does not lose an unsaved note", async () => {
  const { api, user, click } = setup(list([item]));
  await click("Resume");
  await click("Edit details");
  await user.type(screen.getByLabelText("Private note"), " in progress");
  api.route(read, list([item, { ...item, id: "two" }], "r2"));
  fireEvent.focus(window);
  const draft = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Private note" });
  expect(draft.value).toBe("My note in progress");
  api.route(put, { body: { revision: "r3" } });
  api.route(read, list([{ ...item, details: { ...item.details, notes: draft.value } }], "r3"));
  await click("Save changes");
  await screen.findByRole("button", { name: "Edit details" });
  expect(nth(api.sent("PUT", path), 0).body).toEqual({
    revision: "r2",
    change: { action: "edit", id: "one", details: { notes: "My note in progress" } },
  });
});

test("a stale save asks before resubmitting instead of losing the note or silently retrying", async () => {
  const { api, user, click } = setup(list([item]));
  await click("Resume");
  await click("Edit details");
  await user.type(screen.getByLabelText("Private note"), " in progress");
  api.route(put, { status: 409 });
  api.route(read, list([item], "r2"));
  await click("Save changes");
  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(screen.getByLabelText<HTMLTextAreaElement>("Private note").value).toBe("My note in progress");
  expect(api.sent("PUT", path)).toHaveLength(1);
});

test("a concurrent edit to this design keeps the draft for explicit review", async () => {
  const { api, user, click } = setup(list([item]));
  await click("Resume");
  await click("Edit details");
  await user.type(screen.getByLabelText("Private note"), " in progress");
  api.route(read, list([{ ...item, details: { ...item.details, notes: "Other note" } }], "r2"));
  fireEvent.focus(window);
  await screen.findByRole("alert");
  expect(screen.getByLabelText<HTMLTextAreaElement>("Private note").value).toBe("My note in progress");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Save changes" }).disabled).toBe(true);
  await click("Keep my edits");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Save changes" }).disabled).toBe(false);
  expect(api.sent("PUT", path)).toHaveLength(0);
});

test("returning to Workspace hides previous content until profile and access have been checked", async () => {
  const { api } = setup(list([{ ...item, target: { project_id: "p", revision_id: "r" } }]));
  const card = await screen.findByRole("article", { name: "Adapter" });
  expect(within(card).getByText("Library revision")).toBeTruthy();
  const pending = Promise.withResolvers<ReturnType<typeof list>>();
  api.route(read, () => pending.promise);
  fireEvent.focus(window);
  await waitFor(() => expect(screen.queryByRole("article", { name: "Adapter" })).toBeNull());
  pending.resolve(list([{ ...item, target: { unavailable: true } }]));
  expect(await screen.findByText("Reference unavailable")).toBeTruthy();
  expect(screen.queryByText("Library revision")).toBeNull();
});
