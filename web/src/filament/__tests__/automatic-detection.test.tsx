import { expect, test } from "bun:test";
import { screen, waitFor } from "@testing-library/react";
import { active, base, button, config, dryer, field, findButton, openDryer, selfHosted } from "./automatic-fixtures";

async function manage(data = {}) {
  const opened = openDryer(data, "admin", selfHosted);
  await opened.user.click(await findButton("Manage"));
  await opened.user.click(await findButton(/Automatic detection · /));
  return opened;
}

test("Admin configures the linked meter by keyboard in standalone Filament, then turns off detection explicitly", async () => {
  const { api, user } = await manage();
  expect(screen.getByText(/Dryer plug · power in watts/)).toBeTruthy();
  await user.click(button("Turn on detection"));
  const watts = field("Start at or above (W)");
  expect(watts.value).toBe("");
  await user.click(button("Save detection"));
  expect(screen.getAllByRole("alert")).toHaveLength(4);
  expect(watts.getAttribute("aria-invalid")).toBe("true");
  await user.type(watts, "52.5");
  await user.tab();
  expect(document.activeElement).toBe(field("Confirm start after (seconds)"));
  await user.keyboard("120");
  await user.tab();
  expect(document.activeElement).toBe(field("Standby at or below (W)"));
  await user.keyboard("5");
  await user.tab();
  expect(document.activeElement).toBe(field("Confirm finish after (seconds)"));
  await user.keyboard("900");
  api.route(`PUT ${base}`, ({ body }) => {
    api.route(`GET ${base}`, { body: { ...dryer, config: body } });
    return { status: 204 };
  });
  await user.keyboard("{Enter}");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(api.sent("PUT", base)[0]?.body).toEqual({ ...config, start_watts: 52.5 });
  expect(document.activeElement).toBe(button("Manage"));
  await user.click(button("Manage"));
  await user.click(await findButton("Automatic detection · On"));
  expect(field("Start at or above (W)").value).toBe("52.5");
  await user.click(button("Turn off detection"));
  await user.click(button("Cancel"));
  expect(api.sent("DELETE", base)).toHaveLength(0);
  await user.click(button("Turn off detection"));
  api.route(`DELETE ${base}`, () => {
    api.route(`GET ${base}`, { body: dryer });
    return { status: 204 };
  });
  await user.click(button("Turn off detection"));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await user.click(button("Manage"));
  expect(await findButton("Automatic detection · Off")).toBeTruthy();
});

test("without a power meter, setup points to General settings instead of enabling detection", async () => {
  const { user } = await manage({ power_linked: false, meter_name: null });
  expect(screen.getByRole("link", { name: /Settings → General → Home Assistant/ })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Turn on detection" })).toBeNull();
  await user.click(button("Close"));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("detection validates thresholds and confirmation windows before sending; refusals preserve drafts", async () => {
  const { api, user } = await manage({ config });
  const standby = field("Standby at or below (W)");
  const seconds = field("Confirm finish after (seconds)");
  const set = async (input: HTMLInputElement, text: string) => {
    await user.clear(input);
    await user.type(input, text);
  };
  await set(standby, "40");
  await user.click(button("Save detection"));
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("standby_watts");
  expect(standby.getAttribute("aria-invalid")).toBe("true");
  await set(standby, "0");
  await set(seconds, "1.5");
  await user.click(button("Save detection"));
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("stop_seconds");
  expect(seconds.getAttribute("aria-invalid")).toBe("true");
  expect(api.sent("PUT", base)).toHaveLength(0);
  await set(seconds, "86400");
  api.route(`PUT ${base}`, { status: 422, body: { error: "Check this meter." } });
  await user.click(button("Save detection"));
  expect(await screen.findByText("Check this meter.")).toBeTruthy();
  expect(seconds.value).toBe("86400");
  await user.click(button("Cancel"));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("an active run blocks Admin configuration including a draft opened before detection", async () => {
  const { user, api, changed } = await manage({ config });
  api.route(`GET ${base}`, { body: { ...dryer, config, sessions: [active] } });
  await changed();
  await screen.findByText(/settings cannot be changed/i);
  expect(screen.queryByRole("button", { name: "Save detection" })).toBeNull();
  await user.click(button("Close"));
  await user.click(button("Manage"));
  await user.click(button("Automatic detection · On"));
  expect(screen.getByText("40")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Turn off detection" })).toBeNull();
  await user.click(button("Close"));
});

test("Manage keeps moves and manual drying separate when automatic detection is disabled", async () => {
  const { user } = openDryer({}, "admin");
  await user.click(await findButton("Manage"));
  await user.click(await findButton("Move a spool here"));
  expect(await screen.findByRole("dialog", { name: "Add a spool to Sunlu dryer" })).toBeTruthy();
  await user.click(button("Cancel"));
  await user.click(button("Manage"));
  await user.click(button("Record drying"));
  expect(screen.getByRole("dialog", { name: "Record drying" })).toBeTruthy();
  await user.click(button("Cancel"));
});

test("while meter and inventory lookups fail, Manage still offers manual recording", async () => {
  const { api, user } = openDryer({}, "admin");
  api.route(`GET ${base}`, { status: 500 });
  api.route("GET /api/filament/places", { status: 500 });
  await user.click(await findButton("Manage"));
  await screen.findByText(/Detection settings could not be read/);
  await screen.findByText(/Spools could not be read/);
  expect(button("Move a spool here")).toHaveProperty("disabled", true);
  expect(button("Record drying")).toHaveProperty("disabled", false);
});

test("a configuration conflict refreshes the active session instead of retrying the write", async () => {
  const { api, user } = await manage({ config });
  api.route(`PUT ${base}`, () => {
    api.route(`GET ${base}`, { body: { ...dryer, config, sessions: [active] } });
    return { status: 409 };
  });
  await user.click(button("Save detection"));
  await screen.findByText(/settings cannot be changed/i);
  expect(screen.queryByRole("button", { name: "Save detection" })).toBeNull();
  await user.click(button("Close"));
  expect(button("View session")).toBeTruthy();
});
