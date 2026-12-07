import { describe, expect, mock, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { CardMenu } from "./card-menu";

function menu() {
  const onEdit = mock(() => {});
  const onRemove = mock(() => {});
  render(<CardMenu name="U1" onEdit={onEdit} onRemove={onRemove} />);
  return { onEdit, onRemove, trigger: screen.getByRole("button", { name: "Actions for U1" }) };
}

describe("the card menu", () => {
  test("opens to Edit and Remove", async () => {
    const user = userEvent.setup();
    const { trigger } = menu();
    await user.click(trigger);
    expect(trigger.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByRole("button", { name: "Edit printer" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Remove printer" })).toBeTruthy();
  });

  test("Escape closes it and returns focus to the button", async () => {
    const user = userEvent.setup();
    const { trigger } = menu();
    await user.click(trigger);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("button", { name: "Edit printer" })).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  test("choosing an action runs only that action, closes the menu, and keeps focus on the button", async () => {
    const user = userEvent.setup();
    const { onEdit, onRemove, trigger } = menu();
    await user.click(trigger);
    await user.click(screen.getByRole("button", { name: "Remove printer" }));
    expect(onRemove).toHaveBeenCalledTimes(1);
    expect(onEdit).not.toHaveBeenCalled();
    expect(screen.queryByRole("button", { name: "Edit printer" })).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });
});
