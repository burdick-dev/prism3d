import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import {
  body,
  cleanup,
  disclosure,
  manual,
  mount,
  open,
  projectEditor,
  projectPath,
  reload,
  reset,
  save,
  scheduled,
  snapshot,
} from "./revision-fixture";

afterEach(cleanup);

test("numeric validation blocks invalid values and a refused save remains editable", async () => {
  const { host, route, requests } = mount();
  route("GET", projectPath, async () => Response.json(snapshot("base", "project", scheduled)));
  const { form, button, enter, number } = await projectEditor();
  for (const value of ["0", "1441", "1.5"]) {
    enter("Minutes", value);
    await host.updateComplete;
    expect(number("Minutes").getAttribute("aria-invalid")).toBe("true");
    expect(form.getByRole("alert").getAttribute("data-error")).toBe("minutes_out_of_range");
    expect(button(save).disabled).toBe(true);
  }
  enter("Minutes", "1440");
  await host.updateComplete;
  enter("Amount", "10001");
  await host.updateComplete;
  expect(number("Minutes").getAttribute("aria-invalid")).toBe("false");
  expect(number("Amount").getAttribute("aria-invalid")).toBe("true");
  expect(form.getByRole("alert").getAttribute("data-error")).toBe("amount_out_of_range");
  expect(button(save).disabled).toBe(true);
  expect(requests.filter(({ method }) => method === "PUT")).toEqual([]);
  enter("Amount", "10000");
  await host.updateComplete;
  route("PUT", projectPath, async () => Response.json({ error: "raw refusal" }, { status: 422 }));
  fireEvent.click(button(save));
  expect((await form.findByRole("alert")).getAttribute("data-error")).toBe("invalid");
  expect(number("Amount").value).toBe("10000");
  expect(button(save).disabled).toBe(false);
  expect(form.queryByText("raw refusal")).toBeNull();
});

test("hiding invalid numeric fields replaces them with valid wire defaults", async () => {
  const { host, route, requests } = mount();
  route("GET", projectPath, async () => Response.json(snapshot("base", "location", scheduled)));
  route("PUT", projectPath, async () => Response.json(snapshot("saved", "project")));
  const { form, choose, button, enter } = await projectEditor();
  enter("Minutes", "1441");
  await host.updateComplete;
  enter("Amount", "0");
  await host.updateComplete;
  choose("Capture", "manual");
  await host.updateComplete;
  choose("Retention", "all");
  await host.updateComplete;
  expect(form.queryByRole("spinbutton")).toBeNull();
  fireEvent.click(button(save));
  await form.findByRole("status", { name: "Policy saved." });
  expect(body(requests.find(({ method }) => method === "PUT")?.init)).toEqual({
    revision: "base",
    kind: "source",
    policy: manual,
  });
});

