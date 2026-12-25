import { execFileSync } from "node:child_process";
import { expect } from "@playwright/test";
import { ownerSandbox } from "./owner-session";
import { required } from "./required";

interface Store {
  readonly volume: string;
  readonly file: string;
  readonly service: string;
  readonly database: string;
}

const host = { file: "host.sqlite3", service: "postgres", database: "prism3d" };
export const hosts = {
  printers: { ...host, volume: "prism3d_database" },
  filament: { ...host, service: "host-postgres", volume: "filament_database" },
  projects: { ...host, volume: "identity_database" },
};
export const machines = {
  volume: "prism3d_database",
  file: "machines.sqlite3",
  service: "machines-postgres",
  database: "machines",
};
export const filament = {
  volume: "filament_database",
  file: "filament.sqlite3",
  service: "postgres",
  database: "filament",
};
export const projects = {
  volume: "projects_storage",
  file: "projects.sqlite3",
  service: "projects-postgres",
  database: "projects",
};
export const storage = {
  volume: "projects_storage",
  file: "catalog.sqlite3",
  service: "storage-postgres",
  database: "storage",
};

function docker(args: string[], input = "") {
  return execFileSync("docker", args, { encoding: "utf8", input, timeout: 15_000 }).trim();
}

function container(project: string, service: string) {
  const format = "{{.Id}}\n{{json .Config.Labels}}";
  const [id, labels] = docker(["inspect", "--type", "container", "--format", format, `${project}-${service}-1`]).split(
    "\n",
  );
  expect(JSON.parse(required(labels, "Compose labels"))).toMatchObject({
    "com.docker.compose.project": project,
    "com.docker.compose.service": service,
  });
  return required(id, "sandbox container");
}

// Read the live WAL on the Docker host. Neither copy a moving database nor give
// the networked protocol fixture access to the owner's data.
function sqlite(project: string, store: Store, sql: string) {
  const volume = `${project}_${store.volume}`;
  const labels = docker(["volume", "inspect", "--format", "{{json .Labels}}", volume]);
  expect(JSON.parse(labels)).toMatchObject({
    "com.docker.compose.project": project,
    "com.docker.compose.volume": store.volume,
  });
  const reader = `import { Database } from "bun:sqlite";
    const db = new Database(Bun.argv.at(-1), { readonly: true });
    console.log(JSON.stringify(db.query(await Bun.stdin.text()).all()));`;
  return docker(
    [
      "run",
      "--rm",
      "-i",
      "--pull=missing",
      "--network=none",
      "--read-only",
      "--user=10001",
      "--mount",
      `type=volume,src=${volume},dst=/db,readonly,volume-nocopy`,
      "--entrypoint",
      "bun",
      "oven/bun:1.4.4@sha256:1d22548f177f4ff38e0c15baa3c2c46c6c2060ba2d1bc573bb4720b407548f1d",
      "-e",
      reader,
      `/db/${store.file}`,
    ],
    sql,
  );
}

function postgres(project: string, store: Store, sql: string) {
  const id = container(project, store.service);
  return docker(
    [
      "exec",
      "-i",
      "-e",
      "PGOPTIONS=-c default_transaction_read_only=on",
      id,
      "psql",
      "-XqAt",
      "-v",
      "ON_ERROR_STOP=1",
      "-U",
      store.database,
      "-d",
      store.database,
    ],
    `select coalesce(json_agg(records), '[]') from (${sql}) records;`,
  );
}

// Only fixed test queries go to the reader. Compare values from HTTP in
// Playwright, never by interpolating them into SQL.
export function ownerRows(store: Store, query: (uuid: (column: string) => string) => string): unknown {
  ownerSandbox();
  const project = required(process.env["COMPOSE_PROJECT_NAME"], "the disposable owner project");
  const engine = process.env["PRISM3D_E2E_ENGINE"];
  if (engine === "sqlite") {
    const sql = query((column) => `lower(hex(${column}))`);
    return JSON.parse(sqlite(project, store, sql));
  }
  if (engine === "postgres") {
    const sql = query((column) => `replace(${column}::text, '-', '')`);
    return JSON.parse(postgres(project, store, sql));
  }
  throw new Error("Select sqlite or postgres in the owner sandbox");
}
