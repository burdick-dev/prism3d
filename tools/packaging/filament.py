"""Check standalone Filament's Compose and Helm packaging, and its ingress in a throwaway Caddy container.

Renders both deployments without starting a stack. The one container it runs has no network.
"""

import base64
import json
import secrets
import sys
import tempfile
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from enum import Enum
from pathlib import Path

from tools.packaging.checks import (
    CHARTS,
    Findings,
    Problem,
    accepted,
    at,
    by_kind,
    compose_config,
    environment,
    field,
    helm_refuses,
    helm_template,
    index,
    keys,
    require,
    sequence,
    succeeds,
)
from tools.packaging.sqlite_claim import DATABASE_SECURITY, claim_mounts, private_directory, retained_claim
from tools.process import ROOT, ToolError, exit_status, run

CHART = CHARTS / "filament"
GUIDE = ROOT / "docs" / "guides" / "filament-standalone.md"
PUBLIC_URL = "https://filament.example.org"
VALUES = f"image=prism3d-filament:local,publicUrl={PUBLIC_URL},existingSecret=filament-auth"
INVALID = (
    "mode=bundled",
    "publicUrl=http://insecure.test",
    "replicas=2",
    "database.host=mysql",
    "database.filament=",
    "database.host=null",
    "database.machines=sqlite",
    "sqlite.size=",
    "existingSecret=",
)
FILAMENT_DATABASE = "PRISM3D_FILAMENT_DATABASE_URL"
HOST_DATABASE = "FILAMENT_STANDALONE_HOST_DATABASE_URL"
EXTERNAL_DATABASES = {
    HOST_DATABASE: "postgres://host-db.example.org/prism3d",
    FILAMENT_DATABASE: "postgres://db.example.org/filament",
}
LOCAL_DATABASES = {
    "postgres": ("database", "postgres_data", "filament", FILAMENT_DATABASE),
    "host-postgres": ("host_database", "host_data", "prism3d", "DATABASE_URL"),
}
DATABASE_DIR = "/var/lib/filament/database"
DATABASE_VOLUME = "filament_database"
SESSION_PATHS = ("/login", "/filament", "/api/filament/clients", "/api/filament/spoolman/addresses")
MACHINE_PATHS = ("/api/filament/v1", "/api/filament/v1/spools", "/spoolman", "/spoolman/api/v1/spool")
CHART_OPTIONS: tuple[dict[str, object], ...] = (
    {},
    {"providersSecret": "providers"},
    {"settingsKeySecret": "filament-settings"},
    {"providersSecret": "providers", "settingsKeySecret": "filament-settings", "settingsKeyReplace": True},
    {"database": {"host": "postgres", "filament": "postgres"}},
    {"database": {"host": "postgres"}, "sqlite": {"storageClassName": "local-disk", "size": "2Gi"}},
    {"database": {"filament": "postgres"}},
)
SQLITE_VOLUME = "filament-databases"
SQLITE_DIR = "/var/lib/filament/database"


