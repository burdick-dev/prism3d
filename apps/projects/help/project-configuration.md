---
id: projects.project-configuration
title: Set revision policies
---

Open **Settings → Library → Project configuration → Revision policies**. A policy controls how Projects saves outside edits and shows file history. It applies to everyone working on the selected files, not just your profile.

## Choose who the rule affects

1. Only Admins can set **Policy scope** to **Workshop** or a named [storage location](help:projects.storage-locations). For one project, an Admin chooses **Project**. Members go straight to the project picker. Either role needs write access to the project.
2. Select the project if needed, then **File kind**. For example, you can capture mesh edits automatically while keeping documents under manual review.
3. Check where the current rule comes from. A project rule overrides its location’s rule, which overrides the workshop rule. Moving a project can change its inherited rule.
4. Review the choices below and choose **Save policy**. This replaces the entire rule for that file kind at this scope. **Reset policy** removes the override or restores the built-in defaults at workshop scope.

If someone changed the rule, choose **Reload policies** to discard your edits and review the latest settings. Saving a policy does not start a scan.

## Capture outside edits

**Manual review** is the default. Under **External changes** in the project, review edits before accepting them. For automatic capture, choose when a change to a tracked working copy is due:

- **Every settled edit** saves a stable edit on the first scan that sees it.
- **After a quiet period** waits until the file has been unchanged for the chosen number of minutes.
- **At a scheduled interval** checks the time since the file’s last saved revision. A scan saves only changed content.

Projects checks about once a minute while a writer has the project in view. **Scan again** checks now. New files, renames and missing files still need review. Scans cannot recover edits overwritten between checks.

## Group history

**History display** shows individual revisions by default. **Group by session** starts a new group after a branch or an idle gap. **Minutes** sets that gap and any timed capture rule. Grouping doesn’t renumber revisions.

## Protected history

**Retention** is a preview. It does not delete files or free space. Keep all revisions, the last number of revisions or days you specify, or choose **Progressive** for fewer checkpoints as saves age.

The preview protects originals, branch tips, pinned revisions, recorded inputs and revisions needed by snapshots or production records. Open the file’s [revision map](help:projects.revisions#read-the-revision-map) to find a save. Choose **Pin** in history to protect it and its dependencies. Even revisions outside the rule remain downloadable.
