"""Check install, upgrade and restore of both charts. Creates and deletes its own kind cluster.

Explicit opt-in only. Never selects an existing Kubernetes context.
"""

import base64
import json
import os
import secrets
import subprocess
import sys
import tempfile
import uuid
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from enum import Enum
from pathlib import Path

from tools.packaging.checks import (
    CHARTS,
    Findings,
    Problem,
    at,
    exit_on_signals,
    read_into,
    require,
    sequence,
    write_from,
)
from tools.process import ROOT, ToolError, exit_status, output, run

USAGE = "Usage: python3 -m tools.packaging.helm_sandbox --create-kind PRISM3D_IMAGE FILAMENT_IMAGE PROJECTS_IMAGE"
HOLD = {
    "spec": {
        "replicas": 1,
        "template": {
            "spec": {
                "containers": [
                    {
                        "name": "projects",
                        "command": ["sh", "-ec", "until test -f /tmp/start; do sleep 1; done; exec project-service"],
                    }
                ]
            }
        },
    }
}
ADMIN = ("-H", "X-Prism3D-Role: admin", "-H", "X-Prism3D-Profile: aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee")
PLACES = "/api/filament/places"
DRYER = "Recovery dryer"
TABLES = (
    "printers",
    "_sqlx_migrations",
    "projects",
    "_project_migrations",
    "places",
    "spools",
    "drying_entries",
    "drying_entry_spools",
    "_filament_migrations",
    "plate_requests",
)
SCHEMA_QUERY = "SELECT " + ", ".join(f"to_regclass('public.{table}') IS NOT NULL" for table in TABLES)


class Rule(Enum):
    NOT_EXPLICIT = "use local, explicit non-latest tags"
    MISSING_TAG = "missing local image tag"
    SCHEMA = "wrong database schema"
    INVENTORY = "the inventory does not contain just the recovery dryer"
    HTTP = "unexpected ingress status"


@dataclass(frozen=True)
class Images:
    prism3d: str
    filament: str
    projects: str


def images(argv: Sequence[str]) -> Images:
    """Only `--create-kind` with three images is accepted, so a cluster is never created by accident."""
    if len(argv) != 4 or argv[0] != "--create-kind":
        raise ValueError(USAGE)
    return Images(argv[1], argv[2], argv[3])


def check_images(named: Images) -> list[Problem]:
    """Each image carries an explicit tag other than latest."""
    found = Findings()
    for image in (named.prism3d, named.filament, named.projects):
        # The tag follows the last path component. A colon before that is a registry port.
        _, colon, tag = image.split("@", 1)[0].rsplit("/", 1)[-1].partition(":")
        found.expect(Rule.NOT_EXPLICIT, image and not (colon and tag in ("", "latest")), image)
        found.expect(Rule.MISSING_TAG, not image or colon, image)
    return found.problems


def platform(architecture: str) -> str:
    """The one platform to import. A registry manifest may describe layers the local engine never downloaded."""
    if architecture in ("aarch64", "arm64"):
        return "linux/arm64"
    if architecture in ("x86_64", "amd64"):
        return "linux/amd64"
    raise ToolError("Expected arm64 or amd64")


@dataclass(frozen=True)
class Database:
    name: str
    secret: str = "db"
    prefix: str = ""
    key: str = "DATABASE_URL"

    def release(self, phase: str) -> str:
        return self.prefix + phase

    def address(self, phase: str) -> str:
        return f"db-{self.release(phase)}/{self.name}"

    def pod(self, phase: str) -> str:
        return f"db-{self.release(phase)}-0"


def databases(product: str) -> tuple[Database, ...]:
    if product == "prism3d":
        return (
            Database("prism3d"),
            Database("filament", "filament-db", "filament-", "PRISM3D_FILAMENT_DATABASE_URL"),
            Database("projects", "projects-db", "projects-", "PRISM3D_PROJECTS_DATABASE_URL"),
            Database("production", "production-db", "production-", "PRISM3D_PRODUCTION_DATABASE_URL"),
        )
    return (Database("filament"),)