test("a conflicted draft stays visible and locked until explicit reload reads the new revision", async () => {
  const { host, route, requests } = mount();
  route("GET", projectPath, async () => Response.json(snapshot("base")));
  route("PUT", projectPath, async () => new Response(null, { status: 409 }));
  const { form, choose, select, button } = await projectEditor();
  choose("Capture", "every");
  await host.updateComplete;
  fireEvent.click(button(save));
  expect((await form.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(select("Capture").value).toBe("every");
  expect(button(save).disabled).toBe(true);
  const pending = Promise.withResolvers<Response>();
  route("GET", projectPath, () => pending.promise);
  fireEvent.click(button(reload));
  await form.findByRole("status", { name: "Loading revision policies…" });
  expect(form.queryByRole("button", save)).toBeNull();
  pending.resolve(Response.json(snapshot("current", "project", scheduled)));
  await form.findByRole("spinbutton", { name: "Minutes" });
  route("PUT", projectPath, async () => Response.json(snapshot("cleared", "workshop")));
  fireEvent.click(button(reset));
  await form.findByRole("status", { name: "Policy reset." });
  const writes = requests.filter(({ method }) => method === "PUT").map(({ init }) => body(init));
  expect(writes).toEqual([
    { revision: "base", kind: "source", policy: { ...manual, capture: "every" } },
    { revision: "current", kind: "source", policy: null },
  ]);
});

test("an incomplete read is retryable and an incomplete write never confirms a save", async () => {
  const { route } = mount();
  route("GET", projectPath, async () => Response.json({ revision: "incomplete", policies: {} }));
  const { form, choose } = await openProjectWithoutCapture();
  choose("Project", "desk-bracket");
  expect((await form.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  route("GET", projectPath, async () => Response.json(snapshot("current", "project", scheduled)));
  fireEvent.click(form.getByRole("button", reload));
  route("PUT", projectPath, async () => Response.json({ revision: "invalid" }));
  fireEvent.click(await form.findByRole("button", reset));
  expect((await form.findByRole("alert")).getAttribute("data-error")).toBe("unconfirmed");
  expect(form.queryByRole("status", { name: "Policy reset." })).toBeNull();
});

async function openProjectWithoutCapture() {
  const editor = await open();
  editor.choose("Policy scope", "project");
  await editor.form.findByRole("option", { name: "Desk bracket · desk-bra" });
  return editor;
}

test("a pending save keeps its target and cannot be submitted twice", async () => {
  const { host, route, requests } = mount();
  const pending = Promise.withResolvers<Response>();
  route("GET", projectPath, async () => Response.json(snapshot("current", "project")));
  route("PUT", projectPath, () => pending.promise);
  const { form, choose, select, button } = await projectEditor();
  choose("Capture", "scheduled");
  await host.updateComplete;
  const editor = screen.getByRole("form", disclosure);
  fireEvent.submit(editor);
  fireEvent.submit(editor);
  await form.findByRole("status", { name: "Saving policy…" });
  expect(["Policy scope", "Project", "File kind"].map((label) => select(label).disabled)).toEqual([true, true, true]);
  expect(button(save).disabled).toBe(true);
  expect(button(reset).disabled).toBe(true);
  pending.resolve(Response.json(snapshot("saved", "project", { ...manual, capture: "scheduled" })));
  await form.findByRole("status", { name: "Policy saved." });
  expect(requests.filter(({ method }) => method === "PUT").map(({ url }) => url)).toEqual([projectPath]);
});

test("reopening during a save keeps a new draft bound to the version it actually read", async () => {
  const { host, route, requests } = mount();
  const pending = Promise.withResolvers<Response>();
  route("GET", projectPath, async () => Response.json(snapshot("base")));
  route("PUT", projectPath, () => pending.promise);
  const initial = await projectEditor();
  initial.choose("Capture", "every");
  await host.updateComplete;
  fireEvent.click(initial.button(save));
  await initial.form.findByRole("status", { name: "Saving policy…" });
  fireEvent.click(screen.getByRole("button", disclosure));
  const next = await projectEditor();
  next.choose("Retention", "progressive");
  await host.updateComplete;
  const refreshed = Promise.withResolvers<void>();
  const committed = snapshot("conflicting", "project", { ...manual, capture: "every" });
  route("GET", projectPath, async () => {
    refreshed.resolve();
    return Response.json(committed);
  });
  pending.resolve(Response.json(committed));
  await refreshed.promise;
  await host.updateComplete;
  expect(next.select("Capture").value).toBe("manual");
  route("PUT", projectPath, async () => new Response(null, { status: 409 }));
  fireEvent.click(next.button(save));
  expect((await next.form.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  const writes = requests.filter(({ method }) => method === "PUT");
  expect(body(writes[1]?.init)).toEqual({
    revision: "base",
    kind: "source",
    policy: { ...manual, retention: "progressive" },
  });
});

test("leaving and returning to Settings keeps a draft without adopting a newer revision", async () => {
  const { host, route, requests, visible } = mount();
  route("GET", projectPath, async () => Response.json(snapshot("base")));
  const { form, choose, select, button } = await projectEditor();
  choose("Capture", "every");
  await host.updateComplete;
  await visible(false);
  expect(screen.queryByRole("form", disclosure)).toBeNull();
  await visible(true);
  await waitFor(() => expect(select("Capture").value).toBe("every"));
  route("PUT", projectPath, async () => Response.json(snapshot("confirm", "project", { ...manual, capture: "every" })));
  fireEvent.click(button(save));
  await form.findByRole("status", { name: "Policy saved." });
  expect(body(requests.find(({ method }) => method === "PUT")?.init)).toEqual({
    revision: "base",
    kind: "source",
    policy: { ...manual, capture: "every" },
  });
});

test("losing write access withdraws the draft until the project policy can be read again", async () => {
  const { host, route } = mount();
  route("GET", projectPath, async () => Response.json(snapshot("base", "project", scheduled)));
  route("PUT", projectPath, async () => new Response(null, { status: 403 }));
  const { form, button, choose, select } = await projectEditor();
  choose("Capture", "every");
  await host.updateComplete;
  fireEvent.click(button(save));
  expect((await form.findByRole("alert")).getAttribute("data-error")).toBe("denied");
  expect(form.queryByRole("combobox", { name: "Capture" })).toBeNull();
  expect(form.queryByRole("button", save)).toBeNull();

  route("GET", projectPath, async () => new Response(null, { status: 403 }));
  fireEvent.click(button(reload));
  await waitFor(() => expect(form.getByRole("alert").getAttribute("data-error")).toBe("load_failed"));
  expect(form.queryByRole("button", reset)).toBeNull();
  route("GET", projectPath, async () => Response.json(snapshot("restored", "project")));
  fireEvent.click(button(reload));
  await form.findByRole("combobox", { name: "Capture" });
  expect(select("Capture").value).toBe("manual");
});
