import { expect, test } from "bun:test";
import { authorization, printerChecks, printerDiscovery } from "../../../settings/prusa-responses";
import { connection, discovery, printer } from "./fixture";

const allowed = "https://mcp.prusa3d.com/authorize?state=test%2Fstate";

test("authorization accepts the literal HTTPS provider endpoint with its exact query", async () => {
  expect(await authorization(Response.json({ authorization_url: allowed }))).toBe(allowed);
});

test.each([
  "http://mcp.prusa3d.com/authorize?state=test",
  "https://mcp.prusa3d.com.example/authorize?state=test",
  "https://user@mcp.prusa3d.com/authorize?state=test",
  "https://mcp.prusa3d.com:443/authorize?state=test",
  "https://mcp.prusa3d.com/other/../authorize?state=test",
  `${allowed}#fragment`,
  `${allowed}%XZ`,
  null,
])("authorization refuses a URL that does not match the endpoint contract (%s)", async (authorization_url) => {
  await expect(authorization(Response.json({ authorization_url }))).rejects.toMatchObject({ status: 200 });
});

test.each([
  { printers: [printer, printer] },
  { printers: [{ ...printer, already_added: "false" }] },
  { printers: [{ ...printer, id: "" }] },
  { printers: [{ ...printer, organization_id: " " }] },
])("discovery rejects malformed or duplicate printers (%j)", async ({ printers }) => {
  await expect(printerDiscovery(discovery(printers))).rejects.toMatchObject({ status: 200 });
});

const key = { id: printer.id, organization_id: printer.organization_id };
const passed = { ...key, status: "passed", proof: "test-proof" };
const link = { local_id: connection.id, local_name: "Bench XL" };

test.each([
  { result: [] },
  { result: [{ ...passed, organization_id: "unexpected" }] },
  { result: [{ ...key, status: "passed" }] },
  { result: [{ ...key, status: "ok" }] },
  { result: [{ ...passed, ...link, proof: " " }] },
  { result: [{ ...passed, local_id: link.local_id }] },
  { result: [{ ...passed, local_name: link.local_name }] },
  { result: [{ ...passed, ...link, local_id: "not-an-id" }] },
  { result: [{ ...passed, ...link, local_id: [link.local_id] }] },
  { result: [{ ...passed, ...link, local_name: " " }] },
  { result: [{ ...passed, ...link, local_name: {} }] },
  { result: [{ ...passed, local_id: null, local_name: null }] },
  { result: [{ ...key, ...link, status: "offline" }] },
])(
  "test results must match the selected printer and contain a valid proof and optional complete link (%j)",
  async ({ result }) => {
    await expect(printerChecks(Response.json({ results: result }), [printer])).rejects.toMatchObject({ status: 200 });
  },
);
