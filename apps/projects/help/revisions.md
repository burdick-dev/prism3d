---
id: projects.revisions
title: Open files and find revisions
---

Open a [saved project](help:projects.find-project) and go to **Files**. A file can have several saved versions, called revisions. Two files with the same name can have different histories.

## Find the file

1. In the **File browser**, search by filename, model, file type or published path. Earlier filenames work too. **Pinned** finds files with at least one pinned revision. **All files** clears the filters and selection.
2. Look under **Models** for related files. **Project files** holds files with no assigned model. Where available, **Folders** shows the last published working paths, not a live view of the disk.
3. Select the file for its latest save. Choose **Show all … revisions** for the full history or follow a numbered link in the revision map.

If a bookmark says a revision is unavailable, the project may still be there. Check the filename and revision number under **Files** before downloading. If the history failed to load, choose **Try again**. Don't assume the latest save is the one you wanted.

## Read the revision map

The arrow points from the version someone edited to the version they saved. **Tip** marks the end of a branch. Use **Branched** to find files with more than one tip.

![Revision 1 leads to 2. Two arrows lead from 2 to revisions 3 and 4, both marked Tip.](revision-map.png "To open the first of the two edits to revision 2, choose r2 → r3. Revision 4 didn't replace it.")

**From revision** refers to an edit of this file. **Made from** and **Used in** connect it to other files. Choose **Trace** to follow recorded inputs and outputs, then **Open in history** to jump to the exact save.

## Check and download a save

- Expand **Attribution** on the revision to check its creator, source and license. The project summary describes only the initial file.
- Choose **Preview** to inspect a supported file. Drag a model or use the arrow keys to rotate it. If a preview isn't available, download the file and open it in a trusted application.
- Choose **Download** on the revision you want. On the initial file, **Download original** gives you the exact import. **Download 3MF** rebuilds a package from saved parts and can give a different checksum. An older import may have only the rebuilt copy.

## Keep an edit or a separate copy

If you have read access, you can inspect and download saves. To change the project you need write access.

- Choose **Save revision** on the version you edited, select your file with the same extension and confirm. Choosing an earlier revision can start a branch. Use **Add file** for a separate history, such as another print profile.
- To start independent work, use **Library → Projects → Add to Library → From a saved revision**. Choose a private project you can edit and the exact save. Choose **New project** or **New model**, name it, check the destination and choose **Save to Library**. This needs a retained original and doesn't follow later edits.
- To remember the latest saved revision of every file together, open **Snapshots**, name the selection and choose **Create snapshot**. Filters don't limit the snapshot. Save any outside edits first.

To return to a particular save without making a copy, [link it to My Designs](help:projects.my-designs).