def check_schema(database: Database, answer: str) -> list[Problem]:
    """None of the databases has tables belonging to a different owner."""
    expected = {
        "prism3d": "t|t|f|f|f|f|f|f|f|f",
        "projects": "f|f|t|t|f|f|f|f|f|f",
        "filament": "f|f|f|f|t|t|t|t|t|f",
        "production": "f|t|f|f|f|f|f|f|f|t",
    }
    found = Findings()
    found.expect(Rule.SCHEMA, answer.strip() == expected[database.name], database.name)
    return found.problems


def check_inventory(stock: object) -> list[Problem]:
    places = sequence(at(stock, "places"))
    found = Findings()
    found.expect(Rule.INVENTORY, [(at(place, "kind"), at(place, "name")) for place in places] == [("dryer", DRYER)])
    return found.problems


def check_http(path: str, actual: str, expected: int) -> list[Problem]:
    found = Findings()
    found.expect(Rule.HTTP, actual == str(expected), f"{path}: HTTP {actual}, expected {expected}")
    return found.problems


def values(product: str, named: Images) -> str:
    """What the chart is installed with. No dump, key or session value goes into Helm values."""
    common = f"existingSecret=original,settingsKeySecret=settings,publicUrl=https://{product}.example.org"
    if product == "prism3d":
        apps = f"image={named.prism3d},projects.image={named.projects}"
        return f"{common},{apps},projects.settingsKeySecret=storage"
    return f"{common},image={named.filament}"


