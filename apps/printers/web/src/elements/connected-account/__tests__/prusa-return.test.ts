import { expect, test } from "bun:test";
import { prusaReturn } from "../../../settings/prusa-notices";

test.each([
  "category=general&prusa=connected&prusa_id=fixture#connected-accounts",
  "category=projects&prusa=connected&prusa_id=fixture#community-accounts",
])("recognizes a connected return for the current and legacy settings routes", (route) => {
  expect(prusaReturn(new URL(`https://fixture.invalid/settings?${route}`))).toEqual({ id: "fixture" });
});

test.each([
  "category=general&prusa=connected#connected-accounts",
  "category=general&prusa=constructor#connected-accounts",
  "category=general&prusa=connected&prusa_id=fixture#community-accounts",
  "category=projects&category=general&prusa=connected&prusa_id=fixture#community-accounts",
  "category=general&prusa=connected&prusa_id=fixture&prusa_id=other#connected-accounts",
  "category=general&prusa=connected&prusa_id=fixture&prusa=cancelled#connected-accounts",
  "category=general&prusa=connected&prusa_id=fixture&community=connected#connected-accounts",
])("ignores connected returns with mismatched or ambiguous routing", (route) => {
  expect(prusaReturn(new URL(`https://fixture.invalid/settings?${route}`))).toEqual({});
});
