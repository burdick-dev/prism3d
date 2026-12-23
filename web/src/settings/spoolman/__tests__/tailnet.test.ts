import { describe, expect, test } from "bun:test";
import { type Device, deviceLine } from "../tailnet";

const device: Device = {
  id: "n1",
  name: "voron",
  os: "linux",
  addresses: ["100.101.2.3"],
  online: false,
  last_seen: "2026-12-17T09:41:00Z",
  listed_as: null,
};

describe("tailnet devices in the allowlist", () => {
  test("say their system and whether they are online, or when last seen", () => {
    const lastSeen = new Date(2026, 11, 17, 9, 41);
    const date = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", year: "numeric" });
    expect(deviceLine({ ...device, online: true })).toBe("Linux · online now");
    const seen = deviceLine({ ...device, last_seen: lastSeen.toISOString() });
    expect(seen).toBe(`Linux · last seen ${date.format(lastSeen)}`);
    expect(deviceLine({ ...device, os: "macOS", last_seen: null })).toBe("macOS");
    expect(deviceLine({ ...device, os: "", last_seen: null })).toBe("Unknown system");
  });
});
