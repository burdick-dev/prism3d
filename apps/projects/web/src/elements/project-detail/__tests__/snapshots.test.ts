import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { changes } from "../../../project-files/snapshot-changes";
import { cleanupProjectsFixture, member } from "../../../screen/__tests__/fixture";
import { element } from "../project-detail";
import { detail, fixture, project, setText, snapshot, summary, warehouse } from "./fixture";

afterEach(cleanupProjectsFixture);

test("a snapshot fragment focuses exactly that snapshot and distinguishes selected files and dependencies", async () => {
  const { ui } = fixture({
    path: "/library/bracket#snapshot-baseline",
    record: { ...project, can_move: false },
    routes: {
      [`GET ${warehouse}`]: { body: { snapshots: [summary] } },
      [`GET ${warehouse}/baseline`]: { body: snapshot },
    },
  });
  const view = within(await ui.findByRole("region", { name: "Snapshots" }));
  const title = await view.findByRole("heading", { name: "Baseline" });
  expect(document.activeElement === title).toBe(true);
  const saved = within(view.getByRole("region", { name: "Clamp" }));
  const dependencies = within(view.getByRole("region", { name: "Dependencies" }));
  expect(saved.getByRole("link", { name: "Download wide.obj, revision 2" }).getAttribute("href")).toBe(
    `${detail}/revisions/wide/original`,
  );
  expect(dependencies.getByRole("link", { name: "Download clip.obj, revision 1" }).getAttribute("href")).toBe(
    `${detail}/revisions/clip/original`,
  );
  expect(view.queryByRole("button", { name: "Restore as new project" })).toBeNull();
});