class Cluster:
    """A kind cluster that this run created, with its own kubeconfig."""

    def __init__(self, name: str, tmp: Path, env: Mapping[str, str]) -> None:
        self.name = name
        self.tmp = tmp
        self.env = env

    def do(self, command: Sequence[str | Path], stdin: str | None = None) -> str:
        return run(command, cwd=ROOT, env=self.env, stdin=stdin, capture=True).stdout

    def kubectl(self, namespace: str, *arguments: str, stdin: str | None = None) -> str:
        return self.do(["kubectl", "-n", namespace, *arguments], stdin=stdin)

    def secret(self, namespace: str, name: str, source: str, content: str) -> None:
        self.kubectl(namespace, "create", "secret", "generic", name, source, stdin=content)

    def helm(self, action: str, release: str, chart: Path, namespace: str, *options: str, timeout: str = "3m") -> None:
        self.do(["helm", action, release, chart, "-n", namespace, *options, "--wait", "--timeout", timeout])

    def load(self, named: Images, architecture: str) -> None:
        save = ["docker", "save", "--platform", architecture, named.prism3d, named.filament, named.projects]
        save += ["caddy:2-alpine", "postgres:17-alpine"]
        load = ["docker", "exec", "-i", f"{self.name}-control-plane", "ctr", "--namespace=k8s.io", "images", "import"]
        load += ["--platform", architecture, "-"]
        with subprocess.Popen(save, env=dict(self.env), stdout=subprocess.PIPE) as saving:
            imported = subprocess.run(
                load, env=dict(self.env), stdin=saving.stdout, stdout=subprocess.DEVNULL, check=False
            )
        if saving.returncode != 0 or imported.returncode != 0:
            raise ToolError("could not import the local images into the test cluster")

    def database(self, product: str, database: Database, phase: str) -> None:
        settings = f"database={database.name},existingSecret={database.secret},size=1Gi"
        self.helm("install", database.release(phase), CHARTS / "postgres", product, "--set", settings, timeout="2m")

    def check_owner(self, product: str, database: Database) -> None:
        """Reproduce the gap between CREATE ROLE and ALTER DATABASE on a fresh claim."""
        pod = database.pod("original")
        for owner in ("postgres", database.name):
            alter = f"ALTER DATABASE {database.name} OWNER TO {owner}"
            psql = ("psql", "-X", "-U", "postgres", "-d", "postgres", "-v", "ON_ERROR_STOP=1", "-c", alter)
            self.kubectl(product, "exec", pod, "--", *psql)
            ready = "True" if owner == database.name else "False"
            self.kubectl(product, "wait", f"pod/{pod}", f"--for=condition=Ready={ready}", "--timeout=45s")

    def credentials(self, product: str) -> None:
        session = base64.b64encode(secrets.token_bytes(32)).decode()
        env_file = "--from-env-file=/dev/stdin"
        passwords: dict[Database, str] = {}
        for database in databases(product):
            password = secrets.token_hex(32)
            passwords[database] = password
            self.secret(
                product,
                database.secret,
                env_file,
                f"APP_PASSWORD={password}\nPOSTGRES_PASSWORD={secrets.token_hex(32)}\n",
            )
        for phase in ("original", "restored"):
            content = f"PRISM3D_SESSION_KEY={session}\n"
            if product == "prism3d":
                content += f"PRISM3D_HOST_GRANT_HISTORY={uuid.uuid4()}\n"
            for database, password in passwords.items():
                content += f"{database.key}=postgres://{database.name}:{password}@{database.address(phase)}\n"
            self.secret(product, phase, env_file, content)
        self.secret(product, "settings", "--from-file=key=/dev/stdin", secrets.token_hex(32) + "\n")

    def curl(self, product: str, workload: str, path: str, *options: str) -> str:
        curl = ("curl", "-q", "--noproxy", "*", "-sS", "--max-time", "5", *options, f"http://{product}-test{path}")
        return self.kubectl(product, "exec", workload, "-c", product, "--", *curl)

    def status(self, product: str, workload: str, path: str, expected: int, *options: str) -> None:
        actual = self.curl(product, workload, path, "-o", "/dev/null", "-w", "%{http_code}", *ADMIN, *options)
        require(product, check_http(path, actual, expected))

    def probe(self, product: str, workload: str, phase: str) -> None:
        for database in databases(product):
            # Verify rollover without printing the credentials.
            projects = database.name == "projects"
            key = "DATABASE_URL" if projects else database.key
            script = f'case "${key}" in *@"$1") ;; *) exit 1 ;; esac'
            command = ("sh", "-ec", script, "--", database.address(phase))
            self.kubectl(product, "exec", workload, "-c", "projects" if projects else product, "--", *command)
        stock = self.curl(product, workload, PLACES, "--retry", "6", "--retry-connrefused", "-f")
        try:
            parsed: object = json.loads(stock)
        except json.JSONDecodeError as error:
            raise ToolError(f"{product}: {PLACES} did not return JSON") from error
        require(product, check_inventory(parsed))
        self.status(product, workload, PLACES, 403, "-H", "Content-Type: application/json", "-d", "{}")

    def check_ingress(self, workload: str) -> None:
        """Projects stays held and unready; Host and mounted Filament still answer through Caddy."""
        pod = f"pod/{workload}"
        ready = '--for=jsonpath={.status.containerStatuses[?(@.name=="%s")].ready}=%s'
        self.kubectl("prism3d", "scale", "statefulset/prism3d-test", "--replicas=0")
        self.kubectl("prism3d", "wait", "--for=delete", pod, "--timeout=90s")
        self.kubectl("prism3d", "patch", "statefulset/prism3d-test", "--type=strategic", "-p", json.dumps(HOLD))
        self.kubectl("prism3d", "wait", "--for=create", pod, "--timeout=60s")
        self.kubectl("prism3d", "wait", pod, "--timeout=90s", ready % ("proxy", "true"))
        self.kubectl("prism3d", "wait", pod, "--timeout=90s", ready % ("prism3d", "true"))
        self.kubectl("prism3d", "wait", pod, "--timeout=45s", ready % ("projects", "false"))
        self.kubectl("prism3d", "wait", pod, "--for=condition=Ready=False", "--timeout=5s")
        self.status("prism3d", workload, "/login", 200)
        self.status("prism3d", workload, "/api/printers", 200)
        self.status("prism3d", workload, "/api/projects/library", 401)
        self.probe("prism3d", workload, "restored")
        self.kubectl("prism3d", "exec", workload, "-c", "projects", "--", "touch", "/tmp/start")
        self.kubectl("prism3d", "wait", pod, "--for=condition=Ready", "--timeout=90s")
        self.probe("prism3d", workload, "restored")

    def psql(self, product: str, database: Database, phase: str, *options: str) -> str:
        command = ("psql", "-X", "-U", database.name, "-d", database.name, "-v", "ON_ERROR_STOP=1")
        return self.kubectl(product, "exec", database.pod(phase), "--", *command, *options)

    def verify_databases(self, product: str, phase: str) -> None:
        for database in databases(product):
            result = self.psql(product, database, phase, "-Atc", SCHEMA_QUERY)
            require(f"{product} with {phase} database", check_schema(database, result))

    def restore_database(self, product: str, database: Database) -> None:
        self.database(product, database, "restored")
        stock = self.tmp / f"{product}-{database.name}.dump"
        args = ["-U", database.name, "-d", database.name]
        original = ["kubectl", "-n", product, "exec", database.pod("original"), "--", "pg_dump"]
        write_from([*original, *args, "-Fc"], stock, self.env)
        restored = ["kubectl", "-n", product, "exec", "-i", database.pod("restored"), "--", "pg_restore"]
        read_into([*restored, *args, "--no-owner", "--no-acl", "--exit-on-error"], stock, self.env)

    def check(self, product: str, named: Images) -> None:
        chart = CHARTS / product
        self.do(["kubectl", "create", "namespace", product])
        self.credentials(product)
        for database in databases(product):
            self.database(product, database, "original")
            self.check_owner(product, database)
        if product == "prism3d":
            self.secret(product, "storage", "--from-file=key=/dev/stdin", secrets.token_hex(32) + "\n")
        workload = "prism3d-test-0" if product == "prism3d" else "deployment/filament-test"
        self.helm("install", "test", chart, product, "--set", values(product, named))
        self.verify_databases(product, "original")
        dryer = f"insert into places(id,kind,name) values(gen_random_uuid(),'dryer','{DRYER}')"
        inventory = next(database for database in databases(product) if database.name == "filament")
        self.psql(product, inventory, "original", "-c", dryer)
        self.probe(product, workload, "original")
        moved = f"publicUrl=https://new-{product}.example.org"
        self.helm("upgrade", "test", chart, product, "--reuse-values", "--set", moved)
        self.probe(product, workload, "original")
        # Only synthetic records. No dump, key or session value goes into Helm values.
        for database in databases(product):
            self.restore_database(product, database)
        self.helm("upgrade", "test", chart, product, "--reuse-values", "--set", "existingSecret=restored")
        self.verify_databases(product, "restored")
        self.probe(product, workload, "restored")
        if product == "prism3d":
            self.check_ingress(workload)
        print(f"{product}: clean install, upgrade, restore and access checks passed")


