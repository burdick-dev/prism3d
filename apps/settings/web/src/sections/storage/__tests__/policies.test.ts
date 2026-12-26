import { afterEach, expect, test } from "bun:test";
import { screen, waitFor } from "@testing-library/dom";
import {
  bucket,
  capacity,
  cleanup,
  click,
  data,
  enter,
  failed,
  local,
  mount,
  open,
  path,
  pick,
  policy,
  radio,
  state,
  submit,
} from "./fixture";

afterEach(cleanup);

test("Library invalidation updates the retained Storage visit and a review cannot send a newly blocked rule", async () => {
  const { api, element, settings, runtime, writes } = open();
  const invalidate = async () => {
    await runtime.mutate(
      {
        owner: { id: "projects" },
        record: () => ["storage", "settings"],
        write: async () => undefined,
        effects: (_, __, cache) => cache.invalidate(["storage", "admin"]),
      },
      undefined,
    );
  };
  await screen.findByRole("button", { name: "New projects" });
  element.settings = { ...settings, visible: false };
  await element.updateComplete;
  const changed = { ...data, projects: { default_id: bucket.id, revision: "latest" } };
  api.route(`GET ${path}`, { body: changed });
  await invalidate();
  element.settings = settings;
  await element.updateComplete;
  await click("New projects");
  await screen.findByRole("combobox", { name: "Destination" });
  pick("Destination", bucket.id);
  await element.updateComplete;
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Make default" }).disabled).toBe(true);
  await click("Cancel");
  await click(policy.name);
  await click("Edit policy");
  await submit("Review policy");
  await screen.findByRole("button", { name: "Save policy" });
  api.route(`GET ${path}`, { body: { ...changed, locations: [local, { ...bucket, health: "unavailable" }] } });
  await invalidate();
  await failed("unavailable");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Save policy" }).disabled).toBe(true);
  api.route(`GET ${path}`, { body: changed });
  await click("Check again");
  await state("checked");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Save policy" }).disabled).toBe(false);
  expect(writes()).toEqual([]);
});

test("standalone workshop suggestion prefills only new policies and never changes owner defaults", async () => {
  const { writes } = open(
    { ...data, projects: null, suggestion: { id: bucket.id, revision: "s4" } },
    { installed: [] },
  );
  await click("New policy");
  const initial = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Initial destination" });
  expect(initial.value).toBe(bucket.id);
  await click("Cancel");
  await click("New content");
  await screen.findByRole("region", { name: "Default for new content" });
  pick("Destination", local.id);
  await click("Make default");
  await state("saved");
  expect(writes()).toEqual([{ action: "suggest", id: local.id, revision: "s4" }]);
});

test("an unavailable suggestion never falls back to another owner’s default", async () => {
  const { writes } = open({ ...data, suggestion: { id: mount.id, revision: "s4" } });
  await click("New policy");
  const initial = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Initial destination" });
  expect(initial.value).toBe("");
  enter("Name", "Policy");
  await submit("Review policy");
  await failed("required");
  expect(writes()).toEqual([]);
});

test("a stale default edit cannot overwrite a newer Library decision", async () => {
  const { api, writes } = open();
  await click("New projects");
  await screen.findByRole("combobox", { name: "Destination" });
  pick("Destination", bucket.id);
  api.route(`PUT ${path}`, { status: 409 });
  await click("Make default");
  await failed("conflict");
  api.route(`GET ${path}`, { body: { ...data, projects: { default_id: bucket.id, revision: "new" } } });
  await click("Reload");
  await state("checked");
  await click("New projects");
  await screen.findByRole("combobox", { name: "Destination" });
  pick("Destination", local.id);
  api.route(`PUT ${path}`, { status: 204 });
  await click("Make default");
  await state("saved");
  expect(writes()[1]).toEqual({ action: "make_default", id: local.id, revision: "new" });
});

test("new projects default only offers verified destinations with budget and invalidates the Library caches", async () => {
  const full = { ...local, id: "full", name: "No budget", capacity: { ...capacity, available_bytes: "0" } };
  const { api, runtime, writes } = open({ ...data, locations: [local, mount, bucket, full] });
  const readers = ["settings", "destinations"].map((resource) => {
    const key = `storage/${resource}`;
    api.route(`GET /api/projects/${key}`, { body: [] });
    return runtime.watch(
      { owner: { id: "projects" }, key: ["storage", resource], read: ({ request }) => request(key) },
      () => {},
    );
  });
  try {
    await click("New projects");
    await screen.findByRole("combobox", { name: "Destination" });
    const unavailable = screen.getAllByRole<HTMLOptionElement>("option").filter((option) => option.disabled);
    expect(unavailable.map((option) => option.value)).toEqual([mount.id, full.id]);
    const submit = screen.getByRole<HTMLButtonElement>("button", { name: "Make default" });
    expect(submit.disabled).toBe(true);
    pick("Destination", local.id);
    await waitFor(() => expect(submit.disabled).toBe(true));
    pick("Destination", bucket.id);
    await waitFor(() => expect(submit.disabled).toBe(false));
    expect(writes()).toEqual([]);
    await click("Make default");
    await state("saved");
    expect(writes()).toEqual([{ action: "make_default", id: bucket.id, revision: "projects-2" }]);
    expect(api.sent("GET", "/api/projects/storage/destinations")).toHaveLength(2);
    expect(api.sent("GET", "/api/projects/storage/settings")).toHaveLength(2);
  } finally {
    for (const reader of readers) reader.unsubscribe();
  }
});

