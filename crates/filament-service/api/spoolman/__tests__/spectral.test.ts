import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { Document, Spectral } from "@stoplight/spectral-core";
import { Yaml } from "@stoplight/spectral-parsers";
import { httpAndFileResolver } from "@stoplight/spectral-ref-resolver";
import ruleset from "../spectral.mjs";

// The ruleset is the ADR 0014 conventions as a lint. Each test breaks the real document one way
// and expects the rule for that convention, and only that rule, to say so.

const source = readFileSync(join(import.meta.dir, "..", "spoolman.yaml"), "utf8");

async function lint(text: string): Promise<string[]> {
  const spectral = new Spectral({ resolver: httpAndFileResolver });
  spectral.setRuleset(ruleset);
  const results = await spectral.run(new Document(text, Yaml, "spoolman.yaml"));
  return [...new Set(results.filter((result) => result.severity <= 1).map((result) => String(result.code)))].sort();
}

/** The document with `from` replaced by `to`, which must appear in it exactly once. */
function broken(from: string, to: string): string {
  expect(source.split(from)).toHaveLength(2);
  return source.replace(from, to);
}

describe("the Spoolman-compatible API's document", () => {
  test("meets every rule", async () => {
    expect(await lint(source)).toEqual([]);
  });

  test("describes the allowlist's 403 on every operation", async () => {
    const text = broken(
      `                $ref: "#/components/schemas/Spool"
              examples:
                spool:
                  $ref: "#/components/examples/spool"
        "299":
          $ref: "#/components/responses/SpoolEvent"
        "403":
          $ref: "#/components/responses/Refused"
`,
      `                $ref: "#/components/schemas/Spool"
              examples:
                spool:
                  $ref: "#/components/examples/spool"
        "299":
          $ref: "#/components/responses/SpoolEvent"
`,
    );
    expect(await lint(text)).toEqual(["spoolman-refused"]);
  });

  test("answers errors as Spoolman's message", async () => {
    const text = broken(
      `    NotFound:
      description: No spool has this number.
      content:
        application/json:
          schema:
            $ref: "#/components/schemas/Message"`,
      `    NotFound:
      description: No spool has this number.
      content:
        application/json:
          schema:
            $ref: "#/components/schemas/HTTPValidationError"`,
    );
    expect(await lint(text)).toEqual(["spoolman-messages"]);
  });

  test("gives every JSON body an example", async () => {
    const text = broken(
      `            examples:
              length:
                summary: Moonraker and OctoPrint-Spoolman report a length.
                value:
                  use_length: 1250.4
              weight:
                value:
                  use_weight: 5.3
`,
      "",
    );
    expect(await lint(text)).toEqual(["spoolman-examples"]);
  });

  test("leaves a missing value out of an answer", async () => {
    const text = broken(
      `        lot_nr:
          type: string
          maxLength: 64
        comment:
          type: string
          maxLength: 1024
        archived:`,
      `        lot_nr:
          type: [string, "null"]
          maxLength: 64
        comment:
          type: string
          maxLength: 1024
        archived:`,
    );
    expect(await lint(text)).toEqual(["spoolman-left-out"]);
  });

  test("lets a request take null, as Spoolman's does", async () => {
    expect(source).toContain('use_length:\n          type: [number, "null"]');
    expect(await lint(source)).toEqual([]);
  });

  test("says which ADR decides each difference", async () => {
    const text = broken("then a length can't be weighed (ADR 0014).", "then a length can't be weighed.");
    expect(await lint(text)).toEqual(["spoolman-differences-explained"]);
  });
});
