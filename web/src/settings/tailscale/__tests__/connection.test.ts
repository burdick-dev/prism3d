import { describe, expect, test } from "bun:test";
import { ago, type Connection, tailnetLine } from "../connection";

const now = Date.parse("2026-12-18T10:00:00Z");
const connection: Connection = {
  kind: "access_token",
  saved_at: "2026-12-18T09:00:00Z",
  tailnet: "example-tailnet.ts.net",
  read_at: "2026-12-18T09:58:00Z",
  read_failure: null,
  devices: 1,
};

describe("when the tailnet was read", () => {
  test("is said in minutes for the last hour, and as a date and time after", () => {
    expect(ago("2026-12-18T09:59:40Z", now)).toBe("just now");
    expect(ago("2026-12-18T09:59:00Z", now)).toBe("a minute ago");
    expect(ago("2026-12-18T09:15:00Z", now)).toBe("45 minutes ago");
    expect(ago("2026-12-17T16:12:00Z", now)).toMatch(/Dec 17/);
  });

  test("goes with the tailnet's name and its devices, or says it was not read yet", () => {
    expect(tailnetLine(connection, now)).toBe("example-tailnet.ts.net · 1 device · read 2 minutes ago");
    expect(tailnetLine({ ...connection, tailnet: null, read_at: null, devices: 0 }, now)).toBe(
      "Your tailnet · 0 devices · not read yet",
    );
  });
});
