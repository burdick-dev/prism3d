import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import {
  choose,
  cleanEditorFixtures,
  click,
  closed,
  deferred,
  enter,
  error,
  local,
  member,
  mount,
  prusa,
  status,
  submit,
} from "./fixture";

afterEach(cleanEditorFixtures);

const create = "POST /api/printers/";
const edit = `POST /api/printers/${local.id}`;

test("defaults to Moonraker automatic camera and posts the chosen illustrated model", async () => {
  const view = mount({ routes: { [create]: () => status(201) } });
  const camera = await view.screen.findByRole("radio", { name: "Automatic" });
  expect(camera).toHaveProperty("checked", true);
  expect(view.screen.queryByRole("textbox", { name: "Camera URL" })).toBeNull();
  await click(view, "Model", "combobox");
  const generic = await view.screen.findByRole("option", { name: "Generic Klipper Generic model" });
  expect(generic.querySelector("svg")?.getAttribute("data-drawing")).toBe("single");
  await click(view, /Generic Klipper/, "option");
  enter(view, "Printer name", "Bench");
  enter(view, "Address", "bench.invalid");
  enter(view, "Location (optional)", "Cage");
  expect(view.screen.getByLabelText("Location (optional)")).toHaveProperty("maxLength", 80);
  await submit(view, "Connect");
  await closed(view);
  expect(view.sent(create)).toEqual([
    {
      name: "Bench",
      address: "bench.invalid",
      location: "Cage",
      token: "",
      camera_source: "automatic",
      model: "generic",
    },
  ]);
});

test("announces the keyboard option, cancels with Escape and keeps focus on pick", async () => {
  const view = mount();
  const picker = await view.screen.findByRole("combobox", { name: "Model" });
  picker.focus();
  fireEvent.keyDown(picker, { key: "ArrowDown" });
  await view.control.updateComplete;
  fireEvent.keyDown(picker, { key: "ArrowDown" });
  await view.control.updateComplete;
  expect(picker.getAttribute("aria-activedescendant")).toBe(
    view.screen.getByRole("option", { name: /Generic Klipper/ }).id,
  );
  fireEvent.keyDown(picker, { key: "Escape" });
  await view.control.updateComplete;
  expect(picker.getAttribute("aria-expanded")).toBe("false");
  await click(view, "Model", "combobox");
  expect(view.screen.getByRole("option", { name: /U1/ }).getAttribute("aria-selected")).toBe("true");
  fireEvent.keyDown(picker, { key: "ArrowUp" });
  await view.control.updateComplete;
  fireEvent.keyDown(picker, { key: "Enter" });
  await view.control.updateComplete;
  expect(view.doc.activeElement).toBe(picker);
  await click(view, "Model", "combobox");
  expect(view.screen.getByRole("option", { name: /Generic Klipper/ }).getAttribute("aria-selected")).toBe("true");
  fireEvent.focusOut(picker, { relatedTarget: view.screen.getByLabelText("Printer name") });
  await view.control.updateComplete;
  expect(view.screen.queryByRole("listbox", { name: "Model" })).toBeNull();
});

test("local types follow catalog order and changing type scopes the models and required key", async () => {
  const view = mount();
  await view.screen.findByRole("combobox", { name: "Model" });
  await click(view, "Printer type", "combobox");
  const list = within(view.screen.getByRole("listbox", { name: "Printer type" }));
  expect(list.getAllByRole("option").map((it) => it.getAttribute("aria-selected"))).toEqual([
    "true",
    "false",
    "false",
    "false",
  ]);
  await click(view, /Prusa CORE One/, "option");
  expect(view.screen.getByLabelText("API key")).toHaveProperty("required", true);
  await click(view, "Model", "combobox");
  expect(view.screen.getByRole("option", { name: /Prusa XL/ }).getAttribute("aria-selected")).toBe("true");
  expect(view.screen.queryByRole("option", { name: /U1/ })).toBeNull();
});

