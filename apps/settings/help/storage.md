---
id: settings.storage
title: Manage storage and low-space warnings
---

Open **Settings → Storage** as an Admin. Start with the local disk. You don’t need a bucket or a network share. Managing a destination doesn’t give you access to anyone’s private files.

## Add or check a destination

Choose **Add destination**. The choices depend on what the server operator has made available.

- **Approved mount**: select a folder from the list. This is an empty, dedicated folder on the server, not a path on your computer.
- **S3-compatible bucket**: use the approved endpoint, region and empty private bucket. Leave the endpoint blank for standard Amazon S3. Enter both keys and choose **Test and save**.

Use **Check all** to refresh the list, or open one destination and choose **Check again**. A successful check confirms the destination’s identity now. It can’t promise that the next write will fit or that the bucket will accept it.

To change keys, open the bucket and choose **Replace credentials**. Enter the new pair. A failed check leaves the original pair in place. If the connection drops while saving, reload before trying again.

## Limit usage or get a warning

**Edit quota** sets a hard limit. It can’t raise a limit set by the server operator. Pending writes already count toward usage. Lowering the quota stops new writes that no longer fit; it doesn’t delete files or cancel accepted writes.

**Edit warning** lets you choose one rule for each destination:

- **Off**: no low-space warning.
- **GiB**: warn when the remaining budget is at or below this amount.
- **Percent**: warn at or below this percentage of the effective limit. A positive limit is required. If the limit doubles, the warning amount doubles too.

For example, at a limit of 100 GiB, 20% and 20 GiB warn at the same point. The budget can run low earlier if the disk is shared. A bucket can have a known budget without reporting physical free space. **Unavailable** means the destination could not be checked, not that it is full. Warnings work without a notification provider and don’t move anything.

## Decide where files go

**Default for new content** suggests a starting destination for new policies. It doesn’t override an app’s own choice. With Library installed, **New projects** changes the Library default only for future projects. Existing projects stay where they are.

A **Storage policy** names a starting destination. Leave the rule off to keep content there, or choose a second destination and a trigger: age or the starting location’s remaining budget. Review the change before saving. Saving a rule doesn’t approve a move. The app that owns the content decides what’s eligible. A project writer reviews the entire project in Library before approving it. Editing a policy requires fresh approval.

## If a move can’t finish

Before the switch, the original remains in use. Restore the missing mount, check the bucket keys, or make room at the destination. After the switch, restore the new destination instead. Prism3D will not silently use an old copy. An active reader may still need the old bytes, so don’t expect space to return immediately.

Never substitute an empty folder for an unavailable one. Only remove an unused destination. Removal unregisters it; it doesn’t erase its files. Moving files is not a [backup](help:help.backups).
