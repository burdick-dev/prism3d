import { expect, type Locator } from "@playwright/test";

export async function expectSettingsCard(card: Locator, inset: number) {
  await expect(card).toHaveCSS("border-style", "solid");
  await expect(card).toHaveCSS("border-width", "1px");
  await expect(card).toHaveCSS("border-radius", "14px");
  await expect(card).toHaveCSS("padding", `${inset}px`);
  await expect(card).toHaveCSS("row-gap", "12px");
}

/** Check the rendered inset as well as the form: field wrappers can add a second frame. */
export async function expectSettingsEditor(card: Locator, field: Locator, inset: number) {
  await expect(field).toBeVisible();
  await expectSettingsCard(card, inset);
  await expect(field).toHaveCSS("border-style", "solid");
  await expect(field).toHaveCSS("border-width", "1px");
  const form = await field.evaluate((input: HTMLInputElement) => {
    if (!input.form) throw new Error("Expected an editable settings form");
    const { borderWidth, padding, borderRadius, backgroundColor, boxShadow, rowGap } = getComputedStyle(input.form);
    return { borderWidth, padding, borderRadius, backgroundColor, boxShadow, rowGap };
  });
  expect(form).toEqual({
    borderWidth: "0px",
    padding: "0px",
    borderRadius: "0px",
    backgroundColor: "rgba(0, 0, 0, 0)",
    boxShadow: "none",
    rowGap: "12px",
  });
  const outer = await card.boundingBox();
  const inner = await field.boundingBox();
  if (!outer || !inner) throw new Error("Expected visible card and input");
  expect(inner.x - outer.x).toBeCloseTo(inset + 1);
  expect(outer.width - inner.width).toBeCloseTo(2 * (inset + 1));
  expect(await card.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
}
