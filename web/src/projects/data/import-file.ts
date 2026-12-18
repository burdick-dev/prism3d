const maxFileBytes = 64 * 1024 * 1024;

export function fileProblem(files: ArrayLike<Pick<File, "name" | "size">>, hasFolder: boolean) {
  if (hasFolder) return "Drop a single .3mf file, not a folder.";
  if (!files.length) return "Drop the downloaded file, not a link or image from the listing.";
  if (files.length !== 1) return "Choose one 3MF file at a time.";
  const file = files[0];
  if (!/\.3mf$/i.test(file.name)) return "Choose a .3mf file from your device.";
  if (!file.size) return "This file is empty. Wait for the download to finish and try again.";
  if (file.size > maxFileBytes) return "Choose a 3MF file up to 64 MiB.";
  return null;
}