def check(named: Images) -> None:
    os.umask(0o077)
    exit_on_signals()
    if not output(["docker", "context", "inspect", "--format", "{{.Endpoints.docker.Host}}"]).startswith("unix://"):
        raise ToolError("Use a local Docker socket")
    require("helm sandbox", check_images(named))
    for image in (named.prism3d, named.filament, named.projects):
        run(["docker", "image", "inspect", "--", image], capture=True)
    architecture = platform(output(["docker", "info", "--format", "{{.Architecture}}"]).strip())
    name = f"prism3d-test-{secrets.token_hex(8)}"
    with tempfile.TemporaryDirectory() as tmp:
        kubeconfig = Path(tmp) / "kubeconfig"
        env = {key: value for key, value in os.environ.items() if not key.startswith("HELM_KUBE")}
        env |= {"KIND_EXPERIMENTAL_PROVIDER": "docker", "KUBECONFIG": str(kubeconfig)}
        cluster = Cluster(name, Path(tmp), env)
        try:
            cluster.do(["kind", "create", "cluster", "--name", name, "--kubeconfig", kubeconfig, "--wait", "2m"])
            server = cluster.do(
                ["kubectl", "config", "view", "--minify", "-o", "jsonpath={.clusters[0].cluster.server}"]
            )
            port = cluster.do(["docker", "port", f"{name}-control-plane", "6443/tcp"]).strip()
            if (
                cluster.do(["kubectl", "config", "current-context"]).strip() != f"kind-{name}"
                or server != f"https://{port}"
            ):
                raise ToolError("the kubeconfig does not point at the cluster this run created")
            cluster.do(["kubectl", "get", "nodes"])
            cluster.load(named, architecture)
            cluster.check("prism3d", named)
            cluster.check("filament", named)
        finally:
            run(["kind", "delete", "cluster", "--name", name, "--kubeconfig", kubeconfig], env=env, check=False)


def main(argv: Sequence[str]) -> int:
    try:
        named = images(argv)
    except ValueError as usage:
        print(usage, file=sys.stderr)
        return 2
    return exit_status(lambda: check(named))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
