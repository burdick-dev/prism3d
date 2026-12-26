import { expect, type Locator, type Page } from "@playwright/test";
import { checkComponent } from "./check";

interface Controls {
  readonly primary?: Locator;
  readonly secondary?: Locator;
  readonly text?: Locator;
  readonly field?: Locator;
  readonly checkbox?: Locator;
  readonly toggle?: Locator;
  readonly chip?: readonly [unselected: Locator, selected?: Locator];
  readonly badge?: Locator;
}

const controlParts = {
  Action: ["root", "label"],
  Field: ["root", "label", "input", "value"],
  Checkbox: ["root", "label", "box"],
  Toggle: ["root", "knob"],
};

async function states(page: Page, usage: string, name: keyof typeof controlParts, prefix: string, control: Locator) {
  const parts = {
    ...Object.fromEntries(controlParts[name].map((id) => [id, control])),
    ...(name === "Checkbox" && (await control.isChecked()) && { tick: control }),
  };
  const disabled = await control.isDisabled();
  for (const state of ["default", "focus", "disabled"]) {
    await control.evaluate((node, state) => {
      if (!(node instanceof HTMLElement)) throw new Error("Expected a control");
      node.blur();
      node.toggleAttribute("disabled", state === "disabled");
    }, state);
    if (state === "focus") {
      await page.keyboard.press("Shift");
      await control.focus();
      expect(await control.evaluate((node) => node.matches(":focus-visible"))).toBe(true);
    }
    await expect(control).toBeEnabled({ enabled: state !== "disabled" });
    const targets = state === "focus" ? { ...parts, focus: control } : parts;
    await checkComponent(page, usage, name, `${prefix}state=${state}`, targets);
  }
  await control.evaluate((node, disabled) => node.toggleAttribute("disabled", disabled), disabled);
}

async function selections(page: Page, usage: string, name: "Toggle" | "Checkbox", control: Locator) {
  const initial = await control.isChecked();
  for (const checked of [!initial, initial]) {
    await control.evaluate((node, checked) => {
      if (node instanceof HTMLInputElement) node.checked = checked;
      else node.setAttribute("aria-checked", String(checked));
    }, checked);
    await expect(control).toBeChecked({ checked });
    await states(page, usage, name, `checked=${checked}, `, control);
  }
}

export async function checkControls(page: Page, usage: string, controls: Controls) {
  for (const kind of ["primary", "secondary", "text"] as const) {
    const locator = controls[kind];
    if (locator) await states(page, usage, "Action", `kind=${kind}, `, locator);
  }
  if (controls.field) await states(page, usage, "Field", "", controls.field);
  if (controls.checkbox) await selections(page, usage, "Checkbox", controls.checkbox);
  if (controls.toggle) await selections(page, usage, "Toggle", controls.toggle);
  if (controls.chip) {
    const [idle, selected] = controls.chip;
    await checkComponent(page, usage, "Chip", "selected=false", { root: idle, label: idle });
    if (selected) await checkComponent(page, usage, "Chip", "selected=true", { root: selected, label: selected });
  }
  const root = controls.badge;
  if (root) await checkComponent(page, usage, "Badge", "kind=type", { root, label: root });
}
