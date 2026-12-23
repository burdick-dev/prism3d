import { expect, test } from "bun:test";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { enginesPath } from "../../__tests__/projects-fixtures";
import { getSearxngEngines, putSearxngEngines } from "../legacy/discover-api";

test("SearXNG settings distinguish an absent installation from an unsafe catalog with saved engines", async () => {
  const api = fakeApi({ [`GET ${enginesPath}`]: { status: 404 } });
  const { signal } = new AbortController();
  expect(await getSearxngEngines(signal)).toBeNull();
  const snapshot = { available: null, selected: ["example"] };
  api.route(`GET ${enginesPath}`, { body: snapshot });
  expect(await getSearxngEngines(signal)).toEqual(snapshot);
});

test("SearXNG can clear the profile with an empty list and rejects a failed write", async () => {
  const api = fakeApi({ [`PUT ${enginesPath}`]: { status: 204 } });
  await putSearxngEngines([]);
  expect(nth(api.sent("PUT", enginesPath), 0).body).toEqual({ engines: [] });
  api.route(`PUT ${enginesPath}`, { status: 422 });
  await expect(putSearxngEngines(["example"])).rejects.toThrow(/422/);
});
