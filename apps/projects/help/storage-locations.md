---
id: projects.storage-locations
title: Set up Library storage
---

If **Add to Library** is missing or an import offers **Set up Library**, ask a workshop Admin to open **Settings → Library → Storage locations**. Only Admins can manage destinations. This does not give them access to someone else’s private projects.

A fresh installation normally has **Workshop Library** on the server’s local disk. If it is **Connected** and marked **Default**, you can [add files](help:projects.import) without setting up a bucket or another folder.

## If no location is available

- If the list failed to load, choose **Retry storage settings**. If access is denied, check that you’re signed in as an Admin.
- If a known location is **Unavailable**, ask the operator to check the original mount, permissions or bucket access. Restore access to that destination before retrying. A new default won’t make old projects available.
- If there are no locations and no **Add location** button, ask the operator to make a server folder or private bucket available. If this installation previously held projects, check the [backup and recovery information](help:help.backups) first. Don’t use an empty replacement to try to recover files.

## Add a location

Choose **Add location** and give the destination a recognizable **Name**. The choices depend on what the operator has made available.

- **Filesystem:** Choose a **Server folder**. This is a private folder on the Projects server, not on your computer.
- **S3-compatible:** Use a fresh, empty, private bucket approved for this installation alone. Enter the endpoint, bucket, region and both keys. Leave the endpoint blank for Amazon S3.

Choose **Test and save**. Check for **Connected**, then choose **Make default** if needed. Reopen **Add to Library** and check **Save to**. With multiple locations you can choose a different one for that import.

> [!WARNING]
> Someone with direct access to the folder or bucket can read project files outside Prism3D. Do not share the destination with other writers.

## Change or move storage

Use **Manage quotas and storage policies** to open [Storage settings](help:settings.storage). The suggested destination for a new policy is separate from the default for new Library projects. Saving a policy does not authorize moving any project.

**Manage** lets you rename a location or, for a private bucket, replace both keys without changing the destination. If another Admin changed the settings, **Reload storage settings** discards your edits so you can review the current list.

Changing the default affects new projects only. To move an existing project, open it with write access, choose **Move project** and confirm the source and destination. If verification fails, the original stays active. Fix the storage problem and choose **Retry move**.

You cannot remove a default or a location still in use. Wait for transfers to finish. Removing an eligible location unregisters it; it does not erase the files.
