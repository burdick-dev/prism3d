import { afterEach, expect, test } from "bun:test";
import { fireEvent } from "@testing-library/dom";
import { at, click, code, detail, enter, path, screen, spool, submit, waitFor, within } from "./fixture";

afterEach(() => {
  document.body.replaceChildren();
});

test("Print label focuses the card placed for this spool", async () => {
  await detail();
  const preview = await screen.findByRole("img", { name: "Library label preview" });
  const src = new URL(preview.getAttribute("src") ?? "", window.location.origin);
  expect(src.pathname).toBe(`/api/filament/labels/spools/${code}.png`);
  const fileType = screen.getByRole("combobox", { name: "File type" });
  await click("Print label");
  expect(document.activeElement).toBe(fileType);
});

test("weighing refreshes the placed label for the same spool without losing its chosen slots", async () => {
  const { api } = await detail();
  const select = await screen.findByRole("combobox", { name: "Slot 1" });
  fireEvent.change(select, { target: { value: "td" } });
  api.route(`POST ${path}/weight`, () => {
    const updated = {
      ...spool,
      remaining_grams: 600,
      history: [{ kind: "weighed", at, detail: { from: 640, to: 600 } }],
    };
    api.route(`GET ${path}`, { body: updated });
    return { body: updated };
  });
  const weigh = within(await screen.findByRole("form", { name: "Update weight" }));
  enter("Or set what is left", "600", weigh);
  submit("Save", weigh);
  await waitFor(() => {
    const url = new URL(
      screen.getByRole("img", { name: "Library label preview" }).getAttribute("src") ?? "",
      window.location.origin,
    );
    expect(url.searchParams.get("v")).toBe("1");
    expect(url.searchParams.get("slot1")).toBe("td");
  });
  expect(select).toHaveProperty("value", "td");
});