class Rule(Enum):
    MISSING_SESSION_KEY_ACCEPTED = "Compose accepted a missing standalone session key"
    MISSING_DATABASE_URL_ACCEPTED = "Compose accepted a missing dedicated database URL"
    MISSING_KEY_PATH_ACCEPTED = "Compose accepted a settings key override without a standalone file path"
    PROJECT_NAME = "the project must be named prism3d-filament"
    DATABASE_NETWORK_INTERNAL = "the database network must be internal"
    SERVICES = "unexpected set of services"
    POSTGRES_VOLUME = "Postgres must keep data in its own volume"
    SQLITE_VOLUME = "Filament must keep its SQLite databases on a writable local volume"
    SQLITE_PATHS = "Filament must name separate local Host and Filament files"
    PRIVATE_PORTS = "Postgres and Filament must publish no port"
    POSTGRES_NETWORK = "Postgres must be on the database network only"
    DATABASE_STARTUP = "Filament must join only the selected networks and wait for local databases to be healthy"
    PROXY_NETWORK = "the proxy must be on the default network only"
    PROXY_PORT = "the proxy must publish one port, 18080 on 127.0.0.1"
    BUILD_TARGET = "Filament must build the filament target"
    NO_SECRETS = "Filament must mount no secret by default"
    STANDALONE_MODE = "Filament must run standalone on 0.0.0.0:8080"
    PUBLIC_URL = "Filament must receive its public URL"
    WORKSHOP_SETTINGS_KEY = "a workshop settings key must not reach standalone Filament"
    SESSION_KEY = "Filament must receive the standalone session key, not the workshop's"
    POSTGRES_VOLUME_REMOVED = "an external database must remove the Postgres volume"
    DATABASE_URL = "standalone Filament must use separate Host and Filament database URLs"
    KEY_IN_CONFIGURATION = "the settings key itself must not appear in the rendered project"
    KEY_SECRET_FILE = "the settings key secret must read the standalone file path"
    KEY_ONLY_FOR_FILAMENT = "only Filament may receive the settings key"
    PROXY_MOUNTS = "the proxy must mount only the ingress policy"
    KEY_MOUNTED = "Filament must read the settings key from its mounted secret"
    KEY_REPLACEMENT = "Filament must receive the requested settings key replacement"
    INGRESS_POLICY = "the chart must ship the checked-in Caddyfile"
    SERVICE = "the Service must be ClusterIP and target only the proxy"
    CONTAINERS = "the pod must run only Filament and the proxy"
    PROXY_IMAGE = "the chart's proxy must use the Compose package's proxy image"
    PROXY_UPSTREAM = "the proxy must be given only Filament's loopback address"
    LOOPBACK_BIND = "Filament must bind to loopback in standalone mode"
    AUTH_SECRET = "Filament must read the session key from the existing Secret"
    CHART_DATABASE = "Filament must receive only the selected owner SQLite path or PostgreSQL Secret reference"
    CHART_SQLITE_CLAIM = "standalone SQLite needs a persistent local claim mounted only by Filament"
    CHART_SQLITE_INIT = "the init container must prepare the private database directory as the Filament UID"
    PROVIDERS = "the providers Secret must be mounted read-only only when it is named"
    SETTINGS_KEY = "the settings key Secret must be mounted read-only only when it is named"
    ACCEPTED_INVALID = "the chart accepted a setting it must refuse"
    REPLACEMENT_WITHOUT_KEY = "the chart accepted replacement without a settings key Secret"
    FORWARDED_HEADERS = "the proxy passed on the wrong identity, address or credential headers"


def check_default(config: object, session_key: str, *, postgres: bool = False) -> list[Problem]:
    """The default standalone package, with a workshop's keys present in the environment."""
    found = Findings()
    services = at(config, "services")
    env = at(services, "filament", "environment")
    ports = sequence(at(services, "proxy", "ports"))
    found.expect(Rule.PROJECT_NAME, at(config, "name") == "prism3d-filament")
    _check_compose_databases(found, config, postgres=postgres)
    _check_sqlite_volume(found, config)
    found.expect(Rule.PROXY_NETWORK, keys(at(services, "proxy", "networks")) == ["default"])
    found.expect(
        Rule.PROXY_PORT,
        len(ports) == 1 and at(ports, 0, "host_ip") == "127.0.0.1" and at(ports, 0, "published") == "18080",
    )
    found.expect(Rule.BUILD_TARGET, at(services, "filament", "build", "target") == "filament")
    found.expect(Rule.NO_SECRETS, at(services, "filament", "secrets") is None)
    found.expect(
        Rule.STANDALONE_MODE, at(env, "FILAMENT_MODE") == "standalone" and at(env, "FILAMENT_BIND") == "0.0.0.0:8080"
    )
    found.expect(Rule.PUBLIC_URL, at(env, "PRISM3D_PUBLIC_URL") == "http://localhost:18080")
    found.expect(
        Rule.WORKSHOP_SETTINGS_KEY,
        "PRISM3D_SETTINGS_KEY_FILE" not in keys(env) and at(env, "PRISM3D_SETTINGS_KEY_REPLACE") == "false",
    )
    found.expect(Rule.SESSION_KEY, at(env, "PRISM3D_SESSION_KEY") == session_key)
    return found.problems


