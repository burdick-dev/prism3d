// How a material is named on every screen. The catalog and Bambu Lab's printers name a support
// filament by the material it supports and "-S": "PLA-S" is Support for PLA.

const SUPPORT = /^(.+)-S$/;

/** A material as a screen names it: "PLA-S" reads "PLA Support"; any other as it is. */
export const materialName = (material: string) => material.replace(SUPPORT, "$1 Support");

/** Whether a material is a support's code, such as "PLA-S", and not the material it supports. */
export const isSupport = (material: string) => SUPPORT.test(material.trim());
