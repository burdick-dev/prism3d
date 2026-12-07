import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { genericModel, u1Model } from "../../__tests__/fixtures";
import { ModelPicker } from "../model-picker";

/** Renders the picker in a form and returns what the form would post as `model`. */
function inForm(initial?: string) {
  render(
    <form>
      <ModelPicker models={[u1Model, genericModel]} initial={initial} />
      <button type="button">elsewhere</button>
    </form>,
  );
  return () => new FormData(screen.getByRole("combobox").closest("form") as HTMLFormElement).get("model");
}

describe("the model picker", () => {
  test("posts the first model until another is chosen, and keeps a chosen one", () => {
    expect(inForm()()).toBe("snapmaker-u1");
  });

  test("keeps the model a printer already has", () => {
    expect(inForm("other-moonraker")()).toBe("other-moonraker");
  });

  test("arrow keys move through the models, Enter picks one, and focus stays on the field", async () => {
    const user = userEvent.setup();
    const posted = inForm();
    const combobox = screen.getByRole("combobox", { name: "Model" });
    combobox.focus();
    await user.keyboard("{ArrowDown}");
    expect(screen.getAllByRole("option")).toHaveLength(2);
    await user.keyboard("{ArrowDown}{Enter}");
    expect(posted()).toBe("other-moonraker");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(document.activeElement).toBe(combobox);
  });

  test("announces the option the arrow keys are on", async () => {
    const user = userEvent.setup();
    inForm();
    const combobox = screen.getByRole("combobox");
    combobox.focus();
    await user.keyboard("{ArrowDown}{ArrowUp}");
    const active = document.getElementById(combobox.getAttribute("aria-activedescendant") ?? "");
    expect(active?.textContent).toContain("Other Moonraker printer");
  });

  test("Escape closes the list without changing the model", async () => {
    const user = userEvent.setup();
    const posted = inForm();
    screen.getByRole("combobox").focus();
    await user.keyboard("{ArrowDown}{ArrowDown}{Escape}");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(posted()).toBe("snapmaker-u1");
  });

  test("a click picks a model, and leaving the field closes the list", async () => {
    const user = userEvent.setup();
    const posted = inForm();
    await user.click(screen.getByRole("combobox"));
    await user.click(screen.getByRole("option", { name: /Other Moonraker printer/ }));
    expect(posted()).toBe("other-moonraker");
    await user.click(screen.getByRole("combobox"));
    await user.click(screen.getByRole("button", { name: "elsewhere" }));
    expect(screen.queryByRole("listbox")).toBeNull();
  });
});
