# Set up Projects Library

From your Prism3D checkout, start the workshop as usual:

```sh
docker compose up --build -d
```

Compose creates a private RustFS bucket for the Library and manages its local credentials. There are no keys to copy or profile flags to add. Neither the RustFS API nor its console is published.

If you previously set `PROJECT_S3_*` variables to point at the bundled RustFS container, remove those old overrides to use the automatically provisioned bucket. Don't remove deployment settings for a separate bucket that already holds your Library.

## Import a model

Library uses your Prism3D profile and requires sign-in.

1. Choose **Import this model** on a Discover result. The original listing opens in a separate window or tab. If it doesn't open, use the site link in the import dialog.
2. Sign in on the original site if needed, pick a print profile and download the `.3mf`.
3. Return to Discover. Drop the completed file into the dashed box, or use **Choose file**. If your browser's Downloads panel supplies a link instead of a file, drag from your file manager instead.

Choosing or dropping one 3MF (up to 64 MiB) starts the import immediately. Your local copy stays on your device. If the connection drops, use **Retry import** so the server can recognize a save that already succeeded. If you dismiss the error, **Resume import** on that search result brings the attempt back. After leaving the results, check Library before starting over.

For a file you already have or to enter your own attribution, open **Projects → Library → Import 3MF**. Choose the file, paste the listing URL and select **Save project**. Leave the name, creator or license blank to use information in the 3MF when available.

Both paths open the saved project. Use **Download 3MF** on its page to open the saved revision in your slicer.

The Library lists one row per project, with the embedded cover and a short description when available. Open a row to see the full description, attribution and saved file. The selected Discover result supplies a preview or excerpt when the file lacks one; Prism3D doesn't open the listing to fill in missing details.

Opening a project saved before this feature starts reading its embedded details from the saved revision. If the page opens before slower storage responds, it checks for those details in the background. If storage is unavailable, reopen the project once storage is reachable again. You don't need to re-upload the file.

If Library says storage is unavailable, run `docker compose ps -a projects rustfs` and `docker compose logs project-storage-init rustfs`. If an existing credential pair is incomplete, RustFS refuses to serve the bucket. Restore the original credentials from backup; Compose does not replace them. Discover still starts and its [search keys](discover.md) are separate. `docker compose up --wait` reports the failed storage startup even when Discover is available.

The `projects_blobs` Compose volume holds the files and Postgres holds the Library records. Back up both and keep the `project_storage_keys` credentials volume with the workshop. Don't run `docker compose down -v` on a workshop you want to keep.

## Connect an existing S3-compatible bucket

Before importing the first file, a signed-in workshop member can open **Settings → Projects → Storage**, choose **Connect an existing bucket**, and enter its endpoint, bucket name, region, and access keys. Leave the endpoint blank for Amazon S3. For a custom endpoint use HTTPS, or use HTTP only between trusted machines on a private network. Choose **Test and save** to check the connection before replacing the current one.

Use a private bucket and credentials scoped to it. For Amazon S3, the connection check needs `s3:ListBucket`, and saving and downloading files need `s3:PutObject` and `s3:GetObject` for the `parts/sha256/` prefix. The connection applies to all profiles in the workshop; their Library records remain private to their profiles. Saved credentials are encrypted on the server and never shown again. Keep the `project_storage_settings_keys` volume securely backed up, separately from the database backup.

Once the Library contains a file, you can rotate the keys for the same bucket in Settings, but you cannot change the destination. Switching buckets doesn’t move files; it requires a Library migration.

If your deployment already supplies an external bucket directly, Settings shows it as managed by the deployment. Manage that connection where it was configured, rather than changing the bucket out from under an existing Library.
