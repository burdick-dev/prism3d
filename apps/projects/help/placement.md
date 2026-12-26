---
id: projects.placement
title: Choose where a project is kept
---

Open the project in **Library** and choose **Placement**. You need write access to that project, even if you administer the workshop. A Member with write access can approve a move. A [new storage default](help:projects.storage-locations) affects new projects only.

Use **Move project** for a one-time move. For an automatic move, choose **Choose policy** and pick a rule that starts at the project’s current location. If none are available, ask an Admin to check the locations and policies in Settings. Selecting a policy opens a preview. It does not reserve space or approve anything.

## Review the whole project

- **Stay here:** The rule has no move or its condition has not been met. A rule with a condition can move the project later if you approve it. Age starts at the newest retained save. A space rule uses the remaining storage budget at the source, not free disk space.
- **Would move:** Check the destination, rule version, number of distinct stored versions and estimated charge. The estimate includes originals and package parts across all retained revisions. It counts shared parts once within the project but does not assume another copy will save space.
- **Placement blocked:** Check the location and reason. Restore access or make room for the entire copy, then review again.

Choose **Approve placement** only if you want this exact rule to apply. **Cancel** leaves the existing assignment alone. A change to project contents, membership, pins, snapshots, production holds, location or policy can require another review.

## Check a move or withdraw approval

**Check status** reads the current assignment and the project’s record of the operation. Approval and admission to copy are not completion. Until the switch commits, the source remains active. A blocked copy or switch can resume at the same destination after access, integrity or capacity is restored. **Withdraw approval** stops that operation; confirm the operation before withdrawing.

If a reply is lost, check status before doing anything else:

- If Storage has an assignment but the project has no matching receipt, that assignment cannot move the project. Withdraw it or review again only if you still want the move.
- If withdrawal was interrupted, use **Retry withdrawal** to release the holds for that operation only. If the assignment and receipt are both gone, you are done. Do not withdraw a replacement to finish an older request.
- After a confirmed switch, only the new location is active. If it goes offline, restore that destination. Do not repeat the move or use an older copy. A switch never authorizes deletion of the source.