def _check_compose_databases(found: Findings, config: object, *, postgres: bool) -> None:
    services = at(config, "services")
    app = at(services, "filament")
    stores = LOCAL_DATABASES if postgres else {}
    found.expect(Rule.SERVICES, set(keys(services)) == {"filament", "proxy", *stores})
    found.expect(Rule.PRIVATE_PORTS, all(not at(services, name, "ports") for name in (*stores, "filament")))
    found.expect(Rule.DATABASE_STARTUP, _uses_database_networks(app, stores))
    env = at(app, "environment")
    for store, (network, volume, name, key) in LOCAL_DATABASES.items():
        if store in stores:
            found.expect(Rule.DATABASE_NETWORK_INTERNAL, at(config, "networks", network, "internal"), store)
            found.expect(Rule.POSTGRES_VOLUME, at(services, store, "volumes", 0, "source") == volume, store)
            found.expect(Rule.POSTGRES_NETWORK, keys(at(services, store, "networks")) == [network], store)
            found.expect(Rule.DATABASE_URL, at(env, key) == f"postgres://{name}@{store}/{name}", store)
        else:
            found.expect(Rule.POSTGRES_VOLUME_REMOVED, at(config, "volumes", volume) is None, store)
            found.expect(Rule.POSTGRES_NETWORK, at(config, "networks", network) is None, store)
            found.expect(Rule.DATABASE_URL, key not in keys(env), store)


def _uses_database_networks(app: object, stores: dict[str, tuple[str, str, str, str]]) -> bool:
    return (
        set(keys(at(app, "networks"))) == {"default", *(network for network, _, _, _ in stores.values())}
        and keys(at(app, "depends_on")) == sorted(stores)
        and all(at(app, "depends_on", store, "condition") == "service_healthy" for store in stores)
    )


def _check_sqlite_volume(found: Findings, config: object) -> None:
    env = at(config, "services", "filament", "environment")
    found.expect(
        Rule.SQLITE_PATHS,
        all(
            at(env, f"PRISM3D_{owner.upper()}_SQLITE_PATH") == f"{DATABASE_DIR}/{owner}.sqlite3"
            for owner in ("host", "filament")
        ),
    )
    volume = at(config, "volumes", DATABASE_VOLUME)
    on_local_disk = (
        volume is not None
        and at(volume, "driver") in (None, "local")
        and not at(volume, "driver_opts")
        and not at(volume, "external")
    )
    found.expect(Rule.SQLITE_VOLUME, on_local_disk and _has_private_database_mount(at(config, "services")))


def _has_private_database_mount(services: object) -> bool:
    mount = at(services, "filament", "volumes", 0)
    return (
        at(mount, "type") == "volume"
        and at(mount, "source") == DATABASE_VOLUME
        and at(mount, "target") == DATABASE_DIR
        and not at(mount, "read_only")
        and at(mount, "volume") in (None, {})
        and DATABASE_VOLUME not in field(at(services, "proxy", "volumes"), "source")
    )


def proxy_image(config: object) -> str:
    image = at(config, "services", "proxy", "image")
    if not isinstance(image, str):
        raise ToolError("standalone Filament: the Compose package names no proxy image")
    return image


def check_external_database(config: object) -> list[Problem]:
    found = Findings()
    found.expect(Rule.SERVICES, keys(at(config, "services")) == ["filament", "proxy"])
    for store, (network, volume, _, _) in LOCAL_DATABASES.items():
        found.expect(Rule.POSTGRES_VOLUME_REMOVED, at(config, "volumes", volume) is None, store)
        found.expect(Rule.POSTGRES_NETWORK, at(config, "networks", network) is None, store)
    app = at(config, "services", "filament", "environment")
    found.expect(
        Rule.DATABASE_URL,
        at(app, "DATABASE_URL") == EXTERNAL_DATABASES[HOST_DATABASE]
        and at(app, FILAMENT_DATABASE) == EXTERNAL_DATABASES[FILAMENT_DATABASE],
    )
    return found.problems


