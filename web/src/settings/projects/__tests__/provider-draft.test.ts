import { expect, test } from "bun:test";
import { settings } from "../../../projects/__tests__/fixtures";
import { providerDraft } from "../provider-draft";

test("a working stored key can be tested, but saving still needs a new key", () => {
  const draft = providerDraft(settings, undefined, "   ");
  expect(draft.test).toEqual({ provider: "brave" });
  expect(draft.save).toBeUndefined();
});

test.each([
  ["unreadable key", { ...settings, key_needs_replacement: true }, undefined],
  ["different provider", settings, "another"],
  ["missing key", { ...settings, has_api_key: false }, undefined],
] as const)("the draft cannot reuse a saved key for a test with %s", (_, current, provider) => {
  const draft = providerDraft(current, provider, "");
  expect(draft.reuse).toBe(false);
  expect(draft.test).toBeUndefined();
  expect(draft.save).toBeUndefined();
});

test("a replacement is trimmed and belongs to the selected provider", () => {
  const current = { ...settings, key_needs_replacement: true };
  const draft = providerDraft(current, "another", "  new-example  ");
  expect(draft.test).toEqual({ provider: "another", key: "new-example" });
  expect(draft.save).toEqual({ action: "save_provider", provider: "another", api_key: "new-example" });
});

test.each([
  ["server cannot use credentials", { ...settings, credentials_available: false }, "brave"],
  ["unsupported provider", settings, "not-supported"],
] as const)("a new key cannot be used when the %s is selected", (_, current, provider) => {
  const draft = providerDraft(current, provider, "new-example");
  expect(draft.test).toBeUndefined();
  expect(draft.save).toBeUndefined();
});
