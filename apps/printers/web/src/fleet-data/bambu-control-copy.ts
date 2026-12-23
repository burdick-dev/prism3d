const monitoringOnly = "Monitoring only";

/** Shared Bambu status wording across the card and the setup and edit forms. */
export const bambuControlCopy = {
  monitoringOnly,
  manualAction: "I checked Developer Mode",
  verified: {
    title: "Developer Mode is on",
    detail: "Prism3D can monitor and control this printer.",
  },
  off: { title: monitoringOnly, detail: "Developer Mode is off" },
  unverified: { title: monitoringOnly, detail: "Developer Mode not verified" },
  manual: { title: "Controls enabled manually", detail: "Not verified by Prism3D" },
};
