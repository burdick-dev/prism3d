import { describe, expect, test } from "bun:test";
import { addressLine, addressRows } from "../addresses";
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
    expect(deviceLine({ ...device, online: true })).toBe("Linux · online now");
    expect(deviceLine(device)).toMatch(/^Linux · last seen Dec 17/);
    expect(deviceLine({ ...device, os: "macOS", last_seen: null })).toBe("macOS");
    expect(deviceLine({ ...device, os: "", last_seen: null })).toBe("Unknown system");
  });

  test("keep typed entries as rows of their own, and a gone device with addresses says it keeps them", () => {
    const typed = {
      id: "a1",
      network: "192.168.1.42",
      name: "Voron",
      created_at: "2026-12-18T09:00:00Z",
      last_request_at: null,
    };
    const gone = {
      ...typed,
      id: "t1",
      name: "mk4",
      network: "100.88.4.20",
      tailnet_device: "n2",
      device_gone_since: "2026-12-17T08:00:00Z",
    };
    const rows = addressRows([
      typed,
      gone,
      { ...gone, id: "t2", network: "fd7a::20", last_request_at: "2026-12-17T07:00:00Z" },
    ]);
    expect(rows.map((row) => row.label ?? row.name)).toEqual(["Voron", "mk4 · tailnet device"]);
    expect(rows[1].ids).toEqual(["t1", "t2"]);
    expect(rows[1].last_request_at).toBe("2026-12-17T07:00:00Z");
    expect(addressLine(rows[0])).toMatch(/^Added .* · no request yet$/);
    expect(addressLine(rows[1])).toMatch(/kept at its last addresses until you remove it$/);
  });
});
