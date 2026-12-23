import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import {
  alertCode,
  cleanup,
  click,
  clickCard,
  clip,
  details,
  hinge,
  input,
  library,
  member,
  path,
  post,
  queue,
  read,
  requestAt,
  select,
  setup,
} from "./fixture";
import { project } from "./references-fixture";

afterEach(cleanup);

test("a saved Library project does not become personal work", async () => {
  setup({ routes: { [library]: { body: { projects: [project] } } } });
  const places = within(await screen.findByRole("navigation", { name: "Workspace" }));
  expect(places.getByRole("link", { name: "My Designs", current: "page" }).getAttribute("href")).toBe("/workspace");
  expect(places.getByRole("link", { name: "Print uploads" }).getAttribute("href")).toBe("/workspace/uploads");
  expect((await screen.findByRole("link", { name: "Browse Library" })).getAttribute("href")).toBe("/library");
  expect(screen.getByRole("button", { name: "Add a design" })).toBeInstanceOf(HTMLButtonElement);
  expect((await screen.findByRole("link", { name: project.title })).getAttribute("href")).toBe("/library/bracket");
  expect(screen.queryAllByRole("article")).toEqual([]);
});

test("a populated queue restores focus to Browse Library when returning", async () => {
  setup({ items: [hinge], point: { trigger: "/library", top: 0, filter: "" } });
  await screen.findByRole("article", { name: "Hinge" });
  expect(document.activeElement).toBe(screen.getByRole("link", { name: "Browse Library" }));
});

test("a lost idea response retries the original save without creating another experiment", async () => {
  const api = setup();
  await click("Add a design");
  await click("Write an idea");
  input("Title", "Hinge");
  input("Private note", "Try a wider pin");
  api.route(post, { status: 503 });
  await click("Save idea");
  expect(await alertCode()).toBe("design-write-503");
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Title" }).disabled).toBe(true);
  api.route(post, { body: { id: "one" } });
  api.route(read, queue([hinge], "v2"));
  await click("Retry save");
  await screen.findByRole("heading", { name: "Hinge", level: 1 });
  const first = requestAt(api.sent("POST"));
  expect(first.body).toEqual({ request_id: expect.any(String), details });
  expect(requestAt(api.sent("POST"), 1).body).toEqual(first.body);
  await click("Back to My Designs");
  expect(await screen.findAllByRole("article")).toHaveLength(1);
});

test("switching from a cancelled link to an idea does not reuse the link draft", async () => {
  const api = setup();
  await click("Add a design");
  await click("Save a link");
  input("Title", "Reference");
  input("Address", "https://example.com/clip");
  await click("Cancel");
  await click("Write an idea");
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Title" }).value).toBe("");
  expect(screen.queryByRole("textbox", { name: "Address" })).toBeNull();
  expect(api.sent("POST")).toEqual([]);
});

test("a saved address remains private text and a rejected entry is editable", async () => {
  const api = setup();
  await click("Add a design");
  await click("Save a link");
  input("Title", "Reference");
  input("Address", "https://person@example.com/clip");
  await click("Save link");
  expect(await alertCode()).toBe("design-write-422");
  expect(api.sent("POST")).toEqual([]);
  const url = "https://example.com/clip";
  input("Address", url);
  api.route(post, { status: 422 });
  await click("Save link");
  await waitFor(() => expect(api.sent("POST")).toHaveLength(1));
  await screen.findByRole("alert");
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Title" }).disabled).toBe(false);
  input("Title", "Reference 2");
  const saved = { ...hinge, details: { ...details, title: "Reference 2", source_url: url, notes: null } };
  api.route(post, { status: 201, body: { id: "one" } });
  api.route(read, queue([saved], "v2"));
  await click("Save link");
  await screen.findByRole("heading", { name: "Reference 2", level: 1 });
  expect(requestAt(api.sent("POST"), 1).body).toMatchObject({ details: saved.details });
  expect(screen.queryByRole("link", { name: url })).toBeNull();
  expect(screen.queryByRole("img")).toBeNull();
  expect(api.sent("GET", "/clip")).toEqual([]);
  expect(window.location.search).toBe("");
});

