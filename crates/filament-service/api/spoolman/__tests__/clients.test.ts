import { describe, expect, test } from "bun:test";
import { readdirSync } from "node:fs";
import { join } from "node:path";
import { type Contract, misfits } from "../clients.ts";

// ADR 0014: "Tests drive the API with contracts written for each client from its source … Each
// contract lists the calls the client makes and the fields it reads." Here each contract is held
// against the document; the service's tests drive the same calls against the service.

const here = join(import.meta.dir, "..");
const source = await Bun.file(join(here, "spoolman.yaml")).text();
const document = () => Bun.YAML.parse(source);
const names = readdirSync(join(here, "clients")).filter((name) => name.endsWith(".yaml"));
const contracts: Record<string, Contract> = Object.fromEntries(
  await Promise.all(
    names.map(async (name) => [name, Bun.YAML.parse(await Bun.file(join(here, "clients", name)).text())]),
  ),
);
const moonraker = () => structuredClone(contracts["moonraker.yaml"]);
const octoprint = () => structuredClone(contracts["octoprint-spoolman.yaml"]);

describe("each client's contract", () => {
  test("covers each client ADR 0014 names, from pinned source", () => {
    expect(names.sort()).toEqual([
      "fluidd.yaml",
      "home-assistant.yaml",
      "mainsail.yaml",
      "moonraker.yaml",
      "octoprint-spoolman.yaml",
    ]);
    for (const contract of Object.values(contracts)) {
      expect(contract.source).toMatch(/^https:\/\/github\.com\/[^/]+\/[^/]+\/(blob|tree)\/[0-9a-f]{40}\//);
      expect(contract.read).toMatch(/^\d{4}-\d{2}-\d{2}$/);
      expect(contract.calls.length).toBeGreaterThan(0);
    }
  });

  test.each(names)("%s fits the document", (name) => {
    expect(misfits(document(), contracts[name])).toEqual([]);
  });
});

describe("holding a contract against the document", () => {
  test("names a call the document does not serve", () => {
    const contract = moonraker();
    contract.calls.push({ what: "Backs up", method: "post", path: "/backup", answers: {} });
    expect(misfits(document(), contract)).toEqual(["Moonraker: POST /backup is not served"]);
  });

  test("names a websocket on a path that has none", () => {
    const contract = moonraker();
    contract.calls[0].websocket = "/spool/{spool_id}/use";
    expect(misfits(document(), contract)).toEqual(["Moonraker: GET /spool/{spool_id}/use is not served"]);
    const spool = document();
    delete spool.paths["/spool"].get.responses["299"];
    expect(misfits(spool, moonraker())[0]).toBe("Moonraker: /spool is not a websocket");
  });

  test("names a body the document does not take", () => {
    const contract = moonraker();
    contract.calls[2].body = { use_length: "412", use_count: 1 };
    expect(misfits(document(), contract)).toEqual([
      "Moonraker PUT /spool/{spool_id}/use: sends use_length as string, not number or null",
      "Moonraker PUT /spool/{spool_id}/use: sends use_count, which is not taken",
    ]);
  });

  test("names an answer the document does not describe", () => {
    const contract = moonraker();
    contract.calls[1].answers["410"] = {};
    expect(misfits(document(), contract)).toEqual([
      "Moonraker GET /spool/{spool_id}: expects 410, which is not described",
    ]);
  });

  test("names a field the document does not answer", () => {
    const contract = moonraker();
    contract.calls[0].answers["299"].reads?.push("/payload/spool_code");
    expect(misfits(document(), contract)).toEqual(["Moonraker websocket /spool: 299 /payload/spool_code: no spool_code"]);
  });

  test("names a needed field that is not always sent", () => {
    const spool = document();
    spool.components.schemas.Filament.required = ["id", "registered", "diameter", "extra"];
    expect(misfits(spool, octoprint())).toEqual([
      "OctoPrint-Spoolman GET /spool: 200 /*/filament/density: density is not always sent",
    ]);
  });

  test("lets a read field be left out", () => {
    const spool = document();
    spool.components.schemas.Spool.required = spool.components.schemas.Spool.required.filter(
      (name: string) => name !== "used_weight",
    );
    expect(misfits(spool, moonraker())).toEqual([]);
    expect(misfits(spool, octoprint())).toEqual([
      "OctoPrint-Spoolman GET /spool: 200 /*/used_weight: used_weight is not always sent",
    ]);
  });

  test("reaches a templated path by a concrete one", () => {
    const contract = moonraker();
    contract.calls = [{ what: "Reads", method: "get", path: "/setting/currency", answers: { "200": { needs: ["/value"] } } }];
    expect(misfits(document(), contract)).toEqual([]);
    contract.calls[0].path = "/setting/currency/history";
    expect(misfits(document(), contract)).toEqual(["Moonraker: GET /setting/currency/history is not served"]);
  });

  test("matches literals exactly and requires a nonempty value for every path parameter", () => {
    const api = { paths: { "/v1.0+/{name}-{version}.json": { get: {} } } };
    const contract = moonraker();
    const check = (path: string) => {
      contract.calls = [{ what: "Reads", method: "get", path, answers: {} }];
      return misfits(api, contract);
    };
    expect(check("/v1.0+/a-b-c.json")).toEqual([]);
    for (const path of ["/v1.0+/-c.json", "/v1.0+/a-.json", "/v1.0+/a.json", "/v100+/a-b.json", "/v1.0+/a/b-c.json"]) {
      expect(check(path)).toEqual([`Moonraker: GET ${path} is not served`]);
    }
  });

  test("follows a field into any one of several answers", () => {
    const contract = moonraker();
    contract.calls = [{ what: "Watches", websocket: "/", answers: { "299": { reads: ["/payload/filament", "/payload/name"] } } }];
    expect(misfits(document(), contract)).toEqual([]);
    contract.calls[0].answers["299"].reads = ["/payload/spool_code"];
    expect(misfits(document(), contract)).toEqual(["Moonraker websocket /: 299 /payload/spool_code: no spool_code"]);
  });
});