test("a missing model catalog falls back after loading but never blocks a saved model", async () => {
  const catalog = deferred<Response>();
  const view = mount({
    mode: "edit",
    printer: local.id,
    routes: {
      [edit]: () => status(204),
      "GET /api/printer-models": () => catalog.promise,
    },
  });
  await view.screen.findByRole("heading", { name: "Edit printer" });
  expect(view.screen.queryByRole("combobox", { name: "Model" })).toBeNull();
  expect(view.screen.getByLabelText("Printer name")).toHaveProperty("value", "Workshop printer");
  expect(view.screen.getByLabelText("Address")).toHaveProperty("value", "printer.invalid");
  catalog.resolve(status(503));
  await submit(view, "Save changes");
  await closed(view);
  expect(view.sent(edit)).toEqual([
    { name: local.name, location: "Lab", address: local.address, token: "", model: "u1" },
  ]);
});

test("edit keeps a saved PrusaLink key by default and can stage or undo forgetting it", async () => {
  const view = mount({
    mode: "edit",
    printer: local.id,
    routes: {
      "GET /api/printers/": () => Response.json([{ ...local, model: prusa }]),
      [edit]: () => status(204),
    },
  });
  const key = await view.screen.findByLabelText("API key");
  expect(key).toHaveProperty("value", "");
  expect(key.getAttribute("aria-describedby")).not.toBeNull();
  expect(view.screen.queryByRole("combobox", { name: "Printer type" })).toBeNull();
  await click(view, "Forget the saved key");
  await click(view, "Keep it");
  await click(view, "Forget the saved key");
  await submit(view, "Save changes");
  await closed(view);
  expect(view.sent(edit)).toEqual([
    { name: local.name, location: "Lab", address: local.address, token: "", model: prusa.id, forget_token: true },
  ]);
});

test("refusals leave the add draft in place and another explicit Connect can recover", async () => {
  const pending = deferred<Response>();
  const view = mount({ routes: { [create]: () => pending.promise } });
  await view.screen.findByRole("combobox", { name: "Model" });
  enter(view, "Printer name", "Bench");
  enter(view, "Address", "bench.invalid");
  await submit(view, "Connect");
  expect(view.screen.getByRole("button", { name: "Checking the printer…" })).toHaveProperty("disabled", true);
  pending.resolve(Response.json({ error: "token_refused" }, { status: 422 }));
  await error(view, "keyRefused");
  expect(view.screen.getByLabelText("Address")).toHaveProperty("value", "bench.invalid");
  enter(view, "API key (optional)", "a-new-fixture-key");
  view.route(create, () => status(201));
  await submit(view, "Connect");
  await closed(view);
});

test("a removed printer closes edit with a fleet notice", async () => {
  const view = mount({ mode: "edit", printer: local.id, routes: { [edit]: () => status(404) } });
  await submit(view, "Save changes");
  await closed(view, { notice: "That printer was already removed." });
});

test("permission loss drops a draft and a late save cannot close a replacement editor", async () => {
  const pending = deferred<Response>();
  const view = mount({ mode: "edit", printer: local.id, routes: { [edit]: () => pending.promise } });
  await view.screen.findByRole("heading", { name: "Edit printer" });
  enter(view, "Printer name", "Draft");
  await submit(view, "Save changes");
  await waitFor(() => expect(view.sent(edit)).toHaveLength(1));
  view.runtime.setSession(member);
  await error(view, "admin_required");
  pending.resolve(status(204));
  await view.control.updateComplete;
  expect(view.closed).toEqual([]);
  expect(view.screen.queryByRole("textbox", { name: "Printer name" })).toBeNull();
});

test("Prusa Connect remains available when local models cannot be loaded", async () => {
  const pending = deferred<Response>();
  const view = mount({ routes: { "GET /api/printer-models": () => pending.promise } });
  await view.screen.findByRole("combobox", { name: "Printer type" });
  expect(view.screen.queryByRole("status")).toBeNull();
  pending.resolve(status(503));
  expect(await view.screen.findByRole("status")).toHaveProperty(
    "dataset",
    expect.objectContaining({ state: "models-unavailable" }),
  );
  await choose(view, "Printer type", /Prusa Connect/);
  expect(await view.screen.findByRole("heading", { name: "Prusa · Prusa Connect" })).toBeInstanceOf(HTMLElement);
});
