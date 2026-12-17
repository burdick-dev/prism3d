# Check a 3MF round-trip

Before relying on part-level storage for Projects ([ADR 0023](../adr/0023-project-app.md), [#15](https://github.com/burdick-dev/prism3d/issues/15)), use one 3MF downloaded normally from MakerWorld and one from Printables. Use models you have permission to test. Keep the packages and any private listing details out of Git.

For each sample:

1. Open the original in a slicer that understands its project settings. Note the slicer and version, the plates and objects, their placements, and the settings the file carries.
2. Save a baseline copy without editing anything. Then move one object on a plate without editing its geometry and save a separate 3MF in the same slicer. The baseline separates changes made by the first save (such as adding default slicer settings) from changes made by moving the object.
3. Rebuild the packages from their content-hashed parts and compare the revisions. Run from the repository root with Python 3:

   ```sh
   python3 scripts/3mf-roundtrip.py original.3mf rebuilt.3mf --revision baseline.3mf
   python3 scripts/3mf-roundtrip.py baseline.3mf baseline-rebuilt.3mf --revision rearranged.3mf
   python3 scripts/3mf-roundtrip.py rearranged.3mf rearranged-rebuilt.3mf
   ```

   The output paths must be new. The script checks that every part has the same path and SHA-256 in the rebuilt archive. ZIP compression and container metadata can differ. With `--revision`, `reused_part_count` includes files whose bytes match a part at **any** path in the first archive supplied, while `new_unique_part_bytes` counts only distinct new part contents. These are uncompressed part bytes, not a prediction of S3 charges or ZIP size. Check the changed paths to see whether the slicer rewrote a mesh or just the plate data and previews.

4. Reopen the rebuilt files in the same slicer. Compare each one with its corresponding input. Check the same plates, objects, placements, and settings. Report any missing data or unexpected defaults even if the package check passed.

This check reads local samples only. It does not validate model semantics or implement upload, object storage, or the Projects import flow. Record results separately for each site; a slicer fixture can check the tool, but it does not count as a download from either site.

## First measurements

The original downloads and both saved revisions of each sample rebuilt with matching part paths and hashes. The table compares the two saves from the same slicer (before and after moving one object).

| Sample | Parts reused | New compressed payload | What changed |
| --- | ---: | ---: | --- |
| MakerWorld, saved as a Bambu-style project | 18 of 21 | 43,597 of 18,777,645 bytes (0.23%) | The mesh part was unchanged. Placement and two previews changed. |
| Printables, saved as a PrusaSlicer project | 4 of 7 | 945,486 of 946,356 bytes (99.91%) | Placement shares an XML part with the mesh. The parsed mesh was unchanged, but the whole part changed, along with settings and the thumbnail. |

Compressed sizes are from the slicers' ZIP entries, not from an object store. These two samples show why part-level deduplication should not promise savings for every revision: it works when the slicer separates geometry from placement.

Both original downloads also passed an import and download through Caddy, Projects, and a disposable RustFS bucket. The downloaded packages again matched every original part path and hash. Reopening those downloads in the slicer UI is a separate check and has not been verified.
