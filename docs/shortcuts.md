# Glaykuku Keyboard Shortcuts

> Auto-generated from `apps/desktop/src/bar/shortcuts.ts`. Do not edit manually; run `node scripts/gen-shortcuts-doc.mjs`.

| Scope | Shortcut | Command ID | Description |
| :--- | :--- | :--- | :--- |
| `global` | `Alt+Space` | `global.toggle` | Show or hide the Glaykuku command bar (fallback: Alt+Q; never Ctrl+Space) |
| `bar` | `Enter` | `bar.executePrimary` | Execute primary action (actions[0]) or confirm dangerous action |
| `bar` | `Ctrl+Enter` | `bar.executeSecondary` | Execute secondary action (actions[1]) |
| `bar` | `Alt+Enter` | `bar.executeAlternate` | Open file location / item properties action |
| `bar` | `Ctrl+K` | `bar.openFlyout` | Toggle the on-demand ActionFlyout menu for the active candidate |
| `bar` | `ArrowDown` | `bar.nextResult` | Select the next candidate result |
| `bar` | `ArrowUp` | `bar.prevResult` | Select the previous candidate result |
| `bar` | `Tab` | `bar.tabCycleOrComplete` | Accept ghost completion (single result) or select next candidate |
| `bar` | `Shift+Tab` | `bar.shiftTabPrev` | Select the previous candidate result |
| `bar` | `ArrowRight` | `bar.rightCompleteOrFlyout` | At caret end: accept ghost completion if present, otherwise open ActionFlyout |
| `bar` | `Ctrl+1..9` | `bar.quickSelect` | Execute the Nth candidate primary action directly in inline mode |
| `bar` | `Ctrl+C` | `bar.copyCandidate` | When no input text is selected, copy the active candidate title/path |
| `bar` | `Escape` | `bar.escape` | Clear query if non-empty, otherwise hide the bar (never intercepted during IME) |
| `flyout` | `ArrowDown` | `flyout.next` | Move highlight to the next action in ActionFlyout |
| `flyout` | `ArrowUp` | `flyout.prev` | Move highlight to the previous action in ActionFlyout |
| `flyout` | `Enter` | `flyout.execute` | Execute the highlighted action in ActionFlyout |
| `flyout` | `Escape` | `flyout.close` | Close ActionFlyout and return focus to the command bar |
| `detached` | `Escape` | `detached.close` | Collapse DetachedView back to the single-row command bar |