def guide_override(markdown: str) -> str:
    """The opt-in settings key override, copied from the guide so the check runs what a person is told to use."""
    lines = markdown.splitlines()
    try:
        start = lines.index("# filament-settings.yaml")
        end = lines.index("```", start)
    except ValueError as missing:
        raise ToolError("standalone Filament: the guide no longer contains filament-settings.yaml") from missing
    return "\n".join(lines[start:end]) + "\n"


def check_settings_key(config: object, key: str, key_file: str, replace: str, session_key: str) -> list[Problem]:
    """The guide's override: the key stays in its file and reaches Filament only."""
    found = Findings()
    services = at(config, "services")
    env = at(services, "filament", "environment")
    found.expect(Rule.KEY_IN_CONFIGURATION, key not in json.dumps(config))
    found.expect(Rule.KEY_SECRET_FILE, at(config, "secrets", "filament-settings-key", "file") == key_file)
    found.expect(
        Rule.KEY_ONLY_FOR_FILAMENT,
        at(services, "postgres", "secrets") is None
        and at(services, "proxy", "secrets") is None
        and at(services, "proxy", "environment", "PRISM3D_SETTINGS_KEY_FILE") is None,
    )
    found.expect(Rule.PROXY_MOUNTS, field(at(services, "proxy", "volumes"), "target") == ["/etc/caddy/Caddyfile"])
    found.expect(
        Rule.KEY_MOUNTED,
        field(at(services, "filament", "secrets"), "source") == ["filament-settings-key"]
        and at(env, "PRISM3D_SETTINGS_KEY_FILE") == "/run/secrets/filament-settings-key",
    )
    found.expect(Rule.KEY_REPLACEMENT, at(env, "PRISM3D_SETTINGS_KEY_REPLACE") == replace)
    found.expect(Rule.SESSION_KEY, at(env, "PRISM3D_SESSION_KEY") == session_key)
    return found.problems


def _check_proxy(
    found: Findings, kinds: Mapping[str, object], containers: Mapping[str, object], policy: str, image: str
) -> None:
    """Only the proxy is reachable, and it carries the ingress policy to the app on loopback."""
    found.expect(Rule.INGRESS_POLICY, at(kinds, "ConfigMap", "data", "Caddyfile") == policy)
    found.expect(
        Rule.SERVICE,
        at(kinds, "Service", "spec", "type") == "ClusterIP"
        and field(at(kinds, "Service", "spec", "ports"), "targetPort") == ["proxy"],
    )
    found.expect(Rule.CONTAINERS, keys(containers) == ["filament", "proxy"])
    found.expect(Rule.PROXY_IMAGE, at(containers, "proxy", "image") == image)
    found.expect(Rule.PROXY_MOUNTS, field(at(containers, "proxy", "volumeMounts"), "name") == ["ingress"])
    found.expect(
        Rule.PROXY_UPSTREAM,
        at(containers, "proxy", "env") == [{"name": "FILAMENT_UPSTREAM", "value": "127.0.0.1:8080"}],
    )


def _check_app(found: Findings, env: Mapping[str, object]) -> None:
    """The app binds loopback, knows its public address and reads its secrets from filament-auth."""
    found.expect(
        Rule.LOOPBACK_BIND,
        at(env, "FILAMENT_BIND", "value") == "127.0.0.1:8080" and at(env, "FILAMENT_MODE", "value") == "standalone",
    )
    found.expect(Rule.PUBLIC_URL, at(env, "PRISM3D_PUBLIC_URL", "value") == PUBLIC_URL)
    found.expect(
        Rule.AUTH_SECRET,
        at(env, "PRISM3D_SESSION_KEY", "valueFrom", "secretKeyRef")
        == {"name": "filament-auth", "key": "PRISM3D_SESSION_KEY"},
    )


def _check_chart_databases(found: Findings, env: Mapping[str, object], options: Mapping[str, object]) -> bool:
    sqlite = False
    for owner, key in (("host", "DATABASE_URL"), ("filament", FILAMENT_DATABASE)):
        path_key = f"PRISM3D_{owner.upper()}_SQLITE_PATH"
        if at(options, "database", owner) == "postgres":
            secret = {"name": key, "valueFrom": {"secretKeyRef": {"name": "filament-auth", "key": key}}}
            found.expect(Rule.CHART_DATABASE, env.get(key) == secret and path_key not in env, owner)
        else:
            sqlite = True
            path = {"name": path_key, "value": f"{SQLITE_DIR}/{owner}.sqlite3"}
            found.expect(Rule.CHART_DATABASE, env.get(path_key) == path and key not in env, owner)
    return sqlite


