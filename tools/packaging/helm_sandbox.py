"""Check install, upgrade and restore of both charts. Creates and deletes its own kind cluster.

Explicit opt-in only. Never selects an existing Kubernetes context.
"""

import base64
import os
import secrets
import subprocess
import sys
import tempfile
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from enum import Enum
from pathlib import Path

from tools.packaging.checks import CHARTS, Findings, Problem, exit_on_signals, read_into, require, write_from
from tools.process import ROOT, ToolError, exit_status, output, run

USAGE = "Usage: python3 -m tools.packaging.helm_sandbox --create-kind PRISM3D_IMAGE FILAMENT_IMAGE PROJECTS_IMAGE"
HELD = "until test -f /tmp/start; do sleep 1; done; exec"
PROBE = """
case "$DATABASE_URL" in *@db-"$2"/*) ;; *) exit 1 ;; esac
url="http://$1/api/filament/places"
curl --retry 6 --retry-connrefused --max-time 5 -fsS "$url" | grep -q "Recovery dryer"
status=$(curl -sS --max-time 5 -o /dev/null -w "%{http_code}" \\
  -H "X-Prism3D-Role: admin" -H "X-Prism3D-Profile: aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee" \\
  -H "Content-Type: application/json" -d "{}" "$url")
test "$status" = 403
"""
INGRESS = """
status() {
  actual=$(curl -sS --max-time 5 -o /dev/null -w "%{http_code}" \\
    -H "X-Prism3D-Role: admin" -H "X-Prism3D-Profile: aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee" \\
    "http://prism3d-test$1")
  test "$actual" = "$2" || { echo "$1: HTTP $actual, expected $2"; exit 1; }
}
status /login 200
status /api/printers 200
status /api/projects/library 401
status /api/filament/places 502
touch /tmp/start
"""
HOLD = f"""
spec:
  replicas: 1
  template:
    spec:
      containers:
        - name: filament
          command: [sh, -ec, "{HELD} filament-service"]
        - name: projects
          command: [sh, -ec, "{HELD} project-service"]
"""


class Rule(Enum):
    NOT_EXPLICIT = "use local, explicit non-latest tags"
    MISSING_TAG = "missing local image tag"
    SCHEMA = "wrong database schema after install"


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


def check_schema(product: str, answer: str) -> list[Problem]:
    """The workshop's database has printer and Projects tables. Standalone Filament's has neither."""
    found = Findings()
    found.expect(Rule.SCHEMA, answer.strip() == ("t|t" if product == "prism3d" else "f|f"), product)
    return found.problems


