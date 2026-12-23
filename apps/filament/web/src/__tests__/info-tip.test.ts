import { afterEach, describe, expect, test } from "bun:test";
import { screen, waitFor } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { render } from "lit";
import { infoTip } from "../info-tip";

afterEach(() => document.body.replaceChildren());

async function tip() {
  const root = document.createElement("div");
  document.body.append(root);
  render(infoTip("What this is", "It explains the field.", "field-tip"), root);
  return screen.findByRole("button", { name: "What this is" });
}

const hidden = () => waitFor(() => expect(screen.queryByRole("tooltip")).toBeNull());

describe("an ⓘ tip", () => {
  test("a mouse shows it while over the button and hides it on leaving", async () => {
    const user = userEvent.setup();
    const button = await tip();
    await hidden();
    await user.hover(button);
    expect((await screen.findByRole("tooltip")).textContent).toBe("It explains the field.");
    await user.unhover(button);
    await hidden();
  });

  test("keyboard focus shows it, Escape hides it, and leaving the button forgets a tap", async () => {
    const user = userEvent.setup();
    const button = await tip();
    await user.tab();
    expect(document.activeElement).toBe(button);
    expect((await screen.findByRole("tooltip")).id).toBe(button.getAttribute("aria-describedby") ?? "");
    await user.keyboard("{Escape}");
    await hidden();
    await user.keyboard("{Enter}");
    expect(await screen.findByRole("tooltip")).toBeTruthy();
    await user.tab();
    await hidden();
  });

  test("a tap opens it and a second tap closes it, though the button keeps focus", async () => {
    const user = userEvent.setup();
    const button = await tip();
    await user.pointer({ keys: "[TouchA]", target: button });
    expect(await screen.findByRole("tooltip")).toBeTruthy();
    await user.pointer({ keys: "[TouchA]", target: button });
    await hidden();
    expect(document.activeElement).toBe(button);
  });
});
