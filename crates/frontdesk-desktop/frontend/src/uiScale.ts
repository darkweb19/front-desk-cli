/**
 * The app's text size zoom. Pointer and element coordinates are in the visual
 * viewport, while a fixed layer inside the zoomed app is positioned in its
 * unscaled layout space, so divide by this before placing one.
 */
export function uiScale(): number {
  return Number.parseFloat(
    getComputedStyle(document.documentElement).getPropertyValue("--frontdesk-ui-scale"),
  ) || 1;
}
