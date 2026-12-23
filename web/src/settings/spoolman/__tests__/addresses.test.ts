import { describe, expect, test } from "bun:test";
import { addressRows } from "../addresses";

describe("allowlist rows", () => {
  test("a gone device keeps both addresses in its row without absorbing a typed entry with the same name", () => {
    const typed = {
      id: "a1",
      network: "192.168.1.42",
      name: "mk4",
      created_at: "2026-12-18T09:00:00Z",
      last_request_at: null,
    };
    const gone = {
      ...typed,
      id: "t1",
      network: "100.88.4.20",
      tailnet_device: "n2",
      device_gone_since: "2026-12-17T08:00:00Z",
    };
    const rows = addressRows([
      typed,
      gone,
      { ...gone, id: "t2", network: "fd7a::20", last_request_at: "2026-12-17T07:00:00Z" },
    ]);
    expect(rows).toEqual([
      { ...typed, ids: ["a1"] },
      expect.objectContaining({
        label: "mk4 · tailnet device",
        ids: ["t1", "t2"],
        network: "100.88.4.20, fd7a::20",
        tailnet_device: "n2",
        device_gone_since: "2026-12-17T08:00:00Z",
        last_request_at: "2026-12-17T07:00:00Z",
      }),
    ]);
  });

  test("a followed device uses its latest request even when a later row has older activity", () => {
    const followed = {
      id: "t1",
      network: "100.101.2.3",
      name: "voron",
      created_at: "2026-12-18T09:00:00Z",
      last_request_at: "2026-12-18T09:41:00Z",
      tailnet_device: "n1",
      device_gone_since: null,
    };
    const rows = addressRows([
      followed,
      { ...followed, id: "t2", network: "fd7a::3", last_request_at: "2026-12-18T09:05:00Z" },
    ]);
    expect(rows).toEqual([
      {
        ...followed,
        ids: ["t1", "t2"],
        label: "voron · tailnet device",
        network: "100.101.2.3, fd7a::3",
      },
    ]);
  });
});
