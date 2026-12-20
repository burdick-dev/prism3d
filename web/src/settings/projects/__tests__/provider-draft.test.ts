import { expect, test } from "bun:test";
import { settings } from "../../../projects/__tests__/fixtures";
import { providerDraft } from "../provider-draft";

test("keeping the saved key tests without any key or settings write", () => {
  const draft = providerDraft(settings, undefined, "stale draft", false);
  expect(draft.keyMode).toBe("saved");
  expect(draft.submit).toEqual({ action: "test_saved", provider: "brave" });
});

test("starting replacement requires a nonblank key and cannot fall back to the saved one", () => {
  const draft = providerDraft(settings, undefined, "   ", true);
  expect(draft.keyMode).toBe("replace");
  expect(draft.submit).toBeUndefined();
});

test("the draft cannot submit an unreadable saved key", () => {
  const current = { ...settings, key_needs_replacement: true };
  expect(providerDraft(current, undefined, "", false).submit).toBeUndefined();
});

test("a replacement is trimmed and belongs to the selected provider", () => {
  const draft = providerDraft(settings, "another", "  new-example  ", false);
  expect(draft.keyMode).toBe("new");
  expect(draft.submit).toEqual({ action: "save_provider", provider: "another", api_key: "new-example" });
});

test.each([
  ["server cannot use credentials", { ...settings, credentials_available: false }, "brave"],
  ["unsupported provider", settings, "not-supported"],
] as const)("a new key cannot be used when the %s is selected", (_, current, provider) => {
  const draft = providerDraft(current, provider, "new-example", true);
  expect(draft.submit).toBeUndefined();
});
