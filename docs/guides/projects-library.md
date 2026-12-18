# Set up Projects Library

From your Prism3D checkout, start the workshop as usual:

```sh
docker compose up --build -d
```

Compose creates a private RustFS bucket for the Library and manages its local credentials. There are no keys to copy or profile flags to add. Neither the RustFS API nor its console is published.

**Upgrading an existing Library:** keep the same deployment settings, keys and mounts. Projects registers the existing destination as the default and binds existing projects to it without copying their files. Don't remove or change an existing `PROJECT_S3_*` destination to switch buckets. A mismatched destination is unavailable, not a replacement for the original. Back up Postgres and storage before upgrading, and upgrade all Projects instances together.

## Import a model

Library uses your Prism3D profile and requires sign-in.

1. Choose **Import this model** on a Discover result. The original listing opens in a separate window or tab. If it doesn't open, use the site link in the import dialog.
2. Sign in on the original site if needed, pick a print profile and download the `.3mf`.
3. Return to Discover. Check **Save to**, then drop the completed file into the dashed box or use **Choose file**. If your browser's Downloads panel supplies a link instead of a file, drag from your file manager instead.

Choosing or dropping one 3MF (up to 64 MiB) starts the import immediately. Your local copy stays on your device. If the connection drops, use **Retry import** so the server can recognize a save that already succeeded. If you dismiss the error, **Resume import** on that search result brings the attempt back. After leaving the results, check Library before starting over.

For a file you already have or to enter your own attribution, open **Projects → Library → Import 3MF**. Choose the file, paste the listing URL, check **Save to** and select **Save project**. Leave the name, creator or license blank to use information in the 3MF when available.

Both paths open the saved project. Use **Download 3MF** on its page to open the saved revision in your slicer.

The Library lists one row per project, with the embedded cover and a short description when available. Open a row to see the full description, attribution and saved file. The selected Discover result supplies a preview or excerpt when the file lacks one; Prism3D doesn't open the listing to fill in missing details.

Opening a project saved before this feature starts reading its embedded details from the saved revision. If the page opens before slower storage responds, it checks for those details in the background. If storage is unavailable, reopen the project once storage is reachable again. You don't need to re-upload the file.

If Library says storage is unavailable, run `docker compose ps -a projects rustfs` and `docker compose logs project-storage-init rustfs`. If an existing credential pair is incomplete, RustFS refuses to serve the bucket. Restore the original credentials from backup; Compose does not replace them. Discover still starts and its [search keys](discover.md) are separate. `docker compose up --wait` reports the failed storage startup even when Discover is available.

The `projects_blobs` Compose volume holds the files and Postgres holds the Library records. Back up both and keep the `project_storage_keys` credentials volume with the workshop. Don't run `docker compose down -v` on a workshop you want to keep.

## Storage locations

Open **Settings → Projects → Storage locations**. Any signed-in workshop member can add a location, rename it or change the default. Use only storage trusted by the whole workshop. People with direct access to a bucket or folder can read its contents outside Prism3D.

**Make default** suggests that location for new projects. With multiple locations, **Save to** lets you override it for an import. If a location is unavailable, restore access or explicitly choose another. Changing the default never moves a project or redirects an import already in progress.

To move an existing project, open its detail page and choose **Move project**. You need write access. Confirm the source and destination. Projects copies all revisions and verifies the stored parts before switching the project to the new location. If verification fails, the original stays active. Fix the storage problem and use **Retry move**.

Moving a project does **not** reclaim disk space. Source parts may be shared with other revisions; Projects leaves them in place. **Remove location** unregisters a connection without deleting its data. You can't remove deployment storage, the default, or a location still needed by a project or active transfer.

### Connect an existing S3-compatible bucket

Choose **Add location** and, if prompted, **S3-compatible**. Enter a friendly name, endpoint, bucket name, region and access keys. Leave the endpoint blank for Amazon S3. For a custom endpoint use HTTPS, or use HTTP only between trusted machines on a private network. **Test and save** checks bucket access. The check doesn't write an object, so make sure the account also has upload and download permissions.

Use a private bucket and credentials scoped to it. For Amazon S3, the connection check needs `s3:ListBucket`, and saving and downloading files need `s3:PutObject` and `s3:GetObject` for the `parts/sha256/` prefix. The connection applies to all profiles in the workshop; their Library records remain private to their profiles. Saved credentials are encrypted on the server and never shown again. Keep the `project_storage_settings_keys` volume securely backed up, separately from the database backup.

Use **Manage** to rotate the keys for the same bucket. To switch buckets, add a separate location and move projects explicitly. For a deployment-managed connection, rotate the keys where the deployment was configured.

### Add a server folder or mounted NAS

Create an empty, private directory on the server. Make it readable and writable by the Projects service (UID `10001` in Compose). On Linux or macOS, set `PROJECT_STORAGE_ROOTS` to a JSON object mapping friendly folder names to absolute paths **inside the service**. For example, in `compose.override.yaml`:

```yaml
services:
  projects:
    environment:
      PROJECT_STORAGE_ROOTS: '{"Workshop NAS":"/mnt/models"}'
    volumes:
      - type: bind
        source: /srv/nas/prism3d
        target: /mnt/models
        bind:
          create_host_path: false
```

Mount the NAS before starting Projects. Recreate the service with `docker compose up -d --no-deps projects`, then choose **Add location → Filesystem**, enter a location name, select **Workshop NAS** and choose **Test and save**. The browser sees only the configured folder names. Roots must not overlap or use symlinks. The filesystem must support atomic no-replace renames and syncing directories.

This is managed storage, not an Inbox. Don't edit its files or put downloads in it. Back up the entire directory, including the hidden `.prism3d-projects` identity marker. A missing or different marker makes the location unavailable. Keep the configured folder name stable; change the display name in **Manage**.