test("edits to stage, preferences and priority do not move a design", async () => {
  const api = setup({ items: [hinge, clip] });
  await clickCard("Hinge");
  await click("Edit details");
  select("Stage", "ready");
  select("Priority", "low");
  input("Printer type", "CoreXY");
  input("Material", "PLA");
  input("Private note", "");
  const changes = { stage: "ready", priority: "low", printer_type: "CoreXY", material: "PLA", notes: null };
  api.route(read, queue([{ ...hinge, details: { ...details, ...changes } }, clip], "v2"));
  await click("Save changes");
  await screen.findByRole("button", { name: "Stage Ready" });
  expect(requestAt(api.sent("PUT")).body).toEqual({
    revision: "v1",
    change: { action: "edit", id: "one", details: changes },
  });
  await click("Back to My Designs");
  const cards = await screen.findAllByRole("article");
  expect(cards.map((card) => within(card).getByRole("heading").textContent)).toEqual(["Hinge", "Clip"]);
});

test("reorder uses active neighbours, supports keys and restores the invoking control", async () => {
  const api = setup({ items: [hinge, { ...clip, id: "aside", status: "set_aside" }, clip] });
  await clickCard("Hinge", "Reorder");
  await screen.findByRole("heading", { name: "Reorder My Designs" });
  const focused = document.activeElement;
  if (!focused) throw new Error("No focused Workspace");
  fireEvent.keyDown(focused, { key: "ArrowDown" });
  await waitFor(() => expect(screen.getByRole("button", { name: "Move down" })).toHaveProperty("disabled", true));
  await click("Move up");
  await click("Move down");
  api.route(read, queue([clip, hinge], "v2"));
  await click("Done");
  const card = await screen.findByRole("article", { name: "Hinge" });
  expect(screen.getAllByRole("article").map((row) => within(row).getByRole("heading").textContent)).toEqual([
    "Clip",
    "Hinge",
  ]);
  expect(requestAt(api.sent("PUT")).body).toEqual({
    revision: "v1",
    change: { action: "move", id: "one", before: null },
  });
  expect(document.activeElement).toBe(within(card).getByRole("button", { name: "Reorder" }));
});

test("Back and cancel restore the triggering controls without saving", async () => {
  const api = setup({ items: [hinge] });
  await clickCard("Hinge");
  await click("Material No material preference");
  input("Title", "");
  await click("Cancel");
  expect(document.activeElement).toBe(await screen.findByRole("button", { name: "Material No material preference" }));
  window.history.back();
  const card = await screen.findByRole("article", { name: "Hinge" });
  expect(document.activeElement).toBe(within(card).getByRole("button", { name: "Resume" }));
  expect(api.sent("PUT")).toEqual([]);
});

test("arrow keys outside the reorder view do not move an item", async () => {
  setup({ items: [hinge, clip] });
  await clickCard("Hinge", "Reorder");
  const outside = document.createElement("button");
  document.body.append(outside);
  outside.focus();
  fireEvent.keyDown(outside, { key: "ArrowDown" });
  expect(await screen.findByRole("button", { name: "Move up" })).toHaveProperty("disabled", true);
});

test("a scope change discards a private draft even when both queues are empty", async () => {
  const api = setup();
  await click("Add a design");
  await click("Write an idea");
  input("Title", "Ada draft");
  api.route(read, queue([], "v1", "grace"));
  fireEvent.focus(window);
  await click("Add a design");
  await click("Write an idea");
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Title" }).value).toBe("");
  expect(api.scopes).toEqual(["ada", "grace"]);
});

