import { execFileSync } from "node:child_process";
import { expect } from "@playwright/test";
import { composedSandbox, reducedSandbox } from "./composed-sandbox";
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

const workshop = [
  [hosts.printers, "profiles"],
  [machines, "printers"],
  [{ ...filament, volume: "prism3d_database", service: "filament-postgres" }, "spools"],
  [
    { volume: "prism3d_database", file: "production.sqlite3", service: "production-postgres", database: "production" },
    "submissions",
  ],
  [projects, "projects"],
  [storage, "storage_locations"],
] as const;

function checkLayout(project: string, installed: Store[], postgresStores: Set<Store>) {
  const services = docker([
    "ps",
    "--all",
    "--filter",
    `label=com.docker.compose.project=${project}`,
    "--format",
    '{{.Label "com.docker.compose.service"}}',
  ]).split("\n");
  expect(services.filter((service) => service.includes("postgres")).sort()).toEqual(
    [...postgresStores].map((store) => store.service).sort(),
  );
  expect(services.includes("projects")).toBe(installed.includes(projects));
  for (const service of ["workshop-schema", "prism3d", "projects"]) {
    if (service === "projects" && !installed.includes(projects)) continue;
    const volume = service === "projects" ? "projects_storage" : "prism3d_database";
    const stores = installed.filter((store) => store.volume === volume);
    checkService(container(project, service), service, stores, postgresStores);
  }
}

function checkService(id: string, service: string, stores: Store[], postgresStores: Set<Store>) {
  // Only omission profiles may explicitly clear Production's URL. Never print environment values.
  const names = stores.some((store) => store.database === "production")
    ? '{{range .Config.Env}}{{println (index (split . "=") 0)}}{{end}}'
    : '{{range .Config.Env}}{{if ne . "PRISM3D_PRODUCTION_DATABASE_URL="}}{{println (index (split . "=") 0)}}{{end}}{{end}}';
  const keys = docker(["inspect", "--format", names, id]).split("\n");
  const remote = stores.filter((store) => postgresStores.has(store));
  const urls = remote.map(({ database }) =>
    database === "prism3d" || database === "projects"
      ? "DATABASE_URL"
      : `PRISM3D_${database.toUpperCase()}_DATABASE_URL`,
  );
  expect(keys.filter((key) => key.endsWith("DATABASE_URL")).sort(), service).toEqual(urls.sort());
  if (service === "workshop-schema") return;
  // Production closes its migration connection. Check for a fallback file rather
  // than relying on a pool keeping an idle connection open.
  const path = service === "projects" ? "/var/lib/project-storage" : "/var/lib/prism3d/database";
  const files = docker(["exec", id, "ls", "-1", path]).split("\n");
  const local = stores.filter((store) => !postgresStores.has(store));
  expect(files.filter((file) => file.endsWith(".sqlite3")).sort(), service).toEqual(
    local.map((store) => store.file).sort(),
  );
}

function verifyStore(project: string, store: Store, table: string, engine: "sqlite" | "postgres") {
  const label = `${store.database} on ${engine}`;
  const query = `select count(*) as applied, (select count(*) from ${table}) as row_count,
    (select count(*) from _sqlx_migrations where not success) as failed
    from _sqlx_migrations where success`;
  const read = engine === "postgres" ? postgres : sqlite;
  const rows = JSON.parse(read(project, store, query));
  expect(rows, label).toEqual([{ applied: expect.any(Number), row_count: expect.any(Number), failed: 0 }]);
  expect(rows[0].applied, label).toBeGreaterThan(0);
  if (table === "profiles") expect(rows[0].row_count, label).toBeGreaterThan(0);
  console.log(`Verified ${label}`);
}

function installedStores(profile?: string) {
  return workshop.filter(([store]) => {
    if (store.database === "production") return profile === undefined;
    if (store === projects || store === storage) return profile !== "without-projects";
    return true;
  });
}

/** Check each native store, not just a health endpoint or the migration container's exit code. */
export function verifyWorkshopDatabases(profile?: string) {
  const { project, backend } = profile === undefined ? composedSandbox() : reducedSandbox(profile);
  const selected = installedStores(profile);
  const stores = selected.map(([store]) => store);
  const postgresStores = new Set<Store>(
    stores.filter((store) => backend === "postgres" || (backend === "mixed" && store === storage)),
  );
  checkLayout(project, stores, postgresStores);
  for (const [store, table] of selected) {
    verifyStore(project, store, table, postgresStores.has(store) ? "postgres" : "sqlite");
  }
}

/** Only restart an application from this disposable full Workshop, never a database. */
export async function restartWorkshopOwner(service: "prism3d" | "projects") {
  const { project, baseURL } = composedSandbox();
  const port = docker(["port", container(project, "proxy"), "8080/tcp"]);
  expect(port).toBe(`127.0.0.1:${new URL(baseURL).port}`);
  const id = container(project, service);
  const started = () => docker(["inspect", "--format", "{{.State.StartedAt}}", id]);
  const before = started();
  // The mock issuer and printer share the Host network namespace. Rejoin it on startup.
  const mocks = service === "prism3d" ? container(project, "mocks") : undefined;
  if (mocks) docker(["stop", "--time", "2", mocks]);
  docker(["restart", "--time", "5", id]);
  if (mocks) docker(["start", mocks]);
  expect(started(), `${service} process start`).not.toBe(before);
  for (const target of mocks ? [id, mocks] : [id]) {
    await expect
      .poll(() => docker(["inspect", "--format", "{{.State.Health.Status}}", target]), {
        message: `Wait for ${service} and its fixtures after restart`,
        timeout: 30_000,
      })
      .toBe("healthy");
  }
}
