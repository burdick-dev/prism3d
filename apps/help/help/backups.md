---
id: help.backups
title: Back up and restore your installation
---

Plan downtime. Prism3D doesn't take a coordinated online snapshot. Use your own backup tools and keep the databases, files and configuration from **one stopped installation** together. Save these instructions somewhere you can read them while Prism3D is down.

## Make a checklist before you stop

Record the product, release, image digests, HTTPS address and installed apps. Keep the Compose project name and ordered files, or the Helm release, namespace, values and storage claims. For each database, record the engine and where it lives. The default is a separate SQLite file for each part of the installation. Any of them can use its own PostgreSQL database instead.

| Installation | What to include |
| --- | --- |
| Prism3D workshop | Host (profiles and settings), Machines (printers) and Filament (stock). Include Production if the workflow is enabled. SQLite files are in `/var/lib/prism3d/database` (`prism3d_database` in Compose). |
| With Projects | Both Projects and Storage. Keep all of `/var/lib/project-storage` (`projects_storage` in Compose), including the local Library, even when both databases use PostgreSQL. |
| Standalone Filament | Its own Host and Filament databases. SQLite files are in `/var/lib/filament/database` (`filament_database` in Compose). |

The Projects database alone contains neither the Storage catalog nor the files. Include every additional filesystem location and bucket, with its working directories, hidden markers, object versions and matching configuration. Include any separately stored media.

## Protect the keys

Keep secrets in protected storage separate from the data. Treat backups like credentials.

- Preserve the session key (`PRISM3D_SESSION_KEY`, or `FILAMENT_STANDALONE_SESSION_KEY` in standalone Compose). Don't rely on a temporary key generated at startup.
- Keep the workshop settings encryption key from the `prism3d_settings` volume or Helm `settingsKeySecret`, and the standalone settings key if used. Record `PRISM3D_HOST_GRANT_HISTORY` if the workflow is enabled.
- Save provider files and secrets, database connection details, and storage and connector keys. For managed S3 locations, keep both `slots.json` and its matching key. Protect any `tailscale_state` volume as a machine identity.

## Take one backup

1. Wait for equipment to be idle and transfers and migrations to finish. Block incoming traffic and external writers. Prevent automatic restarts during the backup.
2. In Compose, stop the application services in your existing project. In Kubernetes, stop the application workload and confirm its pod has terminated. Check that all app processes and background workers are stopped and nothing can write to the databases or file destinations. Leave PostgreSQL running for exports.
3. For SQLite, back up the **whole stopped directory** on each volume or claim, including journals and WAL files. Preserve ownership and permissions. Never copy a live SQLite database or its individual files.
4. For PostgreSQL, use a consistent export such as `pg_dump` in custom format for each installed database. Don't copy a server's live data directory. Separately timed dumps while apps are writing don't form a recovery point.
5. Save the matching files and private configuration before allowing any writers back. Encrypt the set, keep a copy away from the deployment and verify checksums and completeness. Mark a failed or interrupted set unusable.

## Restore with the same release

> [!WARNING]
> A restored workshop can reconnect to equipment on startup. Keep the original stopped. Isolate the destination from printers, integrations, the live tailnet and live storage before starting anything. Never let two installations reach the same machines.

1. Use empty, private destinations. Verify the backup against your checklist. Restore the same product, versions, app selection, origin and keys. Don't use key replacement to silence a mismatch: it can discard saved credentials.
2. Restore whole SQLite directories on persistent local disk, not a network share. Start only the destination database servers for PostgreSQL. Restore each export to its matching empty database with the right owner, for example with `pg_restore` and `--exit-on-error` for a custom dump.
3. Restore the exact Library files, catalog and destinations together. Check mounts, permissions and every database selection before starting the apps. For Helm, check the claims and the connection details in `existingSecret`. For Compose, check the project and all overrides.
4. If the Host was restored to a different point from its peers, keep access blocked. Old permissions and device bindings may no longer be valid. Use a new grant history UUID for the workflow and reconcile access, bindings and file references before reopening. If you can't reconcile them, restore a complete matching set.

## Check before reopening

Start only the restored installation, still isolated. Check `/health` for the workshop and `/api/filament/health` for Filament. Health alone doesn't prove the right data came back.

- Sign in at the original name. Verify the Admin roster, Member restrictions and signed-out access. If asked to set up again, stop and check the Host database.
- Open a known spool and check its weight, location and label. With Projects, open a known saved file and check its contents, not just the listing.
- Check private logs for key or migration errors. Review restored network access and credentials for changes made since the backup. Don't send or replay equipment commands as a test.

If any check fails, keep traffic blocked and preserve the original data. Correct the mapping or retry with a verified backup. For a rehearsal, shut down the isolated copy before returning to the original. For a real recovery, confirm the old installation can't restart before reconnecting the replacement.
