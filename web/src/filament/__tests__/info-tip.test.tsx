import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { InfoTip } from "../info-tip";

function tip() {
  render(<InfoTip label="What this is" text="It explains the field." id="field-tip" />);
  return screen.getByRole("button", { name: "What this is" });
}

describe("an ⓘ tip", () => {
  test("a mouse shows it while over the button and hides it on leaving", async () => {
    const user = userEvent.setup();
    const button = tip();

    expect(screen.queryByRole("tooltip")).toBeNull();
    await user.hover(button);
    expect(screen.getByRole("tooltip").textContent).toBe("It explains the field.");
    await user.unhover(button);
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  test("keyboard focus shows it, Escape hides it, and leaving the button forgets a tap", async () => {
    const user = userEvent.setup();
    const button = tip();

    await user.tab();
    expect(document.activeElement).toBe(button);
    expect(screen.getByRole("tooltip").id).toBe(button.getAttribute("aria-describedby") ?? "");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("tooltip")).toBeNull();

    await user.keyboard("{Enter}");
    expect(screen.getByRole("tooltip")).toBeTruthy();
    await user.tab();
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  test("a tap opens it and a second tap closes it, though the button keeps focus", async () => {
    const user = userEvent.setup();
    const button = tip();

    await user.pointer({ keys: "[TouchA]", target: button });
    expect(screen.getByRole("tooltip")).toBeTruthy();
    await user.pointer({ keys: "[TouchA]", target: button });
    expect(screen.queryByRole("tooltip")).toBeNull();
    expect(document.activeElement).toBe(button);
  });
});