def _check_chart_sqlite(found: Findings, kinds: Mapping[str, object], enabled: bool, options: object) -> None:
    deployment = at(kinds, "Deployment")
    pod = at(deployment, "spec", "template", "spec")
    claim = at(kinds, "PersistentVolumeClaim")
    volume = at(index(at(pod, "volumes")), SQLITE_VOLUME)
    mounts = claim_mounts(pod, SQLITE_VOLUME)
    initializer = "filament-database-directory"
    setup = at(index(at(pod, "initContainers")), initializer)
    if not enabled:
        found.expect(Rule.CHART_SQLITE_CLAIM, (claim, volume, mounts, setup) == (None, None, {}, None))
        return
    name = f"{at(deployment, 'metadata', 'name')}-databases"
    disk = retained_claim(
        claim, volume, name, SQLITE_VOLUME, at(options, "storageClassName"), at(options, "size") or "1Gi"
    )
    replacement = (at(deployment, "spec", "replicas"), at(deployment, "spec", "strategy", "type"))
    expected_mounts = {
        initializer: {"name": SQLITE_VOLUME, "mountPath": "/database"},
        "filament": {"name": SQLITE_VOLUME, "mountPath": SQLITE_DIR, "subPath": "private"},
    }
    found.expect(
        Rule.CHART_SQLITE_CLAIM,
        disk
        and replacement == (1, "Recreate")
        and mounts == expected_mounts
        and at(pod, "securityContext") == DATABASE_SECURITY,
    )
    image = at(index(at(pod, "containers")), "filament", "image")
    found.expect(Rule.CHART_SQLITE_INIT, private_directory(setup, image))


def _providers(
    secret: object, env: Mapping[str, object], mounts: Mapping[str, object], volumes: Mapping[str, object]
) -> object:
    """The providers Secret is mounted read-only when named, and absent otherwise."""
    if not secret:
        return "PRISM3D_PROVIDERS_FILE" not in env and "providers" not in mounts
    return (
        at(volumes, "providers", "secret", "secretName") == secret
        and at(mounts, "providers", "readOnly")
        and at(mounts, "providers", "mountPath") == "/run/filament/providers"
        and at(env, "PRISM3D_PROVIDERS_FILE", "value") == "/run/filament/providers/providers.toml"
    )


def _settings_key(
    secret: object, env: Mapping[str, object], mounts: Mapping[str, object], volumes: Mapping[str, object]
) -> object:
    """The settings key Secret is mounted read-only when named, and absent otherwise."""
    if not secret:
        absent = "PRISM3D_SETTINGS_KEY_FILE" not in env and "settings-key" not in mounts
        return absent and "settings-key" not in volumes
    return (
        at(volumes, "settings-key", "secret") == {"secretName": secret, "items": [{"key": "key", "path": "key"}]}
        and at(mounts, "settings-key", "readOnly")
        and at(mounts, "settings-key", "mountPath") == "/run/filament/settings"
        and at(env, "PRISM3D_SETTINGS_KEY_FILE", "value") == "/run/filament/settings/key"
    )


def check_chart(rendered: Sequence[object], options: Mapping[str, object], policy: str, image: str) -> list[Problem]:
    """The chart rendered with these optional Secrets named."""
    found = Findings()
    kinds = by_kind(rendered)
    pod = at(kinds, "Deployment", "spec", "template", "spec")
    containers = index(at(pod, "containers"))
    env = index(at(containers, "filament", "env"))
    mounts = index(at(containers, "filament", "volumeMounts"))
    volumes = index(at(pod, "volumes"))
    _check_proxy(found, kinds, containers, policy, image)
    _check_app(found, env)
    sqlite = _check_chart_databases(found, env, options)
    _check_chart_sqlite(found, kinds, sqlite, options.get("sqlite"))
    found.expect(Rule.PROVIDERS, _providers(options.get("providersSecret"), env, mounts, volumes))
    found.expect(Rule.SETTINGS_KEY, _settings_key(options.get("settingsKeySecret"), env, mounts, volumes))
    if options.get("settingsKeyReplace"):
        found.expect(Rule.KEY_REPLACEMENT, at(env, "PRISM3D_SETTINGS_KEY_REPLACE", "value") == "true")
    else:
        found.expect(Rule.KEY_REPLACEMENT, "PRISM3D_SETTINGS_KEY_REPLACE" not in env)
    return found.problems


