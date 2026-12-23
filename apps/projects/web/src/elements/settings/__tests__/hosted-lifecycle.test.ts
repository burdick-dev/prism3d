import { afterEach, expect, test } from "bun:test";
import { screen, waitFor, within } from "@testing-library/dom";
import {
  alertCode,
  brave,
  cleanup,
  click,
  discover,
  empty,
  place,
  row,
  searxng,
  settingsPath,
  tavily,
  testPath,
  typeValue,
} from "./fixture";

afterEach(cleanup);

const savedTavily = { ...tavily, has_api_key: true, connection_revision: "tavily-1", checked_at: 1_735_732_800 };
const both = { ...discover, providers: [searxng, brave, savedTavily] };

async function manageTavily() {
  click("Manage", within(await screen.findByRole("group", { name: "Tavily" })));
  return within(await screen.findByRole("dialog", { name: "Manage Tavily" }));
}

async function removeTavily() {
  click("Remove key", await manageTavily());
  return within(await screen.findByRole("dialog", { name: "Remove Tavily" }));
}

test("removing a hosted key requires confirmation and leaves the other connection and communities usable", async () => {
  const view = place();
  view.route("GET", settingsPath, Response.json(both));
  const pending = Promise.withResolvers<Response>();
  view.route("PUT", settingsPath, () => pending.promise);
  click("Cancel", await removeTavily());
  await view.tagged.updateComplete;
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(view.requests.filter(({ method }) => method !== "GET")).toEqual([]);

  const confirm = await removeTavily();
  click("Remove", confirm);
  try {
    await view.tagged.updateComplete;
    expect(confirm.getByRole("button", { name: "Remove" })).toHaveProperty("disabled", true);
    expect(confirm.getByRole("button", { name: "Cancel" })).toHaveProperty("disabled", true);
  } finally {
    view.route("GET", settingsPath, Response.json(discover));
    pending.resolve(empty(204));
  }

  await row("Tavily").findByRole("button", { name: "Add" });
  await waitFor(() => expect(row("Tavily").getByRole("button", { name: "Add" })).toHaveProperty("disabled", false));
  expect(row("Brave Search").getByRole("button", { name: "Manage" })).toHaveProperty("disabled", false);
  expect(screen.getByRole("button", { name: "Remove Model Club" })).toHaveProperty("disabled", false);
  expect(view.requests.filter(({ method }) => method !== "GET")).toEqual([
    {
      method: "PUT",
      url: settingsPath,
      body: { action: "remove_provider", provider: "tavily", connection_revision: "tavily-1" },
    },
  ]);
});

test("a removal conflict with an unread replacement cannot announce that the key was removed", async () => {
  const view = place();
  view.route("GET", settingsPath, Response.json(both));
  const confirm = await removeTavily();
  view.route("PUT", settingsPath, () => {
    view.route("GET", settingsPath, empty(503));
    return empty(409);
  });
  click("Remove", confirm);
  await waitFor(() => expect(screen.getByRole("alert").dataset["error"]).toBe("connection_changed_unread"));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByRole("button", { name: "Retry Discover settings" })).toHaveProperty("disabled", false);
  expect(screen.queryAllByRole("status").map((status) => status.dataset["state"])).not.toContainEqual(
    "remove_provider",
  );
  expect(row("Tavily").getByRole("button", { name: "Manage" })).toHaveProperty("disabled", true);
});

test("a conflicting key save discards the draft before the new saved key can be edited", async () => {
  const view = place();
  click("Add", within(await screen.findByRole("group", { name: "Tavily" })));
  const add = within(await screen.findByRole("dialog", { name: "Add Tavily" }));
  typeValue("API key", "stale-example", add);
  view.route("PUT", settingsPath, () => {
    view.route("GET", settingsPath, Response.json(both));
    return empty(409);
  });
  await view.tagged.updateComplete;
  click("Test and save", add);

  expect(await alertCode()).toBe("connection_changed");
  expect(screen.queryByRole("dialog")).toBeNull();
  click("Edit connection", await manageTavily());
  const edit = within(await screen.findByRole("dialog", { name: "Edit Tavily" }));
  click("Replace key", edit);
  expect(await edit.findByLabelText("API key")).toHaveProperty("value", "");
});

