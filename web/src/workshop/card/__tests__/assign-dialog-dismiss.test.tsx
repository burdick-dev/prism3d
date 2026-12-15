import { describe, expect, test } from "bun:test";
import { fireEvent, screen } from "@testing-library/react";
import { open } from "./assign-dialog-open";

describe("dismissing the assign dialog", () => {
  test("keeps the dialog when a press inside it is released on the backdrop", async () => {
    const { dialog } = await open();
    fireEvent.mouseDown(await dialog.findByRole("radio", { name: /YEL01/ }));
    fireEvent.mouseUp(screen.getByRole("dialog"));
    fireEvent.click(screen.getByRole("dialog"));
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  test("closes without assigning on Escape or a click outside it", async () => {
    const { api, user, dialog } = await open();
    await dialog.findByRole("radio");
    fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
    expect(screen.queryByRole("dialog")).toBeNull();

    await user.click(await screen.findByRole("button", { name: "Assign a spool…" }));
    fireEvent.mouseDown(screen.getByRole("dialog"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(api.sent("PUT", "/api/filament/spools/YEL01/place")).toEqual([]);
  });
});
