import { afterEach, expect, test } from "bun:test";
import { screen, waitFor } from "@testing-library/dom";
import { gib, gibInput, parseAge, parseGib } from "../units";
import {
  bucket,
  capacity,
  cleanup,
  click,
  data,
  enter,
  failed,
  local,
  open,
  path,
  radio,
  state,
  submit,
} from "./fixture";

afterEach(cleanup);

test("GiB editors preserve individual bytes beyond Number precision and enforce storage bounds", () => {
  for (const amount of ["0", "1", "1073741824", "9007199254740993", "9223372036854775807"]) {
    expect(parseGib(gibInput(amount))).toBe(amount);
  }
  expect(parseGib("0.5")).toBe("536870912");
  expect(parseGib("8589934592")).toBeUndefined();
  expect(parseGib("1e3")).toBeUndefined();
  expect(gib("1")).not.toBe(gib("0"));
  expect(parseAge("106752", false)).toBeUndefined();
  expect(parseAge("1.5", false)).toBeUndefined();
  expect(parseAge("60.125", true)).toBe("60.125");
});

test("the verified warning decision uses the exact admission budget even if display values coincide", async () => {
  const { api } = open();
  await click(local.name);
  const low = () => screen.getAllByRole("status").find((node) => node.dataset["health"])?.dataset["low"];
  expect(low()).toBe("true");
  const above = { ...capacity, available_bytes: "21474836481", low: false };
  expect(gib(above.available_bytes)).toBe(gib(capacity.available_bytes));
  api.route(`GET ${path}`, { body: { ...data, locations: [{ ...local, capacity: above }] } });
  await click("Check again");
  await waitFor(() => expect(low()).toBe("false"));
});

test.each(["1", "100"])(
  "percentage warning accepts inclusive endpoint %s, not fractions or out of range",
  async (valid) => {
    const { writes } = open();
    await click(local.name);
    await click("Edit warning");
    const field = await screen.findByLabelText<HTMLInputElement>("Warn at or below (%)");
    expect(field.value).toBe("20");
    for (const invalid of ["0", "1.25", "101", "-5"]) {
      enter("Warn at or below (%)", invalid);
      await submit("Save warning");
      await failed("percent");
      expect(document.activeElement).toBe(field);
      expect(field.getAttribute("aria-invalid")).toBe("true");
    }
    enter("Warn at or below (%)", valid);
    await submit("Save warning");
    await state("saved");
    expect(writes()).toEqual([
      { action: "warning", id: local.id, revision: "a", warning: { kind: "percent", value: Number(valid) } },
    ]);
  },
);

test("Off, fixed amount and percent stay separate; switching units does not reuse the other unit's amount", async () => {
  const { writes } = open();
  await click(bucket.name);
  await click("Edit warning");
  await screen.findByRole("radio", { name: "Off", checked: true });
  await radio("GiB");
  enter("Warn at or below (GiB)", "20");
  await radio("Percent");
  const percent = screen.getByLabelText<HTMLInputElement>("Warn at or below (%)");
  expect(percent.value).toBe("");
  enter("Warn at or below (%)", "20");
  await radio("Off");
  await submit("Save warning");
  await state("saved");
  expect(writes()).toEqual([{ action: "warning", id: bucket.id, revision: "b", warning: { kind: "off" } }]);
});

test.each([null, "0"])(
  "without a positive effective limit (%p), GiB stays available and Percent is disabled",
  async (limit) => {
    const unlimited = {
      ...capacity,
      quota_bytes: limit,
      admin_quota_bytes: null,
      warning: { kind: "bytes", value: "21474836480" },
      low: false,
    };
    const { writes } = open({ ...data, locations: [{ ...local, capacity: unlimited }] });
    await click(local.name);
    await click("Edit warning");
    const percent = await screen.findByRole<HTMLInputElement>("radio", { name: "Percent" });
    expect(percent.disabled).toBe(true);
    expect(screen.getByLabelText<HTMLInputElement>("Warn at or below (GiB)").value).toBe("20");
    enter("Warn at or below (GiB)", "-2");
    await submit("Save warning");
    await failed("bytes");
    enter("Warn at or below (GiB)", "0.5");
    await submit("Save warning");
    await state("saved");
    expect(writes()).toEqual([
      { action: "warning", id: local.id, revision: "a", warning: { kind: "bytes", value: "536870912" } },
    ]);
  },
);

test("an Admin quota is distinct from pending charges and cannot remove the last percent basis", async () => {
  const { writes } = open();
  await click(local.name);
  await click("Edit quota");
  expect((await screen.findByLabelText<HTMLInputElement>("Limit in GiB")).value).toBe("100");
  enter("Limit in GiB", "");
  await submit("Save quota");
  await failed("limit");
  enter("Limit in GiB", "0");
  await submit("Save quota");
  await failed("quota");
  enter("Limit in GiB", "40");
  await submit("Save quota");
  await state("saved");
  expect(writes()).toEqual([{ action: "quota", id: local.id, revision: "a", bytes: "42949672960" }]);
});

test("the deployment ceiling is not editable, and clearing the Admin quota submits null", async () => {
  const { writes } = open();
  await click(bucket.name);
  await click("Edit quota");
  expect((await screen.findByLabelText<HTMLInputElement>("Limit in GiB")).value).toBe("");
  enter("Limit in GiB", "101");
  await submit("Save quota");
  await failed("ceiling");
  enter("Limit in GiB", "");
  await submit("Save quota");
  await state("saved");
  expect(writes()).toEqual([{ action: "quota", id: bucket.id, revision: "b", bytes: null }]);
});