@dataclass(frozen=True)
class Forwarded:
    """What Filament would receive from the proxy for one request."""

    profile: str
    role: str
    other: str
    client_address: str
    forwarded_for: str
    authorization: str
    cookie: str


def forwarded(echo: str) -> dict[str, Forwarded | None]:
    """Read the header echo, one `path<TAB>fields` line per request. A malformed line is None."""
    observed: dict[str, Forwarded | None] = {}
    for line in echo.splitlines():
        path, _, fields = line.partition("\t")
        parts = fields.split("|")
        observed[path] = Forwarded(*parts) if len(parts) == 7 else None
    return observed


def check_forwarded(observed: Mapping[str, Forwarded | None]) -> list[Problem]:
    """Forged identity headers are dropped, the caller's address is ours, and only session paths keep the cookie."""
    found = Findings()
    for path in (*SESSION_PATHS, *MACHINE_PATHS):
        cookie = "prism3d_session=test" if path in SESSION_PATHS else ""
        expected = Forwarded("", "", "", "127.0.0.1", "192.0.2.1, 192.0.2.2", "Bearer test", cookie)
        found.expect(Rule.FORWARDED_HEADERS, observed.get(path) == expected, path)
    return found.problems


ECHOED = "|".join(
    f"{{header.{name}}}"
    for name in (
        "X-Prism3D-Profile",
        "X-Prism3D-Role",
        "X-Prism3D-Other",
        "X-Prism3D-Client-Address",
        "X-Prism3D-Forwarded-For",
        "Authorization",
        "Cookie",
    )
)
ECHO = r"""
cp /tmp/policy /tmp/Caddyfile
cat >>/tmp/Caddyfile <<'EOF'

:8080 {
	respond "ECHOED"
}
EOF
caddy start --config /tmp/Caddyfile >/tmp/log 2>&1 || { cat /tmp/log >&2; exit 1; }
for path in "$@"; do
  actual=$(wget -qO- --header 'X-Prism3D-Profile: forged' --header 'X-Prism3D-Role: admin' \
    --header 'X-Prism3D-Other: forged' --header 'X-Prism3D-Client-Address: forged' \
    --header 'X-Prism3D-Forwarded-For: forged' --header 'X-Forwarded-For: 192.0.2.1, 192.0.2.2' \
    --header 'Authorization: Bearer test' --header 'Cookie: prism3d_session=test' "http://127.0.0.1:8081$path")
  printf '%s\t%s\n' "$path" "$actual"
done
"""


def echo_forwarded(image: str) -> str:
    """Ask a network-isolated Caddy, running the shipped policy, what it passes upstream."""
    command = ["docker", "run", "--rm", "-i", "--network", "none", "-e", "FILAMENT_UPSTREAM=127.0.0.1:8080"]
    command += [
        "-v",
        f"{CHART / 'Caddyfile'}:/tmp/policy:ro",
        image,
        "sh",
        "-seu",
        "--",
        *SESSION_PATHS,
        *MACHINE_PATHS,
    ]
    return run(command, cwd=ROOT, stdin=ECHO.replace("ECHOED", ECHOED), capture=True).stdout