test("changing the host session conceals pending data and ignores the previous session's response", async () => {
  const late = Promise.withResolvers<ReturnType<typeof queue>>();
  const started = Promise.withResolvers<void>();
  const api = setup({
    routes: {
      [read]: () => {
        started.resolve();
        return late.promise;
      },
    },
  });
  await started.promise;
  api.route(read, queue([clip], "v1", "grace"));
  api.runtime.setSession({ ...member, epoch: 2 });
  await screen.findByRole("article", { name: "Clip" });
  late.resolve(queue([hinge]));
  await api.host.updateComplete;
  expect(screen.queryByRole("article", { name: "Hinge" })).toBeNull();
  expect(api.scopes).toEqual(["grace"]);
});

test("a Library outage does not hide personal work or imply an empty Library", async () => {
  const api = setup({ routes: { [library]: { status: 503 } } });
  expect(await alertCode()).toBe("library-read");
  expect(screen.getByRole("button", { name: "Add a design" })).toBeInstanceOf(HTMLButtonElement);
  expect(screen.queryByRole("heading", { name: "0 projects" })).toBeNull();
  api.route(library, { body: { projects: [project] } });
  await click("Try again");
  expect((await screen.findByRole("link", { name: project.title })).getAttribute("href")).toBe("/library/bracket");
});

test("a recent Library return point waits for a fresh summary before restoring focus", async () => {
  const pending = Promise.withResolvers<{ body: { projects: readonly (typeof project)[] } }>();
  setup({ point: { trigger: "/library/bracket", top: 0, filter: "" }, routes: { [library]: () => pending.promise } });
  await screen.findByRole("region", { name: "In your Library" });
  expect(screen.queryByRole("link", { name: project.title })).toBeNull();
  pending.resolve({ body: { projects: [project] } });
  const recent = await screen.findByRole("link", { name: project.title });
  expect(document.activeElement).toBe(recent);
});

test("a missing recent Library target restores focus to My Designs instead", async () => {
  setup({ point: { trigger: "/library/bracket", top: 0, filter: "" } });
  await screen.findByRole("heading", { name: "0 projects" });
  expect(document.activeElement).toBe(screen.getByRole("link", { name: "My Designs", current: "page" }));
});

test("a Discover bookmark prefills only the private draft and does not enter history", async () => {
  const url = "https://example.com/clip";
  const api = setup({ address: "/workspace?new=link", context: { bookmark: { title: "Private title", url } } });
  expect((await screen.findByRole<HTMLInputElement>("textbox", { name: "Title" })).value).toBe("Private title");
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Address" }).value).toBe(url);
  expect(window.location.search).toBe("?new=link");
  expect(window.history.state).toBeNull();
  expect(api.sent("POST")).toEqual([]);
});

test("a refused personal read takes the visitor to sign-in with the saved Workspace return address", async () => {
  const api = setup({ address: "/projects/workspace?add=bracket", routes: { [read]: { status: 401 } } });
  await waitFor(() => expect(api.navigations).toEqual(["/login?next=%2Fprojects%2Fworkspace%3Fadd%3Dbracket"]));
  expect(screen.queryByRole("button", { name: "Add a design" })).toBeNull();
});

test("a refused ingress read leaves private work hidden without offering local sign-in", async () => {
  const ingressPath = "/api/hassio_ingress/fixture";
  const api = setup({ ingressPath, routes: { [`GET ${ingressPath}${path}`]: { status: 401 } } });
  await screen.findByRole("alert");
  expect(api.sent("GET")).toHaveLength(1);
  expect(api.navigations).toEqual([]);
  expect(screen.queryByRole("link", { name: "Sign in" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Add a design" })).toBeNull();
});

test("disconnecting the owner cancels its outstanding personal list check", async () => {
  const started = Promise.withResolvers<AbortSignal | null | undefined>();
  const pending = Promise.withResolvers<ReturnType<typeof queue>>();
  const api = setup({
    routes: {
      [read]: (_, init) => {
        started.resolve(init.signal);
        return pending.promise;
      },
    },
  });
  const signal = await started.promise;
  expect(signal?.aborted).toBe(false);
  api.host.remove();
  expect(signal?.aborted).toBe(true);
  pending.resolve(queue([hinge]));
  expect(api.scopes).toEqual([]);
});