def values(product: str, named: Images) -> str:
    """What the chart is installed with. No dump, key or session value goes into Helm values."""
    common = f"existingSecret=original,settingsKeySecret=settings,publicUrl=https://{product}.example.org"
    if product == "prism3d":
        apps = f"image={named.prism3d},filamentImage={named.filament},projects.image={named.projects}"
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

    def database(self, product: str, release: str) -> None:
        settings = f"database={product},existingSecret=db,size=1Gi"
        self.helm("install", release, CHARTS / "postgres", product, "--set", settings, timeout="2m")

    def check_owner(self, product: str) -> None:
        """Reproduce the gap between CREATE ROLE and ALTER DATABASE on a fresh claim."""
        for owner in ("postgres", product):
            alter = f"ALTER DATABASE {product} OWNER TO {owner}"
            psql = ("psql", "-X", "-U", "postgres", "-d", "postgres", "-v", "ON_ERROR_STOP=1", "-c", alter)
            self.kubectl(product, "exec", "db-original-0", "--", *psql)
            ready = "True" if owner == product else "False"
            self.kubectl(product, "wait", "pod/db-original-0", f"--for=condition=Ready={ready}", "--timeout=45s")

    def credentials(self, product: str) -> None:
        password = secrets.token_hex(32)
        session = base64.b64encode(secrets.token_bytes(32)).decode()
        env_file = "--from-env-file=/dev/stdin"
        self.secret(product, "db", env_file, f"APP_PASSWORD={password}\nPOSTGRES_PASSWORD={secrets.token_hex(32)}\n")
        for release in ("original", "restored"):
            url = f"postgres://{product}:{password}@db-{release}/{product}"
            self.secret(product, release, env_file, f"DATABASE_URL={url}\nPRISM3D_SESSION_KEY={session}\n")
        self.secret(product, "settings", "--from-file=key=/dev/stdin", secrets.token_hex(32) + "\n")

    def probe(self, product: str, workload: str, release: str) -> None:
        shell = ("sh", "-es", "--", f"{product}-test", release)
        self.kubectl(product, "exec", "-i", workload, "-c", "filament", "--", *shell, stdin=PROBE)

    def check_ingress(self, workload: str) -> None:
        """Hold both apps before their listeners start. Keep their real probes, the host, proxy and
        Service, then let each app recover in the same pod.
        """
        pod = f"pod/{workload}"
        ready = '--for=jsonpath={.status.containerStatuses[?(@.name=="%s")].ready}=true'
        self.kubectl("prism3d", "scale", "statefulset/prism3d-test", "--replicas=0")
        self.kubectl("prism3d", "wait", "--for=delete", pod, "--timeout=90s")
        self.kubectl("prism3d", "patch", "statefulset/prism3d-test", "--type=strategic", "-p", HOLD)
        self.kubectl("prism3d", "wait", "--for=create", pod, "--timeout=60s")
        self.kubectl("prism3d", "wait", pod, "--timeout=90s", ready % "proxy")
        self.kubectl("prism3d", "wait", pod, "--for=condition=Ready=False", "--timeout=5s")
        self.kubectl("prism3d", "exec", "-i", workload, "-c", "filament", "--", "sh", "-es", stdin=INGRESS)
        self.kubectl("prism3d", "wait", pod, "--timeout=90s", ready % "filament")
        self.probe("prism3d", workload, "restored")
        self.kubectl("prism3d", "exec", workload, "-c", "projects", "--", "touch", "/tmp/start")
        self.kubectl("prism3d", "wait", pod, "--for=condition=Ready", "--timeout=90s")
        self.probe("prism3d", workload, "restored")

    def check(self, product: str, named: Images) -> None:
        chart = CHARTS / product
        self.do(["kubectl", "create", "namespace", product])
        self.credentials(product)
        self.database(product, "original")
        self.check_owner(product)
        if product == "prism3d":
            self.secret(product, "storage", "--from-file=key=/dev/stdin", secrets.token_hex(32) + "\n")
        workload = "prism3d-test-0" if product == "prism3d" else "deployment/filament-test"
        self.helm("install", "test", chart, product, "--set", values(product, named))
        database = ("exec", "db-original-0", "--", "psql", "-X", "-U", product, "-d", product)
        tables = "select to_regclass('printers') is not null, to_regclass('_project_migrations') is not null"
        require("helm sandbox", check_schema(product, self.kubectl(product, *database, "-Atc", tables)))
        dryer = "insert into places(id,kind,name) values(gen_random_uuid(),'dryer','Recovery dryer')"
        self.kubectl(product, *database, "-v", "ON_ERROR_STOP=1", "-c", dryer)
        self.probe(product, workload, "original")
        moved = f"publicUrl=https://new-{product}.example.org"
        self.helm("upgrade", "test", chart, product, "--reuse-values", "--set", moved)
        self.probe(product, workload, "original")
        self.database(product, "restored")
        # Only synthetic records. No dump, key or session value goes into Helm values.
        stock = self.tmp / "stock"
        dump = ["kubectl", "-n", product, "exec", "db-original-0", "--", "pg_dump", "-U", product, "-d", product, "-Fc"]
        write_from(dump, stock, self.env)
        restore = ["kubectl", "-n", product, "exec", "-i", "db-restored-0", "--", "pg_restore", "-U", product]
        read_into([*restore, "-d", product, "--no-owner", "--no-acl", "--exit-on-error"], stock, self.env)
        self.helm("upgrade", "test", chart, product, "--reuse-values", "--set", "existingSecret=restored")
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