def _check_compose_packages() -> str:
    # A workshop key in the environment must never satisfy the standalone requirement.
    env = environment(
        {
            "COMPOSE_PROJECT_NAME": None,
            "FILAMENT_STANDALONE_PORT": None,
            "FILAMENT_STANDALONE_PUBLIC_URL": None,
            "FILAMENT_STANDALONE_PROVIDERS_FILE": None,
            "FILAMENT_STANDALONE_SETTINGS_KEY_FILE": None,
            "FILAMENT_STANDALONE_SETTINGS_KEY_REPLACE": None,
            "FILAMENT_STANDALONE_SESSION_KEY": "",
            "PRISM3D_SESSION_KEY": "workshop",
            "PRISM3D_SETTINGS_KEY_FILE": "/workshop/key",
            "PRISM3D_SETTINGS_KEY_REPLACE": "true",
        }
    )

    def arguments(*overlays: str | Path) -> list[str | Path]:
        return ["-f", "compose.filament.yaml", *(part for overlay in overlays for part in ("-f", overlay))]

    def refused(variables: Mapping[str, str], *overlays: str | Path) -> bool:
        command = ["docker", "compose", "--env-file", "/dev/null", *arguments(*overlays), "config", "--format", "json"]
        return not succeeds(command, env=variables)

    label = "standalone Filament Compose"
    require(label, [] if refused(env) else [Problem(Rule.MISSING_SESSION_KEY_ACCEPTED)])
    session_key = base64.b64encode(secrets.token_bytes(32)).decode()
    env["FILAMENT_STANDALONE_SESSION_KEY"] = session_key
    default = compose_config(arguments(), env)
    require(label, check_default(default, session_key))
    local_postgres = compose_config(arguments("deploy/compose/filament.postgres.yaml"), env)
    require(f"{label} with local Postgres", check_default(local_postgres, session_key, postgres=True))
    image = proxy_image(default)

    env["PRISM3D_DATABASE_URL"] = "postgres://workshop.example.org/prism3d"
    external = "deploy/compose/filament.external-db.yaml"
    for key in EXTERNAL_DATABASES:
        missing = {**env, **EXTERNAL_DATABASES, key: ""}
        require(label, [] if refused(missing, external) else [Problem(Rule.MISSING_DATABASE_URL_ACCEPTED, key)])
    require(
        f"{label} with external databases",
        check_external_database(compose_config(arguments(external), {**env, **EXTERNAL_DATABASES})),
    )

    with tempfile.TemporaryDirectory() as fixture:
        # Check the actual opt-in override from the guide, not a second example.
        override = Path(fixture) / "settings.yaml"
        override.write_text(guide_override(GUIDE.read_text()))
        require(label, [] if refused(env, override) else [Problem(Rule.MISSING_KEY_PATH_ACCEPTED)])
        key_file = Path(fixture) / "key"
        key = secrets.token_hex(32)
        key_file.write_text(key + "\n")
        env["FILAMENT_STANDALONE_SETTINGS_KEY_FILE"] = str(key_file)
        for replace in ("false", "true"):
            config = compose_config(arguments(override), {**env, "FILAMENT_STANDALONE_SETTINGS_KEY_REPLACE": replace})
            require(
                f"{label} with a settings key", check_settings_key(config, key, str(key_file), replace, session_key)
            )
    return image


def _check_chart_packages(image: str) -> None:
    run(["helm", "lint", "--strict", CHART, "--set", VALUES], cwd=ROOT)
    chart = "standalone Filament chart"
    require(
        chart,
        accepted(INVALID, lambda setting: helm_refuses("sandbox", CHART, f"{VALUES},{setting}"), Rule.ACCEPTED_INVALID),
    )
    require(
        chart,
        []
        if helm_refuses("sandbox", CHART, f"{VALUES},settingsKeyReplace=true")
        else [Problem(Rule.REPLACEMENT_WITHOUT_KEY)],
    )
    policy = (CHART / "Caddyfile").read_text()
    for options in CHART_OPTIONS:
        rendered = helm_template("sandbox", CHART, VALUES, values_file=json.dumps(options) + "\n")
        require(f"{chart} with {json.dumps(options)}", check_chart(rendered, options, policy, image))


def check() -> None:
    image = _check_compose_packages()
    _check_chart_packages(image)
    # Echo what Filament would see, inside a single network-isolated Caddy container.
    require("standalone Filament ingress", check_forwarded(forwarded(echo_forwarded(image))))


def main(argv: Sequence[str]) -> int:
    if argv:
        print("Usage: python3 -m tools.packaging.filament", file=sys.stderr)
        return 2
    return exit_status(check)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
