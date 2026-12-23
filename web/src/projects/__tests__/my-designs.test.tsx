import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, fireEvent, render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems, nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";

const path = "/api/projects/designs";
const read = `GET ${path}`;
const put = `PUT ${path}`;
const post = `POST ${path}`;
const details = {
  title: "Hinge",
  stage: "idea",
  priority: "normal",
  notes: "Try a wider pin",
  material: null,
  printer_type: null,
  source_url: null,
};
const hinge = { id: "one", status: "active", target: null, details };
const clip = { ...hinge, id: "two", details: { ...details, title: "Clip", priority: "high" } };
const queue = (items: unknown[], revision = "v1", scope = "ada") => ({ body: { scope, revision, items } });

function open(items: unknown[] = []) {
  const api = fakeApi({
    [read]: queue(items),
    "GET /api/projects/library": { body: { projects: [] } },
    [put]: { body: { revision: "v2" } },
  });
  window.history.replaceState(null, "", "/projects/workspace");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  const click = async (name: string) => user.click(await screen.findByRole("button", { name }));
  return { api, user, click };
}

test("a populated queue restores focus to Browse Library when returning", async () => {
  const { user } = open([hinge]);
  await screen.findByRole("article", { name: "Hinge" });
  await user.click(screen.getByRole("link", { name: "Browse Library" }));
  await screen.findByRole("heading", { name: "Projects" });
  act(() => window.history.back());
  const browse = await screen.findByRole("link", { name: "Browse Library" });
  expect(document.activeElement === browse).toBe(true);
});

test("a lost idea response retries the original save without creating another experiment", async () => {
  const { api, user, click } = open();
  await click("Add a design");
  await click("Write an idea");
  await user.type(screen.getByLabelText("Title"), "Hinge");
  await user.type(screen.getByLabelText("Private note"), "Try a wider pin");
  api.route(post, { status: 503 });
  await click("Save idea");
  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(screen.getByLabelText<HTMLInputElement>("Title").disabled).toBe(true);
  api.route(post, { body: { id: "one" } });
  api.route(read, queue([hinge], "v2"));
  await click("Retry save");
  expect(await screen.findByRole("heading", { name: "Hinge", level: 1 })).toBeTruthy();
  const [first, retry] = firstItems(api.sent("POST", path), 2);
  expect(first.body).toEqual({ request_id: expect.any(String), details });
  expect(retry.body).toEqual(first.body);
  expect(screen.getByText(details.notes)).toBeTruthy();
  await click("Back to My Designs");
  expect(screen.getAllByRole("article")).toHaveLength(1);
});

test("switching from a cancelled link to an idea does not reuse its title or address", async () => {
  const { api, user, click } = open();
  await click("Add a design");
  await click("Save a link");
  await user.type(screen.getByLabelText("Title"), "Reference");
  await user.type(screen.getByLabelText("Address"), "https://example.com/clip");
  await click("Cancel");
  await click("Write an idea");
  expect(screen.getByLabelText<HTMLInputElement>("Title").value).toBe("");
  expect(screen.queryByLabelText("Address")).toBeNull();
  expect(api.sent("POST", path)).toHaveLength(0);
});

test("a saved link is private text and a rejected entry can be corrected", async () => {
  const { api, user, click } = open();
  await click("Add a design");
  await click("Save a link");
  await user.type(screen.getByLabelText("Title"), "Reference");
  const address = screen.getByLabelText("Address");
  await user.type(address, "https://person@example.com/clip");
  await click("Save link");
  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(api.sent("POST", path)).toHaveLength(0);
  await user.clear(address);
  const url = "https://example.com/clip";
  await user.type(address, url);
  api.route(post, { status: 422 });
  await click("Save link");
  await waitFor(() => expect(api.sent("POST", path)).toHaveLength(1));
  await user.type(screen.getByLabelText("Title"), " 2");
  const saved = { ...hinge, details: { ...details, title: "Reference 2", source_url: url, notes: null } };
  api.route(post, { status: 201, body: { id: "one" } });
  api.route(read, queue([saved], "v2"));
  await click("Save link");
  expect(await screen.findByText(url)).toBeTruthy();
  expect(nth(api.sent("POST", path), 1).body).toMatchObject({ details: saved.details });
  expect(api.sent("GET", "/clip")).toHaveLength(0);
});

