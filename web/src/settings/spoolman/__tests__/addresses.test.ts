import { describe, expect, test } from "bun:test";
import { firstItems, nth } from "../../../__tests__/items";
import { addressLine, addressRows } from "../addresses";

describe("allowlist rows", () => {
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
    expect(nth(rows, 1).ids).toEqual(["t1", "t2"]);
    expect(nth(rows, 1).last_request_at).toBe("2026-12-17T07:00:00Z");
    expect(addressLine(nth(rows, 0))).toMatch(/^Added .* · no request yet$/);
    expect(addressLine(nth(rows, 1))).toMatch(/kept at its last addresses until you remove it$/);
  });

  test("say when a device's entry was last used, and when a typed entry was", () => {
    const followed = {
      id: "t1",
      network: "100.101.2.3",
      name: "voron",
      created_at: "2026-12-18T09:00:00Z",
      last_request_at: "2026-12-18T09:41:00Z",
      tailnet_device: "n1",
      device_gone_since: null,
    };
    const [row] = firstItems(addressRows([followed]), 1);
    expect(row.label).toBe("voron · tailnet device");
    expect(addressLine(row)).toMatch(/^Follows the tailnet device voron · last request /);
    expect(addressLine({ ...row, device_gone_since: "2026-12-17T08:00:00Z" })).toMatch(
      /kept at its last address until you remove it$/,
    );
    const [typed] = firstItems(addressRows([{ ...followed, tailnet_device: null, last_request_at: null }]), 1);
    expect(typed.label).toBeUndefined();
    expect(addressLine(typed)).toMatch(/^Added .* · no request yet$/);
  });
});
