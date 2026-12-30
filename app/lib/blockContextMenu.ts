/**
 * Turns off the WebKit context menu, whose **Reload** item users must not see.
 *
 * Called once by both page entries. Development builds keep the menu for
 * **Inspect Element**.
 */
export function blockContextMenu(): void {
  if (import.meta.env.DEV) return

  document.addEventListener('contextmenu', (event) => {
    event.preventDefault()
  })
}