test("edits keep the selected design and allow stages, preferences and priority to change without reordering", async () => {
  const { api, user, click } = open([hinge, clip]);
  await user.click(
    within(await screen.findByRole("article", { name: "Hinge" })).getByRole("button", { name: "Resume" }),
  );
  await click("Edit details");
  await user.selectOptions(screen.getByLabelText("Stage"), "ready");
  await user.selectOptions(screen.getByLabelText("Priority"), "low");
  await user.type(screen.getByLabelText("Printer type"), "CoreXY");
  await user.type(screen.getByLabelText("Material"), "PLA");
  await user.clear(screen.getByLabelText("Private note"));
  const changes = { stage: "ready", priority: "low", printer_type: "CoreXY", material: "PLA", notes: null };
  api.route(read, queue([{ ...hinge, details: { ...details, ...changes } }, clip], "v2"));
  await click("Save changes");
  expect(await screen.findByText("Ready")).toBeTruthy();
  expect(screen.getByText("CoreXY")).toBeTruthy();
  expect(nth(api.sent("PUT", path), 0).body).toMatchObject({
    revision: "v1",
    change: { action: "edit", id: "one", details: changes },
  });
  await click("Back to My Designs");
  const cards = screen.getAllByRole("article");
  expect(within(nth(cards, 0)).getByText("Low")).toBeTruthy();
  expect(within(nth(cards, 1)).getByText("High")).toBeTruthy();
});

test("reorder uses active neighbours, supports keys and restores the invoking control", async () => {
  const { api, user, click } = open([hinge, { ...clip, id: "aside", status: "set_aside" }, clip]);
  const first = await screen.findByRole("article", { name: "Hinge" });
  await user.click(within(first).getByRole("button", { name: "Reorder" }));
  await user.keyboard("{ArrowDown}");
  expect(await screen.findByText("Position 2 of 2")).toBeTruthy();
  await click("Move up");
  await click("Move down");
  api.route(read, queue([clip, hinge], "v2"));
  await click("Done");
  await screen.findByRole("article", { name: "Hinge" });
  const cards = screen.getAllByRole("article");
  expect(within(nth(cards, 0)).getByText("Clip")).toBeTruthy();
  expect(nth(api.sent("PUT", path), 0).body).toEqual({
    revision: "v1",
    change: { action: "move", id: "one", before: null },
  });
  expect(document.activeElement === within(nth(cards, 1)).getByRole("button", { name: "Reorder" })).toBe(true);
});

test("Back and cancel return to the opener without saving", async () => {
  const { user, api, click } = open([hinge]);
  await click("Resume");
  await click("Edit details");
  await user.clear(screen.getByLabelText("Title"));
  await click("Cancel");
  const edit = await screen.findByRole("button", { name: "Edit details" });
  expect(document.activeElement === edit).toBe(true);
  act(() => window.history.back());
  const card = await screen.findByRole("article", { name: "Hinge" });
  expect(document.activeElement === within(card).getByRole("button", { name: "Resume" })).toBe(true);
  expect(api.sent("PUT", path)).toHaveLength(0);
});

test("arrow keys outside Reorder do not move an item", async () => {
  const elsewhere = document.createElement("button");
  elsewhere.textContent = "Outside the editor";
  document.body.append(elsewhere);
  const { user } = open([hinge, clip]);
  try {
    const first = await screen.findByRole("article", { name: "Hinge" });
    await user.click(within(first).getByRole("button", { name: "Reorder" }));
    elsewhere.focus();
    await user.keyboard("{ArrowDown}");
    expect(screen.getByText("Position 1 of 2")).toBeTruthy();
  } finally {
    elsewhere.remove();
  }
});

test("changing profile discards a private draft, even when both queues are empty", async () => {
  const { api, user, click } = open();
  await click("Add a design");
  await click("Write an idea");
  await user.type(screen.getByLabelText("Title"), "Ada draft");
  api.route(read, queue([], "v1", "grace"));
  fireEvent.focus(window);
  await screen.findByRole("button", { name: "Add a design" });
  await click("Add a design");
  await click("Write an idea");
  expect(screen.getByLabelText<HTMLInputElement>("Title").value).toBe("");
});