test("opening a snapshot for the wrong project withdraws all captured download links", async () => {
  const { ui } = fixture({
    path: "/library/bracket#snapshot-baseline",
    routes: {
      [`GET ${warehouse}`]: { body: { snapshots: [summary] } },
      [`GET ${warehouse}/baseline`]: { body: { ...snapshot, project_id: "other" } },
    },
  });
  const view = within(await ui.findByRole("region", { name: "Snapshots" }));
  expect((await view.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  expect(view.queryByRole("link", { name: "Download ZIP" })).toBeNull();
  expect(view.queryByRole("button", { name: "Restore as new project" })).toBeNull();
});

test("comparing to current files distinguishes a revised logical file from additions and removed models", async () => {
  const [original] = snapshot.files;
  if (!original) throw new Error("Missing saved file fixture");
  const { ui } = fixture({
    path: "/library/bracket#snapshot-baseline",
    routes: {
      [`GET ${warehouse}`]: { body: { snapshots: [summary] } },
      [`GET ${warehouse}/baseline`]: {
        body: {
          ...snapshot,
          models: [
            { id: "clamp", name: "Old clamp" },
            { id: "gone", name: "Removed model" },
          ],
          files: [original, { ...original, id: "retired", file_name: "retired.obj" }],
        },
      },
    },
  });
  const view = within(await ui.findByRole("region", { name: "Snapshots" }));
  const picker = await view.findByRole("combobox", { name: "Compare with" });
  fireEvent.change(picker, { target: { value: "current" } });
  await view.findByText("Changed model: Old clamp → Clamp");
  expect(view.getByText("Removed model: Removed model").tagName).toBe("LI");
  expect(view.getByText("Added model: Empty model").tagName).toBe("LI");
  expect(
    view.getByText("Changed: wide.obj, revision 2 · Old clamp → thin.obj, revision 3 · Clamp (revision, model renamed)")
      .tagName,
  ).toBe("LI");
  expect(view.getByText("Removed: retired.obj, revision 2 · Old clamp").tagName).toBe("LI");
  expect(view.getByText("Added: job.gcode, revision 1 · Project files").tagName).toBe("LI");
});

test("comparing identical saves is empty; reassigning an unchanged revision preserves its file identity", () => {
  expect(changes(snapshot, snapshot)).toEqual([]);
  const after = { models: snapshot.models, files: snapshot.files.map((file) => ({ ...file, model_id: null })) };
  expect(changes(snapshot, after)).toEqual([
    {
      id: "part",
      text: "Changed: wide.obj, revision 2 · Clamp → wide.obj, revision 2 · Project files (model assignment)",
    },
  ]);
});

test("a lost capture receipt pins the exact generation and draft across a detail remount", async () => {
  const { ui, root, route, sent, mount } = fixture({ routes: { [`GET ${warehouse}`]: { body: { snapshots: [] } } } });
  fireEvent.click(await ui.findByRole("button", { name: "Snapshots" }));
  const view = within(await ui.findByRole("region", { name: "Snapshots" }));
  const name = await view.findByRole<HTMLInputElement>("textbox", { name: "Snapshot name" });
  setText(name, "Baseline");
  await root.updateComplete;
  route(`POST ${warehouse}`, { status: 503 });
  fireEvent.click(view.getByRole("button", { name: "Create snapshot" }));
  expect((await view.findByRole("alert")).getAttribute("data-error")).toBe("unconfirmed");
  expect(name.disabled).toBe(true);
  root.remove();
  const returned = within(mount("projects-project-detail", element, { projectId: project.id }));
  fireEvent.click(await returned.findByRole("button", { name: "Snapshots" }));
  const reopened = within(await returned.findByRole("region", { name: "Snapshots" }));
  const pinned = await reopened.findByRole<HTMLInputElement>("textbox", { name: "Snapshot name" });
  expect(pinned.value).toBe("Baseline");
  expect(pinned.disabled).toBe(true);
  route(`POST ${warehouse}`, { status: 201, body: summary });
  route(`GET ${warehouse}`, { body: { snapshots: [summary] } });
  route(`GET ${warehouse}/baseline`, { body: snapshot });
  fireEvent.click(reopened.getByRole("button", { name: "Retry snapshot" }));
  await reopened.findByRole("heading", { name: "Baseline" });
  const requests = sent("POST", warehouse);
  expect(requests[0]?.body).toMatchObject({ generation: 7, name: "Baseline", release: false, description: null });
  expect(requests[1]?.body).toEqual(requests[0]?.body);
});

test("a replacement session never restores another profile's uncertain capture", async () => {
  const { ui, root, mount, sent, runtime } = fixture({
    routes: { [`GET ${warehouse}`]: { body: { snapshots: [] } }, [`POST ${warehouse}`]: { status: 503 } },
  });
  fireEvent.click(await ui.findByRole("button", { name: "Snapshots" }));
  const view = within(await ui.findByRole("region", { name: "Snapshots" }));
  setText(await view.findByRole("textbox", { name: "Snapshot name" }), "Private baseline");
  await root.updateComplete;
  fireEvent.click(view.getByRole("button", { name: "Create snapshot" }));
  expect((await view.findByRole("alert")).getAttribute("data-error")).toBe("unconfirmed");
  root.remove();

  runtime.setSession({
    epoch: 2,
    access: { ...member.access, role: "member", profile: "bob", version: 1, printer_ids: null },
  });
  const remount = within(mount("projects-project-detail", element, { projectId: project.id }));
  fireEvent.click(await remount.findByRole("button", { name: "Snapshots" }));
  expect((await remount.findByRole<HTMLInputElement>("textbox", { name: "Snapshot name" })).value).toBe("");
  expect(remount.queryByRole("button", { name: "Retry snapshot" })).toBeNull();
  expect(sent("POST", warehouse)).toHaveLength(1);
});

test("restoring a snapshot leaves the source open and offers only the confirmed new project", async () => {
  const { ui, root, sent, mount } = fixture({
    path: "/library/bracket#snapshot-baseline",
    routes: {
      [`GET ${warehouse}`]: { body: { snapshots: [summary] } },
      [`GET ${warehouse}/baseline`]: { body: snapshot },
      [`POST ${warehouse}/baseline/restore`]: { status: 201, body: { project_id: "restored" } },
    },
  });
  const view = within(await ui.findByRole("region", { name: "Snapshots" }));
  fireEvent.click(await view.findByRole("button", { name: "Restore as new project" }));
  const title = await view.findByRole("textbox", { name: "New project title" });
  setText(title, "Independent bracket");
  await root.updateComplete;
  fireEvent.click(view.getByRole("button", { name: "Confirm restore" }));
  expect((await view.findByRole("link", { name: "Open restored project" })).getAttribute("href")).toBe(
    "/library/restored",
  );
  expect(document.location.pathname).toBe("/library/bracket");
  expect(sent("POST", `${warehouse}/baseline/restore`)[0]?.body).toMatchObject({
    title: "Independent bracket",
    location_revision: "1",
  });
  root.remove();
  const returned = within(mount("projects-project-detail", element, { projectId: project.id }));
  expect((await returned.findByRole("link", { name: "Open restored project" })).getAttribute("href")).toBe(
    "/library/restored",
  );
  expect(sent("POST", `${warehouse}/baseline/restore`)).toHaveLength(1);
});

test("a release label is only shown after the server confirms it for the selected snapshot", async () => {
  const { ui, route } = fixture({
    path: "/library/bracket#snapshot-baseline",
    routes: {
      [`GET ${warehouse}`]: { body: { snapshots: [summary] } },
      [`GET ${warehouse}/baseline`]: { body: snapshot },
      [`PUT ${warehouse}/baseline/release`]: { body: { ...summary, id: "other", release: true } },
    },
  });
  const view = within(await ui.findByRole("region", { name: "Snapshots" }));
  fireEvent.click(await view.findByRole("button", { name: "Mark as release" }));
  expect((await view.findByRole("alert")).getAttribute("data-error")).toBe("release_unconfirmed");
  expect(view.queryByText("Release", { exact: true })).toBeNull();
  route(`PUT ${warehouse}/baseline/release`, () => {
    const labeled = { ...summary, release: true };
    route(`GET ${warehouse}`, { body: { snapshots: [labeled] } });
    route(`GET ${warehouse}/baseline`, { body: { ...snapshot, release: true } });
    return { body: labeled };
  });
  fireEvent.click(view.getByRole("button", { name: "Mark as release" }));
  await view.findByText("Release", { exact: true });
  expect(view.queryByRole("button", { name: "Mark as release" })).toBeNull();
});

test("a restore receipt that names the source is uncertain, and retry retains its original destination", async () => {
  const path = `${warehouse}/baseline/restore`;
  const { ui, root, sent, route } = fixture({
    path: "/library/bracket#snapshot-baseline",
    routes: {
      [`GET ${warehouse}`]: { body: { snapshots: [summary] } },
      [`GET ${warehouse}/baseline`]: { body: snapshot },
      [`POST ${path}`]: { status: 201, body: { project_id: "bracket" } },
    },
  });
  const view = within(await ui.findByRole("region", { name: "Snapshots" }));
  fireEvent.click(await view.findByRole("button", { name: "Restore as new project" }));
  const title = await view.findByRole<HTMLInputElement>("textbox", { name: "New project title" });
  setText(title, "Variant");
  await root.updateComplete;
  fireEvent.click(view.getByRole("button", { name: "Confirm restore" }));
  expect((await view.findByRole("alert")).getAttribute("data-error")).toBe("unconfirmed");
  expect(title.disabled).toBe(true);
  expect(view.queryByRole("link", { name: "Open restored project" })).toBeNull();
  route(`POST ${path}`, { status: 200, body: { project_id: "copy" } });
  fireEvent.click(view.getByRole("button", { name: "Retry restore" }));
  expect((await view.findByRole("link", { name: "Open restored project" })).getAttribute("href")).toBe("/library/copy");
  expect(sent("POST", path)[1]?.body).toEqual(sent("POST", path)[0]?.body);
  fireEvent.click(view.getByRole("button", { name: "Restore another copy" }));
  expect((await view.findByRole<HTMLInputElement>("textbox", { name: "New project title" })).value).toBe("");
});

test("a rejected capture stays blocked if the required readback fails", async () => {
  const { ui, root, route, sent } = fixture({
    routes: {
      [`GET ${warehouse}`]: { body: { snapshots: [] } },
      [`POST ${warehouse}`]: { status: 409 },
    },
  });
  fireEvent.click(await ui.findByRole("button", { name: "Snapshots" }));
  const view = within(await ui.findByRole("region", { name: "Snapshots" }));
  setText(await view.findByRole("textbox", { name: "Snapshot name" }), "Assembly");
  setText(view.getByRole("textbox", { name: "Snapshot notes" }), "Verified fit");
  fireEvent.click(view.getByRole("checkbox", { name: "Mark as release" }));
  await root.updateComplete;
  const save = view.getByRole<HTMLButtonElement>("button", { name: "Create snapshot" });
  fireEvent.click(save);
  expect((await view.findByRole("alert")).getAttribute("data-error")).toBe("rejected_409");
  expect(save.disabled).toBe(true);
  const load = view.getByRole("button", { name: "Reload files" });
  route(`GET ${detail}/files`, { status: 503 });
  fireEvent.click(load);
  await waitFor(() => expect(view.getByRole("button", { name: "Reload files" }).hasAttribute("disabled")).toBe(false));
  expect(view.getByRole<HTMLButtonElement>("button", { name: "Create snapshot" }).disabled).toBe(true);
  expect(sent("POST", warehouse)[0]?.body).toMatchObject({
    name: "Assembly",
    description: "Verified fit",
    release: true,
  });
});
