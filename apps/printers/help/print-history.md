---
id: printers.print-history
title: Decide when a print counts in history
---

An Admin sets **Record a print at** in **Settings → Printers → Print history** for the whole workshop. The threshold applies to new jobs only, including prints started outside Prism3D. It does not change active or past jobs.

| Choose | When the job counts |
| --- | --- |
| Printer acceptance | The printer reports the job printing or paused. Uploading a file alone does not count. |
| First filament flow (default) | Moonraker reports filament used. Heating, elapsed time and estimates do not count. |
| Successful completion | The printer reports success. A canceled, interrupted or failed attempt does not count. |

For Bambu Lab and PrusaLink printers, choose **Printer acceptance** or **Successful completion**. They do not supply the measurement needed for **First filament flow**.

A job that already crossed the threshold still counts if it stops early. If another Admin changes the threshold while you’re editing, review the updated value before choosing again.

**Timelapse capture settings** opens separate recording options for each printer. Changing the history threshold does not start a recording.