test("reviewing a new policy includes approval impact, never exposes private content and cannot start a move", async () => {
  const { writes } = open({ ...data, projects: { ...data.projects, details: "secret-file.3mf" } });
  await click("New policy");
  await screen.findByRole("radio", { name: "None", checked: true });
  enter("Name", "Keep local");
  pick("Initial destination", local.id);
  await submit("Review policy");
  const impact = await screen.findByRole("region", { name: "Review policy" });
  expect(screen.getByRole("region", { name: "Existing content" })).toBeTruthy();
  expect(impact.querySelector("[data-impact=approval]")?.textContent?.trim().length).toBeGreaterThan(0);
  expect(document.body.textContent).not.toContain("secret-file.3mf"); // allow-text-assert: no private project data
  expect(writes()).toEqual([]);
  await click("Back");
  expect((await screen.findByLabelText<HTMLInputElement>("Name")).value).toBe("Keep local");
  expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "Initial destination" }).value).toBe(local.id);
  await submit("Review policy");
  await click("Save policy");
  await state("saved");
  expect(writes()).toEqual([
    { action: "save_policy", id: null, revision: null, name: "Keep local", initial_id: local.id, transition: null },
  ]);
});

test("age requires another healthy destination and converts days to seconds before the explicit review", async () => {
  const { writes } = open();
  await click("New policy");
  await screen.findByLabelText("Name");
  enter("Name", "Delayed");
  pick("Initial destination", local.id);
  await radio("Age");
  pick("Move to", local.id);
  enter("At least this many days old", "14");
  await submit("Review policy");
  await failed("target");
  pick("Move to", bucket.id);
  enter("At least this many days old", "-1");
  await submit("Review policy");
  await failed("threshold");
  enter("At least this many days old", "14");
  await submit("Review policy");
  await click("Save policy");
  await state("saved");
  expect(writes()).toEqual([
    {
      action: "save_policy",
      id: null,
      revision: null,
      name: "Delayed",
      initial_id: local.id,
      transition: { destination_id: bucket.id, trigger: "age_seconds", value: "1209600" },
    },
  ]);
});

test("a change to remaining admission budget keeps the observed version, draft and exact byte threshold", async () => {
  const { writes } = open();
  await click(policy.name);
  await click("Edit policy");
  expect((await screen.findByLabelText<HTMLInputElement>("At least this many days old")).value).toBe("30");
  await radio("Remaining space");
  enter("Source budget at or below (GiB)", "12");
  await submit("Review policy");
  await click("Back");
  expect((await screen.findByLabelText<HTMLInputElement>("Source budget at or below (GiB)")).value).toBe("12");
  await submit("Review policy");
  await click("Save policy");
  await state("saved");
  expect(writes()).toEqual([
    {
      ...policy,
      action: "save_policy",
      transition: { destination_id: bucket.id, trigger: "available_bytes", value: "12884901888" },
    },
  ]);
});

test("an existing sub-day rule preserves fractional seconds across renaming and review", async () => {
  const transition = { destination_id: bucket.id, trigger: "age_seconds", value: "60.125" };
  const { writes } = open({ ...data, policies: [{ ...policy, transition }] });
  await click(policy.name);
  await click("Edit policy");
  expect((await screen.findByLabelText<HTMLInputElement>("At least this many seconds old")).value).toBe("60.125");
  expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "Move to" }).value).toBe(bucket.id);
  enter("Name", "Short rule");
  await submit("Review policy");
  await click("Save policy");
  await state("saved");
  expect(writes()).toEqual([{ ...policy, action: "save_policy", name: "Short rule", transition }]);
});

test("dropping a transition or removing a policy needs separate confirmation at the saved revision", async () => {
  const { writes } = open();
  await click(policy.name);
  await click("Edit policy");
  await radio("None");
  expect(screen.queryByRole("combobox", { name: "Move to" })).toBeNull();
  await submit("Review policy");
  await click("Save policy");
  await state("saved");
  await click(policy.name);
  await click("Remove policy");
  expect(writes()).toEqual([{ ...policy, action: "save_policy", transition: null }]);
  await click("Remove");
  await state("saved");
  expect(writes()[1]).toEqual({ action: "remove_policy", id: policy.id, revision: policy.revision });
});
