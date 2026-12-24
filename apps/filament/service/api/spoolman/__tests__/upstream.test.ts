import { describe, expect, test } from "bun:test";
import { join } from "node:path";
import { differences } from "../upstream.ts";

// ADR 0014: "`/spoolman`'s description of each route it serves is compared with Spoolman's own
// OpenAPI for the release followed. Every difference is one this record lists." Each test below
// changes the document one way and expects the comparison to name it, unless it is marked.

const here = join(import.meta.dir, "..");
const source = await Bun.file(join(here, "spoolman.yaml")).text();
const ours = () => Bun.YAML.parse(source);
const theirs = await Bun.file(join(here, "upstream", "spoolman-0.27.1.json")).json();

describe("the Spoolman-compatible API's document", () => {
  test("follows the Spoolman release it names", () => {
    expect(ours().info["x-spoolman-release"]).toBe("0.27.1");
    expect(theirs.info.title).toBe("Spoolman REST API v1");
  });

  test("differs from Spoolman only where it says so", () => {
    expect(differences(ours(), theirs)).toEqual([]);
  });
});

describe("the comparison with Spoolman", () => {
  test("names a route Spoolman does not serve", () => {
    const document = ours();
    document.paths["/spool/{spool_id}/weigh"] = { put: document.paths["/spool/{spool_id}/use"].put };
    expect(differences(document, theirs)).toEqual(["PUT /spool/{spool_id}/weigh: Spoolman does not serve it"]);
  });

  test("names a parameter Spoolman does not take", () => {
    const document = ours();
    document.paths["/spool"].get.parameters.push({ name: "code", in: "query", schema: { type: "string" } });
    expect(differences(document, theirs)).toEqual(["GET /spool: takes code, which Spoolman does not"]);
  });

  test("names an answer Spoolman does not give, unless it is marked", () => {
    const document = ours();
    const use = document.paths["/spool/{spool_id}/use"].put;
    delete use.responses["409"]["x-differs"];
    expect(differences(document, theirs)).toEqual(["PUT /spool/{spool_id}/use 409: Spoolman does not answer it"]);
  });

  test("names a difference marked where there is none", () => {
    const document = ours();
    document.components.responses.NotFound["x-differs"] = "Not really (ADR 0014).";
    expect(differences(document, theirs)).toContain(
      "GET /spool/{spool_id} 404: marked x-differs, but Spoolman answers it",
    );
  });

  test("names an answer Spoolman gives that the document leaves out", () => {
    const document = ours();
    delete document.paths["/spool/{spool_id}"].get.responses["422"];
    expect(differences(document, theirs)).toEqual(["GET /spool/{spool_id}: does not answer 422"]);
  });

  test("names a property Spoolman does not have, and one it has that is left out", () => {
    const document = ours();
    const spool = document.components.schemas.Spool;
    spool.properties.code = { type: "string" };
    delete spool.properties.lot_nr;
    const found = differences(document, theirs);
    expect(found).toContain("GET /spool 200 application/json[]: has code, which Spoolman does not");
    expect(found).toContain("GET /spool 200 application/json[]: lacks lot_nr");
  });

  test("names a property of another type, in a nested schema", () => {
    const document = ours();
    document.components.schemas.Filament.properties.settings_bed_temp = { type: "string" };
    expect(differences(document, theirs)).toContain(
      "GET /spool 200 application/json[].filament.settings_bed_temp: is string, not integer",
    );
  });

  test("names a value Spoolman would not allow", () => {
    const document = ours();
    document.components.schemas.SpoolEvent.properties.type.enum.push("moved");
    expect(differences(document, theirs)).toContain(
      'GET /spool 299 application/json.type: allows values Spoolman does not: ["added","updated","deleted","moved"]',
    );
  });

  test("names a value Spoolman requires that the document does not", () => {
    const document = ours();
    document.components.schemas.Spool.required = ["id", "registered", "filament"];
    expect(differences(document, theirs)).toContain(
      "GET /spool 200 application/json[]: does not require used_weight, used_length, archived, extra",
    );
  });

  test("lets the document be narrower than Spoolman", () => {
    const document = ours();
    document.components.schemas.Spool.required.push("remaining_weight");
    document.components.schemas.SpoolEvent.properties.type.enum = ["updated"];
    expect(differences(document, theirs)).toEqual([]);
  });

  test("names a request body that takes what Spoolman does not", () => {
    const document = ours();
    document.components.schemas.SpoolUseParameters.properties.use_count = { type: "integer" };
    expect(differences(document, theirs)).toEqual([
      "PUT /spool/{spool_id}/use request application/json: has use_count, which Spoolman does not",
    ]);
  });
});
