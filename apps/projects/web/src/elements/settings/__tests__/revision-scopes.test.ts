import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import {
  admin,
  body,
  cleanup,
  disclosure,
  kinds,
  libraryPath,
  locationPath,
  manual,
  member,
  mount,
  open,
  project,
  projectEditor,
  projectPath,
  reader,
  reset,
  save,
  scheduled,
  snapshot,
  storagePath,
  workshopPath,
} from "./revision-fixture";

afterEach(cleanup);

test("admin waits for storage, then loads just workshop policies on opening and releases the read on closing", async () => {
  const storage = Promise.withResolvers<Response>();
  const { revisionRequests, route } = mount(admin, storage.promise);
  const pending = Promise.withResolvers<Response>();
  route("GET", workshopPath, () => pending.promise);
  await screen.findByRole("status", { name: "Loading policy scopes…" });
  expect(screen.queryByRole("button", disclosure)).toBeNull();
  storage.resolve(Response.json({ revision: "1", roots: [], can_add_s3: false, locations: [] }));
  const button = await screen.findByRole("button", disclosure);
  expect(button.getAttribute("aria-expanded")).toBe("false");
  expect(revisionRequests()).toEqual([]);
  const { form } = await open();
  await form.findByRole("status", { name: "Loading revision policies…" });
  const request = await waitFor(() => {
    expect(revisionRequests().map(({ url }) => url)).toEqual([workshopPath]);
    return revisionRequests()[0];
  });
  fireEvent.click(button);
  await waitFor(() => expect(request?.init.signal?.aborted).toBe(true));
  expect(screen.queryByRole("form", disclosure)).toBeNull();
  pending.resolve(Response.json(snapshot("unused")));
});

test("a member chooses a writable project without reading or writing an admin scope", async () => {
  const { host, route, requests, revisionRequests } = mount(member);
  route("GET", projectPath, async () => Response.json(snapshot("base", "location")));
  const { form, choose } = await open();
  await form.findByRole("option", { name: "Desk bracket · desk-bra" });
  expect(form.queryByRole("option", { name: "Display stand · display-" })).toBeNull();
  expect(form.queryByRole("combobox", { name: "Policy scope" })).toBeNull();
  expect(form.queryByRole("button", save)).toBeNull();
  expect(revisionRequests().map(({ url }) => url)).toEqual([libraryPath]);
  expect(requests.find(({ url }) => url === storagePath)).toBeUndefined();
  choose("Project", project.id);
  const source = await form.findByRole("status", { name: "Policy source" });
  expect(source.getAttribute("data-source")).toBe("location");
  expect(form.queryByText("Former NAS")).toBeNull();
  choose("Capture", "every");
  await host.updateComplete;
  const policy = { ...manual, capture: "every" };
  route("PUT", projectPath, async () => Response.json(snapshot("saved", "project", policy)));
  fireEvent.click(form.getByRole("button", save));
  await form.findByRole("status", { name: "Policy saved." });
  const writes = requests.filter(({ method }) => method !== "GET");
  expect(writes.map(({ url }) => url)).toEqual([projectPath]);
  expect(body(writes[0]?.init)).toEqual({ revision: "base", kind: "source", policy });
});

test("retrying a failed project list reports empty when every project is read-only", async () => {
  const { route } = mount();
  route("GET", libraryPath, async () => new Response(null, { status: 503 }));
  const { form, choose } = await open();
  choose("Policy scope", "project");
  const retry = await form.findByRole("button", { name: "Retry projects" });
  expect(form.getByRole("alert").getAttribute("data-error")).toBe("projects_load_failed");
  route("GET", libraryPath, async () => Response.json({ storage_configured: true, projects: [reader] }));
  fireEvent.click(retry);
  await form.findByRole("status", { name: "No projects you can edit." });
  expect(form.getByRole<HTMLSelectElement>("combobox", { name: "File kind" }).disabled).toBe(true);
  expect(form.queryByRole("button", save)).toBeNull();
  expect(form.queryByRole("button", reset)).toBeNull();
});

