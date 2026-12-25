---
id: help.upgrades
title: Restart safely and check before upgrading
---

**These packages require a fresh installation.** The workshop and standalone Filament don't support upgrading an older database layout in place. A restart with the same release is different from an upgrade.

## Keep the same release

Before changing configuration, [back up the installation](help:help.backups). Wait until equipment is idle. Keep the same images, keys, database engines, volumes, file destinations and app selection. Stop the old application processes before starting replacements.

### Docker Compose

Use your original project name and the same ordered list of `-f` files, with the product file first. Include any new configuration override last. A plain restart doesn't apply changed environment variables or mounts.

For example, for a workshop named `workshop` using only the packaged `compose.yaml`, check the services, then recreate the stopped installation:

```sh
docker compose -p workshop -f compose.yaml config --services
docker compose -p workshop -f compose.yaml up -d --wait --no-build
```

For standalone Filament use your inventory project and `compose.filament.yaml` instead. Don't use `down -v`: it removes persistent volumes. Keep full configuration output private because it can include secrets.

### Kubernetes with Helm

Keep the same namespace, release, chart version, image versions, Secrets and claims. Apply the reviewed configuration to that release. Check that the replacement uses the original storage. Don't uninstall to restart. Keep a single workshop pod; never force-delete one on an unreachable node when it might still be running.

### Verify the restart

In the workshop, `workshop-schema` must finish successfully before `prism3d` starts. Projects prepares its own databases, and standalone Filament prepares its own at startup. Check private logs for startup errors and [verify your data and access](help:help.backups#check-before-reopening). If anything is missing, stop rather than setting up again.

## Evaluate a different release

1. Check compatibility before changing anything. Keep the original package and a verified backup of its data, configuration and keys. If you need to carry existing data forward, stay on the working release.
2. For a fresh evaluation, use a different Compose project or Helm release with separate ports, address, keys, empty databases and empty file destinations. Keep it isolated from real machines and services. Don't attach an old Library or share an installation's volumes.
3. Check [first sign-in](help:help.first-sign-in) and permissions with test profiles. Stop the evaluation before returning to the original installation.

Changing a database URL doesn't convert SQLite to PostgreSQL. Switching products doesn't move an inventory. Never edit migration history, import an older shared dump into a single database or point older images at data changed by a newer release.
