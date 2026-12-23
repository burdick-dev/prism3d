import { expect, test } from "bun:test";
import type { Access } from "@prism3d/shared/runtime";
import { canOperate } from "../access";
import { printer } from "./fixtures";

const admin: Access = { role: "admin", profile: "admin-fixture", version: 1 };
const member: Access = { role: "member", profile: "member-fixture", version: 1, printer_ids: ["allowed"] };

test("only Admin policy supplies access to an active observed job; a guest cannot operate a printer", () => {
  const active = printer({ id: "allowed", job_state: "printing" });
  expect(canOperate(admin, active)).toBe(true);
  expect(canOperate(member, active)).toBe(false);
  expect(canOperate({ role: "guest" }, { ...active, job_state: "standby" })).toBe(false);
});

test.each(["standby", "complete", "cancelled", "error"])(
  "Members may operate an idle %s printer within their grant",
  (job_state) => {
    const idle = printer({ id: "allowed", job_state });
    expect(canOperate(member, idle)).toBe(true);
    expect(canOperate(member, { ...idle, id: "other" })).toBe(false);
    expect(canOperate({ ...member, printer_ids: null }, { ...idle, id: "other" })).toBe(true);
    expect(canOperate(member, { ...idle, id: "presentation-id" }, idle.id)).toBe(true);
  },
);

test("no Member operation is offered with missing state or on an offline printer", () => {
  const idle = printer({ id: "allowed" });
  expect(canOperate(member, { ...idle, status: null })).toBe(false);
  expect(canOperate(member, { ...idle, status: "unavailable" })).toBe(false);
  expect(canOperate(member, { ...idle, job_state: null })).toBe(false);
  expect(canOperate(member, { ...idle, job_state: "paused" })).toBe(false);
});
