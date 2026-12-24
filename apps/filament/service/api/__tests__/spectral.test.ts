import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { Document, Spectral } from "@stoplight/spectral-core";
import { Yaml } from "@stoplight/spectral-parsers";
import { httpAndFileResolver } from "@stoplight/spectral-ref-resolver";
import ruleset from "../spectral.mjs";

// The ruleset is the ADR 0021 conventions as a lint. Each test breaks the real document one way
// and expects the rule for that convention, and only a rule, to say so.

const source = readFileSync(join(import.meta.dir, "..", "v1.yaml"), "utf8");

async function lint(text: string): Promise<string[]> {
  const spectral = new Spectral({ resolver: httpAndFileResolver });
  spectral.setRuleset(ruleset);
  const results = await spectral.run(new Document(text, Yaml, "v1.yaml"));
  return [...new Set(results.filter((result) => result.severity <= 1).map((result) => String(result.code)))].sort();
}

/** The document with `from` replaced by `to`, which must appear in it exactly once. */
function broken(from: string, to: string): string {
  expect(source.split(from)).toHaveLength(2);
  return source.replace(from, to);
}

describe("the public filament API's document", () => {
  test("meets every rule", async () => {
    expect(await lint(source)).toEqual([]);
  });

  test("names a scope on every operation", async () => {
    const text = broken(
      "        - client: [spools:read]\n      parameters:\n        - $ref: \"#/components/parameters/Limit\"\n        - $ref: \"#/components/parameters/Cursor\"\n        - $ref: \"#/components/parameters/Units\"",
      "        - client: []\n      parameters:\n        - $ref: \"#/components/parameters/Limit\"\n        - $ref: \"#/components/parameters/Cursor\"\n        - $ref: \"#/components/parameters/Units\"",
    );
    expect(await lint(text)).toEqual(["prism3d-scoped"]);
  });

  test("describes every refusal", async () => {
    const text = broken(
      '                  $ref: "#/components/examples/SpoolList"\n        "401":\n          $ref: "#/components/responses/Unauthorized"\n        "403":\n          $ref: "#/components/responses/Forbidden"\n',
      '                  $ref: "#/components/examples/SpoolList"\n        "401":\n          $ref: "#/components/responses/Unauthorized"\n',
    );
    expect(await lint(text)).toEqual(["prism3d-refusals"]);
  });

  test("answers errors as problems, except at the token endpoint", async () => {
    const text = broken(
      '      description: The spool\'s state does not allow this, such as removing a spool still in stock.\n      content:\n        application/problem+json:',
      '      description: The spool\'s state does not allow this, such as removing a spool still in stock.\n      content:\n        application/json:',
    );
    expect(await lint(text)).toEqual(["prism3d-problem-errors"]);
  });

  test("gives every body an example, and checks it against its schema", async () => {
    const missing = broken('            examples:\n              left:\n                $ref: "#/components/examples/InStockRequest"\n', "");
    expect(await lint(missing)).toEqual(["oas3-unused-component", "prism3d-examples"]);
    const wrong = broken("        remaining: { value: 120, unit: g }", "        remaining: { value: 120, unit: grams }");
    expect(await lint(wrong)).toEqual(["oas3-valid-media-example"]);
  });

  test("asks no example of a label's image", async () => {
    const text = broken(
      "        application/pdf:\n          schema:\n            type: string\n            contentMediaType: application/pdf\n",
      "        application/pdf:\n          schema:\n            type: string\n            contentMediaType: application/pdf\n        application/problem+json:\n          schema:\n            $ref: \"#/components/schemas/Problem\"\n",
    );
    // A JSON body beside the images still needs one.
    expect(await lint(text)).toEqual(["prism3d-examples"]);
  });

  test("pages lists with a cursor", async () => {
    const text = broken(
      '        - $ref: "#/components/parameters/Cursor"\n        - $ref: "#/components/parameters/Units"\n        - name: state',
      '        - $ref: "#/components/parameters/Units"\n        - name: state',
    );
    expect(await lint(text)).toEqual(["prism3d-cursor-lists"]);
  });

  test("sends every property of an answer, even a nested one", async () => {
    const top = broken("[code, state, removed_at, filament", "[state, removed_at, filament");
    expect(await lint(top)).toEqual(["prism3d-every-property-present"]);
    const nested = broken("      required: [column, row, position]\n", "      required: [column, row]\n");
    expect(await lint(nested)).toEqual(["prism3d-every-property-present"]);
  });

  test("leaves a request's properties optional", async () => {
    const text = broken("      required: [remaining]\n", "");
    expect(await lint(text)).toEqual([]);
  });

  test("sends a measured value with its unit", async () => {
    const text = broken(
      "        spool_count:\n          description: How many spools are in the place now.\n          type: integer",
      "        spool_count:\n          description: How many spools are in the place now.\n          type: number",
    );
    expect(await lint(text)).toEqual(["prism3d-amounts"]);
  });

  test("names properties and parameters in snake_case", async () => {
    const property = broken(
      "      required: [column, row, position]\n      properties:\n        column:",
      "      required: [Column, row, position]\n      properties:\n        Column:",
    );
    // Its examples no longer match either, which the example check says too.
    expect(await lint(property)).toContain("prism3d-snake-case-properties");
    const parameter = broken("        - name: take_usage\n", "        - name: takeUsage\n");
    expect(await lint(parameter)).toEqual(["prism3d-snake-case-parameters"]);
  });
});