test("workshop save and reset affect only the selected file kind and use the latest confirmed revision", async () => {
  const { host, requests, route } = mount();
  const { form, choose, enter, select, button } = await open();
  await form.findByRole("combobox", { name: "Capture" });
  expect(form.getByRole("status", { name: "Policy source" }).getAttribute("data-source")).toBe("default");
  expect(button(reset).disabled).toBe(true);
  expect(
    within(select("File kind"))
      .getAllByRole<HTMLOptionElement>("option")
      .map(({ value }) => value),
  ).toEqual(kinds);
  choose("File kind", "mesh");
  await waitFor(() => expect(select("File kind").value).toBe("mesh"));
  choose("Capture", "scheduled");
  await form.findByRole("spinbutton", { name: "Minutes" });
  enter("Minutes", "45");
  await host.updateComplete;
  choose("Retention", "days");
  await form.findByRole("spinbutton", { name: "Amount" });
  enter("Amount", "7");
  await host.updateComplete;
  let workshop = snapshot("initial");
  route("GET", workshopPath, async () => Response.json(workshop));
  route("PUT", workshopPath, async () => {
    workshop = snapshot("saved", "workshop", scheduled, "mesh");
    return Response.json(workshop);
  });
  fireEvent.click(button(save));
  await form.findByRole("status", { name: "Policy saved." });
  route("PUT", workshopPath, async () => {
    workshop = snapshot("cleared");
    return Response.json(workshop);
  });
  fireEvent.click(button(reset));
  await form.findByRole("status", { name: "Policy reset." });
  expect(form.getByRole("status", { name: "Policy source" }).getAttribute("data-source")).toBe("default");
  expect(select("Capture").value).toBe("manual");
  expect(select("File kind").value).toBe("mesh");
  expect(button(reset).disabled).toBe(true);
  const writes = requests.filter(({ method }) => method === "PUT");
  expect(writes.map(({ url, init }) => [url, body(init)])).toEqual([
    [workshopPath, { revision: "initial", kind: "mesh", policy: scheduled }],
    [workshopPath, { revision: "saved", kind: "mesh", policy: null }],
  ]);
  expect(new Headers(writes[0]?.init.headers).get("Content-Type")).toBe("application/json");
});

test("a named storage location can customize its inherited workshop rule without changing the workshop rule", async () => {
  const { host, requests, route } = mount();
  route("GET", locationPath, async () => Response.json(snapshot("nas", "workshop", scheduled)));
  const { form, choose, number, button, select } = await open();
  expect(within(select("Policy scope")).getByRole<HTMLOptionElement>("option", { name: "Archive" }).value).toBe("nas");
  choose("Policy scope", "nas");
  await form.findByRole("spinbutton", { name: "Minutes" });
  expect(form.getByRole("status", { name: "Policy source" }).getAttribute("data-source")).toBe("workshop");
  expect(number("Minutes").value).toBe("45");
  choose("Capture", "session");
  await host.updateComplete;
  choose("Retention", "progressive");
  await host.updateComplete;
  expect(form.queryByRole("spinbutton", { name: "Amount" })).toBeNull();
  choose("History display", "sessions");
  await form.findByRole("spinbutton", {
    name: "Minutes",
    description: "Sets the quiet period after the last edit and gap between history sessions.",
  });
  const policy = { ...scheduled, capture: "session", presentation: "sessions", retention: "progressive" };
  route("PUT", locationPath, async () => Response.json(snapshot("updated", "location", policy)));
  fireEvent.click(button(save));
  await form.findByRole("status", { name: "Policy saved." });
  const writes = requests.filter(({ method }) => method === "PUT");
  expect(writes.map(({ url, init }) => [url, body(init)])).toEqual([
    [locationPath, { revision: "nas", kind: "source", policy }],
  ]);
  choose("Policy scope", "");
  await host.updateComplete;
  expect((await form.findByRole<HTMLSelectElement>("combobox", { name: "Capture" })).value).toBe("manual");
});

test("switching projects cancels the original read and never renders its late answer", async () => {
  const { route, requests } = mount();
  const second = { id: "second-project", title: "Shelf hook", can_move: true };
  const pending = Promise.withResolvers<Response>();
  route("GET", libraryPath, async () => Response.json({ projects: [project, second], storage_configured: true }));
  route("GET", projectPath, () => pending.promise);
  route("GET", `${libraryPath}/second-project/revision-policies`, async () =>
    Response.json(snapshot("second", "project", scheduled)),
  );
  const { form, choose, select } = await open();
  choose("Policy scope", "project");
  await form.findByRole("option", { name: "Desk bracket · desk-bra" });
  choose("Project", project.id);
  await waitFor(() => expect(requests.map(({ url }) => url)).toContain(projectPath));
  choose("Project", second.id);
  await form.findByRole("spinbutton", { name: "Minutes" });
  expect(requests.find(({ url }) => url === projectPath)?.init.signal?.aborted).toBe(true);
  pending.resolve(Response.json(snapshot("old", "project", manual)));
  await pending.promise;
  expect(select("Capture").value).toBe("scheduled");
});

test("a session replacement closes the editor and withdraws the previous admin scope", async () => {
  const { route, useSession } = mount();
  route("GET", projectPath, async () => Response.json(snapshot("initial", "project", scheduled)));
  await projectEditor();
  await useSession(member);
  expect(screen.queryByRole("form", disclosure)).toBeNull();
  const { form } = await open();
  await form.findByRole("option", { name: "Desk bracket · desk-bra" });
  expect(form.queryByRole("combobox", { name: "Policy scope" })).toBeNull();
  expect(form.queryByRole("combobox", { name: "Capture" })).toBeNull();
});