test("a migrated key has no checked time until its first check can be confirmed", async () => {
  const view = place();
  view.route("GET", settingsPath, Response.json({ ...both, providers: [brave, { ...savedTavily, checked_at: null }] }));
  const manage = await manageTavily();
  expect(manage.queryByRole("time")).toBeNull();
  view.route("POST", testPath, () => {
    view.route("GET", settingsPath, Response.json(both));
    return empty(204);
  });
  click("Test connection", manage);
  expect((await manage.findByRole("time")).getAttribute("datetime")).toBe("2025-01-01T12:00:00.000Z");
  expect(manage.getAllByRole("status").map((status) => status.dataset["state"])).toContainEqual("verified");
});

test("a positive check result does not overwrite a newer failure in the saved settings", async () => {
  const view = place();
  view.route("GET", settingsPath, Response.json(both));
  const manage = await manageTavily();
  const failure = {
    ...savedTavily,
    connection_error: "Fixture provider refused the search",
    checked_at: 1_735_732_860,
  };
  view.route("POST", testPath, () => {
    view.route("GET", settingsPath, Response.json({ ...both, providers: [searxng, brave, failure] }));
    return empty(204);
  });
  click("Test connection", manage);

  const alert = await manage.findByRole("alert");
  expect(alert.dataset["error"]).toBe("connection_failed");
  expect(manage.getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:01:00.000Z");
  expect(manage.getAllByRole("status").map((status) => status.dataset["state"])).toContainEqual("verified");
  expect(row("Brave Search").getByRole("time").getAttribute("datetime")).toBe("2023-11-14T22:13:20.000Z");
});

test("a replacement discovered on retry does not inherit the superseded check or failure", async () => {
  const view = place();
  view.route("GET", settingsPath, Response.json(both));
  const manage = await manageTavily();
  const failed = { ...savedTavily, connection_error: "Fixture provider failure" };
  view.route("POST", testPath, () => {
    view.route("GET", settingsPath, Response.json({ ...both, providers: [searxng, brave, failed] }));
    return empty(502);
  });
  click("Test connection", manage);
  expect((await manage.findByRole("alert")).dataset["error"]).toBe("connection_failed");

  const replacement = { ...savedTavily, connection_revision: "tavily-2", checked_at: null };
  view.route("POST", testPath, () => {
    view.route("GET", settingsPath, Response.json({ ...both, providers: [searxng, brave, replacement] }));
    return empty(409);
  });
  click("Test connection", manage);
  await waitFor(() => expect(screen.getByRole("alert").dataset["error"]).toBe("connection_changed"));
  expect(screen.queryByRole("dialog")).toBeNull();
  const current = await manageTavily();
  expect(current.queryByRole("time")).toBeNull();
  expect(current.queryByRole("alert")).toBeNull();
});

test("a community refresh clears only the replaced provider's failure even at the same checked second", async () => {
  const view = place();
  const failedBrave = { ...brave, connection_error: "Fixture Brave failure", checked_at: savedTavily.checked_at };
  const failedTavily = { ...savedTavily, connection_error: "Fixture Tavily failure" };
  view.route("GET", settingsPath, Response.json({ ...both, providers: [searxng, failedBrave, failedTavily] }));
  const manage = await manageTavily();
  expect(manage.getByRole("alert").dataset["error"]).toBe("connection_failed");
  click("Close", manage);
  await view.tagged.updateComplete;

  const reply = {
    ...both,
    providers: [searxng, failedBrave, { ...savedTavily, connection_revision: "tavily-2" }],
    communities: discover.communities.filter(({ custom }) => !custom),
  };
  view.route("PUT", settingsPath, () => {
    view.route("GET", settingsPath, Response.json(reply));
    return empty(204);
  });
  click("Remove Model Club");
  await waitFor(() => expect(Boolean(screen.queryByRole("button", { name: "Remove Model Club" }))).toBe(false));
  await waitFor(() => expect(row("Tavily").getByRole("button", { name: "Manage" })).toHaveProperty("disabled", false));
  const replacement = await manageTavily();
  expect(replacement.queryByRole("alert")).toBeNull();
  click("Close", replacement);
  await view.tagged.updateComplete;
  click("Manage", row("Brave Search"));
  const other = within(await screen.findByRole("dialog", { name: "Manage Brave Search" }));
  expect(other.getByRole("alert").dataset["error"]).toBe("connection_failed");
  expect(view.requests.find(({ method }) => method === "PUT")?.body).toEqual({
    action: "remove_community",
    domain: "models.example",
  });
});
