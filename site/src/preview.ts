// Only the Git-connected review project builds on Pages. Release artifacts
// are built by GitHub Actions, even though Pages serves both sites.
function previewBuild() {
  if (process.env["CF_PAGES"] !== "1") return;
  const commit = process.env["CF_PAGES_COMMIT_SHA"];
  if (!commit || !/^[a-f0-9]{40}$/i.test(commit)) {
    throw new Error("Expected the Pages build commit in CF_PAGES_COMMIT_SHA");
  }
  return {
    commit: commit.slice(0, 7),
    date: new Date().toISOString().slice(0, 10),
    released: process.env["PRISM3D_SITE_RELEASED"] === "true",
  };
}

export const preview = previewBuild();
