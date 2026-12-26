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

export async function pointerStates(control: Locator, check: (state: "hover" | "pressed") => Promise<void>) {
  const { mouse } = control.page();
  await control.hover();
  expect(await control.evaluate((node) => node.matches(":hover:not(:active)"))).toBe(true);
  await check("hover");
  await mouse.down();
  try {
    expect(await control.evaluate((node) => node.matches(":hover:active"))).toBe(true);
    await check("pressed");
  } finally {
    // Release outside the viewport, not on a submit button or a checkbox's wrapping label.
    await mouse.move(-1, -1);
    await mouse.up();
  }
}

async function states(page: Page, usage: string, name: keyof typeof controlParts, prefix: string, control: Locator) {
  const parts = {
    ...Object.fromEntries(controlParts[name].map((id) => [id, control])),
    ...(name === "Checkbox" && (await control.isChecked()) && { tick: control }),
  };
  const disabled = await control.isDisabled();
  const check = async (state: "default" | "hover" | "pressed" | "focus" | "disabled") => {
    if (name === "Field" && state === "pressed") {
      expect(await control.evaluate((node) => node.matches(":focus-visible"))).toBe(true);
    }
    const targets = state === "focus" ? { ...parts, focus: control } : parts;
    await checkComponent(page, usage, name, `${prefix}state=${state}`, targets);
  };
  try {
    await control.blur();
    await control.evaluate((node) => node.removeAttribute("disabled"));
    await expect(control).toBeEnabled();
    await check("default");
    await pointerStates(control, check);

    await control.blur();
    await page.keyboard.press("Shift");
    await control.focus();
    expect(await control.evaluate((node) => node.matches(":focus-visible:not(:hover)"))).toBe(true);
    await check("focus");

    await control.blur();
    await control.evaluate((node) => node.setAttribute("disabled", ""));
    await expect(control).toBeDisabled();
    await check("disabled");
  } finally {
    await control.evaluate((node, disabled) => node.toggleAttribute("disabled", disabled), disabled);
  }
}

async function selections(page: Page, usage: string, name: "Toggle" | "Checkbox", control: Locator) {
  const initial = await control.isChecked();
  const select = (checked: boolean) =>
    control.evaluate((node, checked) => {
      if (node instanceof HTMLInputElement) node.checked = checked;
      else node.setAttribute("aria-checked", String(checked));
    }, checked);
  try {
    for (const checked of [!initial, initial]) {
      await select(checked);
      await expect(control).toBeChecked({ checked });
      await states(page, usage, name, `checked=${checked}, `, control);
      await expect(control).toBeChecked({ checked });
    }
  } finally {
    await select(initial);
  }
}

export async function checkControls(page: Page, usage: string, controls: Controls) {
  // A preceding click (e.g. opening an editor) may have left the pointer over a control.
  await page.mouse.move(-1, -1);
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
