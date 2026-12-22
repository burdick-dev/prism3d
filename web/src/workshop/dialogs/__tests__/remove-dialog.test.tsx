import { describe, expect, mock, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { printer } from "../../__tests__/fixtures";
import { RemoveDialog } from "../remove-dialog";

// Escape and focus trapping are the browser's native dialog behavior; Playwright checks them.
describe("the remove dialog", () => {
  test("names the printer, says what removal does, and starts on Cancel", () => {
    render(
      <RemoveDialog printer={printer({ name: "Bench" })} notice={null} onCancel={() => {}} onConfirm={() => {}} />,
    );
    const dialog = screen.getByRole("alertdialog", { name: "Remove Bench?" });
    expect(document.getElementById(dialog.getAttribute("aria-describedby") ?? "")?.isConnected).toBe(true);
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));
  });

  test("Cancel and Remove call their own handlers", async () => {
    const user = userEvent.setup();
    const onCancel = mock(() => {});
    const onConfirm = mock(() => {});
    render(<RemoveDialog printer={printer()} notice={null} onCancel={onCancel} onConfirm={onConfirm} />);
    await user.click(screen.getByRole("button", { name: "Remove printer" }));
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  test("cannot be confirmed twice while removal runs", () => {
    render(<RemoveDialog printer={printer()} notice={null} busy onCancel={() => {}} onConfirm={() => {}} />);
    expect((screen.getByRole("button", { name: "Removing…" }) as HTMLButtonElement).disabled).toBe(true);
  });
});
