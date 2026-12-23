# User interface

> Status: draft. Principles first; exact values may be tuned while building the MVP.

## 1. Principles

The board should feel like a calm, dense tool, not a dashboard.

- **Compact.** Many cards fit on one screen. A card is a small block: ID, title and a few quiet details. No large padding, no oversized badges, no empty decoration.
- **Minimal.** Few colors, thin borders, no shadows or gradients. Color carries meaning (status, priority, overdue), never decoration.
- **Clear.** One font, two or three text sizes, consistent alignment. Everything important is readable at a glance; details live in the card editor.
- **Columns.** Full-height columns with a common default width and a header: status dot, name, card count, actions. The board scrolls horizontally as needed. Use **View** to fit columns to the available width.
- **Keyboard and accessibility.** Visible focus, semantic HTML, WCAG AA contrast in every theme.
- Show focus outlines only for keyboard focus. Pointer interactions leave no focus outline.

### Card layout

```
┌───────────────────────────────┐
│ ● To do Platform #42  ▲ high  │  ← status, optional area, task number, priority
│ Alert when the backup is old  │  ← title, the only prominent text
│ @coder-bot · backups · Dec 20 │  ← optional line: assignees, tags, due date
│ Dec 16                        │  ← creation date
└───────────────────────────────┘
```

Cards reserve two lines for the title and one line for optional details, so cards have equal height. Longer titles and details are truncated with the full text available on hover.

The bottom of each card shows its creation date in small, muted text. **Settings → Appearance → Date format** offers **Short** by default (for example, `Dec 16`) plus **Day/month (16.12)** and **Month/day (12/16)**, both independent of browser locale. A saved `numeric` preference is read as day/month. It applies to creation dates on cards and due dates on Board and Table.

### Visual standard

Use `StatusMark` for a status. It pairs a dot in the column color with the column name. In the edit-window header the dot comes before the ID and the status name is available to assistive technology.

Use `PriorityMark` for a priority. It pairs the name with a triangle. Critical uses red, high uses yellow, medium uses blue, and low and custom priorities use gray by default. Reuse these components everywhere in new UI, including the selected value and the options in a field.

Cards and table rows display `#42` by default and show the full task ID `TL-42` on hover. **View → Task ID format** switches both views to full IDs. The edit window and **Copy ID** use the full ID.

### Responsive layout

From a 360 px phone to a wide desktop. Columns keep their width and snap while scrolling sideways on small screens; the top bar wraps; dialogs become bottom sheets. The page itself never scrolls sideways.

### Motion

Light and quick: 120–200 ms ease-out transitions on hover and focus (at most a 1 px lift), fade/slide for popovers and lists, a short staggered fade-in of cards, and smooth theme changes. The card editor fades in and moves slightly into place while the backdrop dims. Dropdowns open over the surrounding UI without changing its layout. Everything non-essential is off with `prefers-reduced-motion`.

On cards and in the table, a halo expands from the triangle when animation is enabled for its priority. Only critical and high animate by default. All marks of the same priority stay in phase. With reduced motion, and in the editor and its options, the triangle has a faint static glow.

### Controls

The left side of the top bar shows **Tasklode / project / board**. With multiple boards, the board name opens a keyboard-accessible selector and the selection is reflected in the `board` URL parameter. Switching keeps the current board on screen until the next one has loaded, then fades it in; the browser's Back button returns to the previous board. The selector marks the current board and lists each ID with its open task count, excluding archived tasks and done statuses. A single board appears as text. Long names are shortened visually when space is limited. The browser tab is titled **project — Tasklode**. The project name defaults to the repository folder name. Set **Project name** in **Settings → Board**, or clear the field to restore the default. The top bar, browser tab, and repository switcher update without reloading.

In the background service, unavailable repositories appear disabled in the repository picker with the reason. Opening one directly shows the warning and a link back to the repository list.

The right side of the top bar holds the Git indicator, edit padlock, invalid-file counter when needed, and the settings gear. The invalid-file counter opens **Board diagnostics**; a task whose column no longer exists has a **Move to…** list there to return it to an existing column. Icon buttons have a screen-reader label and tooltip.

### Live updates

The visible board refreshes when task files, board settings, or users change on disk. Updates wait until a drag or save finishes. The board stays on screen and keeps its filter, hidden columns, selection, and scroll position. Background tabs pause updates and resume when visible. If the connection drops, the top bar shows **Offline** while Tasklode retries.

By default, when an existing Board card's file version changes between loads of the same board, a short accent outline draws attention to it. The bottom-right of its metadata row shows `@member · just now` when the update includes attribution, or `changed on disk` otherwise. The label fades out after about a minute. Changes by the current browser user are excluded. Set **Card activity** to **Label only** to hide the outline or **Off** to hide both. Both the system reduced-motion setting and the **Reduce motion** preference show the label without animation when activity is enabled and remove it when it expires.

### Column controls

Each column header has two icon buttons:

- **⋯ Actions**, grouped as *Column* (edit details: name, color, description, limit, auto-archive after a number of days; hide from view; delete when empty; the dialog says how many tasks still block it), *Items* (archive all) and *Position* (move left, move right). Hidden columns are personal and appear under an "N hidden" button.
- **+ Add task** opens the new-task dialog for that column; the task becomes a new Markdown file.

All headers reserve one line for the description, so their cards start at the same height. **Add task** also appears below the last card on hover or keyboard focus and stays visible on touch. It opens the same form as the header button. Click outside a column or task dialog to cancel it.

Drag the right edge of a Board column to resize it. Cards fill the available width. Focus the edge handle and use Left or Right to adjust the width. Double-click or press Enter to reset it to 320 CSS pixels. Widths range from 200 to 800 CSS pixels and are saved per board for the current member or locally in the browser when no member is active.

In **Board → View**, **Fit to screen** gives all visible columns the same width and recalculates it when the board is resized or visible columns change. The board scrolls horizontally at the 200 px minimum and can leave extra space at the 800 px maximum. The checkbox is saved per board. Turning it off in **View** restores the previous manual widths. Dragging a column edge or adjusting it with the keyboard turns off fitting and uses the fitted widths as the starting point.

The **Column width** slider sets one width for all columns, including hidden ones. **Reset widths** restores 320 px for all columns. Both controls turn off fitting.

An "Add column" placeholder follows the last column.

### Areas

Use **Settings → Board → Areas** to add, rename, or delete areas. Renaming updates assigned tasks, including archived tasks. Deleting asks for confirmation and clears the assignment from those tasks. The list is stored under `areas` in `.tasklode/config.yml`. When the list has entries, the task creation and edit forms offer an optional **Area** field. The card shows the selected area followed by the task number, for example `Platform #42`. Without an area it shows `#42`. The full ID remains available on hover and in card details.

### Settings

The gear opens a centered window up to 960 × 680 px with a 24 px margin and a left navigation rail. Below 640 px the window fills the screen and the navigation moves above the content. The backdrop darkens and blurs by 6 px while the window fades in and scales from 98% over 200 ms. Closing reverses that motion. Reduced motion opens and closes immediately. Close with Escape, the close button, or the backdrop. Focus stays inside and returns to the opener when the window closes.

The URL records the open section in `?settings=profile|appearance|members|board|git|about`.

- **Profile** shows the current member and whether Git email or the browser selection provided it. Pick a browser fallback, set a member's Git email, or add yourself to the registry. **Home board** chooses which board opens when the URL has no `board` parameter. Choose **First board** to use the list order. A link or preference pointing to a missing board also opens the first board.
- **Appearance** controls theme, style, light/dark mode, English, and reduced motion. The reduced-motion preference disables the priority ripple and non-essential animations even when the OS permits motion. **Open cards with** chooses single-click or double-click for Board cards and Table rows. **Keyboard shortcuts** controls `/` and card copy and paste shortcuts. **Card activity** controls how Board cards show recent external changes. **Show member avatars** is off by default. When enabled, Board cards, Table rows and Members can load GitHub avatars from `github.com` and its image CDN `avatars.githubusercontent.com`. Initials occupy the same space when a GitHub image fails to load. Members with only a GitLab username use initials because profile pages have no reliable username-based image URL.
- **Members** shows the ID, name, email, kind, and task count across all boards, including archived tasks. Search by ID, name, email or forge username and filter humans or agents. Add or edit a member and their optional GitHub and GitLab usernames in the side form. Public profile links open in a new tab. Change ID updates assignments. Remove asks before clearing them. The task-count link closes settings and filters the current board with `assignee:@id`. **Manage members…** at the bottom of the assignee picker opens this section.

  **Import from git history** previews human members from local Git authors. Choose which members to import and which emails to keep. GitHub and GitLab noreply addresses start selected. Check an individual personal email to keep it. Everyone who can read the repository can read addresses saved in `users.yml`.
- **Board** edits shared boards, columns, priorities, areas, and the ID prefix. Priority rename and removal update task assignments. Deleting a column requires that no task uses it.
  - **Boards** shows each board's ID, repository-relative folder, and task count, including archived tasks. **CLI default** marks the board used without `--board`. Set `default_board` in `.tasklode/config.yml` to choose that board. Use **Add board** to choose an ID and folder. Use the row menu to rename the ID, **Change folder**, or remove the board. Adding a board or changing its folder creates the selected folder if needed. Changing folders leaves existing files in place. The removal dialog confirms that the folder and files stay on disk. A comment inside the boards list can block a change that would drop it.
    Use **Add board from a file** to preview and import a repository-relative task list. Choose a format or let Tasklode detect it from the extension. The board ID defaults to the normalized file name without the extension, so `TODO-www.yml` becomes `todo-www`. The preview shows tasks by column and counts of skipped entries and problems. The migration header is enabled by default for Markdown, YAML, and todo.txt. CSV files are kept as-is.
  - **Priorities** lets you add or edit a priority using the column color picker and the **Animation** options **Default**, **On**, and **Off**. **Default** in either control restores the setting for that priority ID.
- **Git** shows changed files and the last commit and provides the manual commit form.
- **About** shows the version, repository path, access mode, and documentation links.

Personal preferences are stored per member in the repository. With no current member, the browser keeps them locally.

The **Task field mapping** list in **Settings → Board** shows the effective frontmatter keys. Edit `fields` in `.tasklode/config.yml` to change them.

### Card actions and copies

The board card's **⋯** button has a transparent background and a visible keyboard focus ring. It appears beside the task number on hover or keyboard focus and stays visible on touch. **Edit** is first and shows the Enter shortcut. It opens the same window as a double-click and opens it in view-only mode when editing is locked. The menu also offers **Open file**, **Copy file path**, **Copy link**, **Copy file**, move actions and **Archive**. Move actions place the card at either end of its column or at the bottom of another column. Archiving asks for confirmation.

**Copy file** remembers the source card in the current Board view. **Paste file** in a column's menu creates a new Markdown file in the board folder and gives it that column's status and a fresh ID. The title ends in ` - Copy`, then ` - Copy (2)` and so on when the destination already has the previous title. Each paste copies the current source body, tags, assignees and other task data. The copy starts with a new creation date and no rank. If a member is active, the copy records them as the author of the update.

When **Keyboard shortcuts** is enabled, **Ctrl/Cmd+C** copies the selected card and **Ctrl/Cmd+V** pastes into the column under the pointer or the focused column. Text selections and text fields keep their usual clipboard shortcuts.

### Moving cards

Drag cards within a column or to another one. The original slot stays as a dimmed placeholder, a translucent copy follows the pointer and an accent line marks the drop position. The card moves at once; if the server refuses, it goes back and the message is shown. Touch needs a short press (so scrolling still works); keyboard: focus a card, Space to pick it up, arrows to move, Space or Enter to drop, Esc to cancel. With a filter on, a card lands right after its visible neighbour; hidden cards keep their order. A move writes only the card's own file (status, `rank`, `updated`).

### Edit lock

The padlock in the top bar locks editing for this profile: no dragging, no adding, and only non-writing column actions. `tasklode serve --read-only` locks it for everyone using that server, and every change is refused by the server too.

### Filter bar

An input beside **View** under the view tabs filters both views. With **Keyboard shortcuts** enabled, press `/` to focus it. Press `Esc` in the focused input to clear it. Free words match ID, task number, title, area, tags and assignees; fields narrow it down: `tag:ui`, `assignee:@anna`, `priority:high`, `status:review`, `area:platform`, `due:overdue`, `due:none`, `start:2027-01-04` (as written), `start:none`; a leading `-` negates (`-tag:ui`); values with spaces go in quotes. The query is kept in the URL (`?q=`), so a filtered board can be shared as a link.

**Filter syntax** below the input shows examples.

- Use `TL-300`, `#300` or `300` for an exact match. A bare number alongside free text, as in `release 300`, is searched as text. Use `#300` or `id:300` to require the task number alongside free text.
- Use `TL-300-TL-335`, `TL-300-335`, `300-335` or `#300-335` for an inclusive range. Either bound can come first. Prefixes are case-insensitive, and omitting the prefix matches task numbers across all prefixes. ID terms use the stored ID even when a card displays an area beside its number.
- Separate IDs or ranges with commas, spaces or both to match any of them, as in `TL-300 TL-335` or `TL-300-305, TL-320`. The `id:` field also accepts ranges and comma-separated lists, such as `id:300-335` and `id:TL-300,TL-301`.
- Other terms must also match, as in `TL-300-335 tag:ui "release notes"`. Use `-TL-300` to exclude an ID or `-tag:ui` to exclude a tag.

On boards with legacy hyphenated prefixes, a short range can also match a literal ID with the same spelling. Repeat the prefix at both ends to specify the range unambiguously.

An unquoted `#3` or `TL-3` matches the task number or full ID exactly, regardless of case.

### Views

The **Board** and **Table** tabs sit between the top bar and the filter. The active tab has an accent underline. Left and Right switch tabs. Home and End go to the first and last tab.

Open **View** beside the filter to choose card fields and Table columns. Use the up and down buttons to reorder fields, including with Tab and Enter or Space. Card fields and Table column order follow the current member across boards. Table remembers hidden columns, including the task number, separately for each board. The title is always visible. Table's **Sort by** control uses the same sorting as the column headers.

On Board, open **View → Sort** to choose **Manual**, or sort each column by priority, due date, creation date, last update, task number, or title in either direction. Priority ascending follows the configured order (by default, Critical, High, Medium, Low). Cards without a value stay last in both directions. Ties follow manual order.

Use **⋯ → Sort** in a column to override View for that column. **Same as View** restores inheritance. The column heading shows a sort indicator when its order differs from View. These choices are personal and saved per board. Choose **Manual** to reorder within a column by dragging. You can still drag to another column. If it is sorted, the card joins the end of its manual order and appears according to its sort.

Table lists one row per task, including tasks in columns hidden from Board. By default it shows the task number, title, area, status with a colored dot, priority, assignees, tags, due date, and last update. Overdue dates are red. **Updated** shows a short time such as `2h ago` or `Dec 10`, with the full timestamp available on hover. The header stays visible while scrolling. The task number and title pin during horizontal scrolling when they lead the visible columns. Pinned columns can scroll partly out of view when their combined width would cover the other columns. Text that exceeds a column's width ends in an ellipsis and shows the full value on hover. When no tasks match, **Clear filter** clears the query and focuses the filter.

Drag the right edge of a table header to resize its column. With the resize handle focused, Left and Right adjust the width. Double-click the handle or press Enter to fit the header and the rows matching the current filter. Widths range from 56 to 800 CSS pixels and follow the current member across boards. With no member, the browser remembers them locally.

By default, click a row to select it and double-click to open the edit window. Choose **Single-click** to select and open it with one click. Enter or a touch tap opens the row in either mode. Up and Down move the selection. Live updates retain the selected task by ID while it remains visible and keep the current sort.

Select a column header to sort ascending, descending, then return to board order (column order, then rank). Status uses column order and priority uses the configured priority order. When sorting by **Area**, **Due**, or **Updated**, empty values stay last in both directions. Ties keep board order.

The URL uses `?view=table` for Table and omits the view parameter for Board. Without a view parameter, the app uses the last tab selected for that board, with Board as the initial default. Each board remembers its Table sort for the current member. A valid URL sort, such as `sort=priority` for ascending or `sort=-due` for descending, takes precedence and is saved for that board. With neither a valid URL sort nor a saved sort, Table uses board order and omits `sort`. A link can combine these parameters with `q` and `card`, for example `?view=table&sort=-due&q=priority%3Ahigh&card=TL-3`.

### Archived tasks

When the board has archived tasks, **Archived** beside the view tabs shows their count. It opens a filterable dialog with task IDs, titles, statuses, priorities, and the archive date when `updated` is available. **Restore** closes the dialog and returns the task to its original column. Click the backdrop to close the archive. The restored task briefly highlights in the current view when visible. With editing locked or the server in read-only mode, the archive remains available for browsing.

### Edit window

By default, click a card once to select and focus it and double-click to open the edit window. Choose **Single-click** to select and open it with one click. Click empty board space to clear the selection. Press Enter while a card has focus to open it in either mode. On touch, tap once to open it and press and hold to drag.

The centered modal has a dimmed backdrop and a header with the ID, file path, and **⋯ Card actions**. The title spans the top. Below it, the Markdown body sits to the left of the task fields (status, priority, assignees, tags, due date, and timestamps). On screens narrower than 600 px, the window fills the screen and the fields come before the body.

The menu offers **Copy ID**, **Copy link**, **Copy file path**, **Open in editor**, and **Archive**. The copied link keeps the current URL parameters, including the filter, view and sort, and sets `card=TL-3`. Opening a task uses the operating system's default app for Markdown. Archiving asks for confirmation, hides the card, and keeps its file in place. The edit lock and read-only server leave the copy actions available.

Close with Escape, the close button, browser Back, or a click on the backdrop. Escape, the close button, the backdrop, and opening a linked task ask before discarding a draft, including a typed note that was not added yet. Focus stays in the window until it closes, then returns to the card or row if it is visible. The window and its scrollable content show a focus ring for keyboard navigation.

Press Enter to save the title. If the new title matches another active task in the same column, a red alert appears near the top and the draft stays editable. The other fields save as they change. Edit the plain-text Markdown body with Save and Cancel. Open cards refresh in place. If there is a draft when the task changes on disk, **Reload** loads the latest version and discards the draft, while **Keep editing** preserves the draft and the original version for the next save. A stale save offers **Reload**. If the task is deleted or archived, the window reports that it no longer exists and disables editing.

**Notes**, below the body, displays the `## Notes` section. A long list scrolls on its own and opens at the newest note. **Add note** appends a dated line as the current member. When there is no current member, it uses the first human user in `users.yml` or `@me`. Finish or cancel a raw body edit before appending a note. The edit lock and read-only server leave the notes visible.

Click inside the Markdown body or Notes preview and press Ctrl+A (Cmd+A on macOS) to select that preview’s contents. Text fields keep their usual Select All behavior.

The task editor shows `## Handoff` as a highlighted block below the body preview. Cards with that section show a **Handoff** badge in a column named **Review**, with ID `review`, or marked `review: true` in `config.yml`.

Open **Advanced** in the card fields to save or clear **Start** and add or remove **Scheduled moves**. Use a date (midnight UTC) or an ISO timestamp with a time zone. **Only from** restricts the move to one source column. The panel shows the schedule without edit controls when locked. Board cards show **Starts** with the chosen date format and the full value on hover. A writable server executes moves and reports refusals in board diagnostics.

### Linked tasks

Add prerequisites, dependents, and suggested next steps from **Linked tasks** in the task editor. Search by full ID or title. Choose a linked task to locate and highlight it on its Board or in the archive. Board cards with prerequisites show a lock while waiting and a check once all prerequisites are done.

Select a Board card or choose **Show task links** from its action menu to display numbered arrows. Solid arrows run from prerequisites to the selected card. Dashed arrows run from the selected card to suggested next steps. Each line, arrowhead, and number uses the source task's priority color from **Settings → Board**, or the theme accent when there is no priority color. The same color highlights the target card edge and appears more subtly on the source. When several arrows end on one card, its highlight uses the first visible incoming arrow's color. Other cards dim while arrows are visible.

Arrows leave and enter card sides horizontally. Rounded turns lead into separate gutter lanes, and links cross intermediate columns through gaps between cards. Links within a column loop through its right gutter. Connections spread along shared card sides, and each number sits on the longest straight run with room for it.

Solid lines draw toward the target and dashed lines fade in with their dash pattern intact. Arrowheads and numbers appear after the lines. Reduced motion shows the complete arrows immediately. Click elsewhere or press Escape to dismiss the arrows. **Settings → Appearance** controls whether arrows show and how long they stay.

### Git status

The toolbar shows the current board’s Git branch and ahead/behind counts based on the locally known upstream. A dot marks changes in the current board folder or in `.tasklode/` settings when they share the same repository. Hover or focus the button for a summary with the count and up to three changed paths. Open it for the full list and an editable commit message. **Commit** stages and commits exactly the files shown in the preview. If the list changed since you opened it, Tasklode asks you to review it again. When the board folder is the repository root, files that are not tasks or settings are marked and can be left out. A file with both staged and unstaged changes blocks the commit until it is staged or unstaged as a whole. Temporary files and lock files are never committed. The suggested message uses full task IDs from frontmatter, falling back to conventional filenames or **Update board files** when it finds no IDs.

**More in Settings** shows a section for the root repository and each nested repository with boards. Each section shows the branch, ahead/behind counts, changed files, last commit, and a commit form for that repository’s board and settings changes. Setup undo manifests stay local. **Commit** explains why it is disabled when the folder is outside a Git working tree, there are no board changes, editing is locked, or the server is offline. Escape or a click outside closes the quick panel and returns focus to the branch button. Git status refreshes with live reload.

## 2. Themes

Every theme has a dark and a light variant. The default follows the system setting (`prefers-color-scheme`); the user's choice follows their profile.

| Theme | Variants | Character |
|---|---|---|
| **Tasklode** (default) | Tasklode Dark, Tasklode Light | near-black canvas with graphite columns and cards in dark mode, white cards on light grey in light mode, neutral accent |
| **GitHub** | GitHub Dark, GitHub Light | colors of GitHub's Primer design system, blue accent |

Themes are sets of CSS custom properties; components use only the variables, never raw colors. Adding a theme means adding one block of variables.

**Style** is independent of the theme and works with every theme in dark and light mode. **Outlined** (default) separates surfaces with borders. **Elevated** drops the outlines of cards, columns, menus and dialogs in favor of soft shadows and larger rounded corners, and shows buttons and view tabs as filled pills. Text fields keep their outline.

### Tokens

| Token | Tasklode Dark | Tasklode Light | GitHub Dark | GitHub Light |
|---|---|---|---|---|
| `--bg` (page) | `#0b0b0d` | `#f3f3f5` | `#010409` | `#f6f8fa` |
| `--board` (space around columns) | `#0f0f12` | `#eeeef1` | `#121820` | `#f6f8fa` |
| `--board-column` (board column) | `#141417` | `#e8e8ed` | `#090d13` | `#eaf0f6` |
| `--column` (secondary surface) | `#18181c` | `#f6f6f8` | `#0d1117` | `#ffffff` |
| `--card` | `#1c1c20` | `#ffffff` | `#151b23` | `#ffffff` |
| `--border` | `#303037` | `#c9c9d2` | `#3d444d` | `#d1d9e0` |
| `--text` | `#f0f0f3` | `#18181c` | `#f0f6fc` | `#1f2328` |
| `--muted` | `#a9a9b3` | `#575861` | `#9198a1` | `#59636e` |
| `--accent` | `#e4e4e7` | `#27272a` | `#4493f8` | `#0969da` |
| `--danger` | `#ff5751` | `#c3132b` | `#f85149` | `#d1242f` |
| `--warning` | `#f4c12a` | `#805900` | `#d29922` | `#9a6700` |

### Column colors

Columns (status dot) use a palette name or any `#rrggbb` value ([decision 0009](decisions/0009-column-settings-in-config.md)). Each theme has its own shade of every palette color, at least 3:1 against `--board-column`.

| Color | Tasklode Dark | Tasklode Light | GitHub Dark | GitHub Light |
|---|---|---|---|---|
| `gray` | `#a9a9b3` | `#575861` | `#9198a1` | `#59636e` |
| `blue` | `#519cff` | `#075cd6` | `#4493f8` | `#0969da` |
| `green` | `#34cf54` | `#087733` | `#3fb950` | `#1a7f37` |
| `yellow` | `#f4cb2f` | `#825d00` | `#d29922` | `#9a6700` |
| `orange` | `#fa9345` | `#a34506` | `#f0883e` | `#bc4c00` |
| `red` | `#ff5751` | `#c3132b` | `#f85149` | `#d1242f` |
| `pink` | `#f877b7` | `#a32168` | `#db61a2` | `#bf3989` |
| `purple` | `#be8bff` | `#7030bc` | `#ab7df8` | `#8250df` |

The system font stack is `-apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif`. The base uses 14 px with 1.5 line height. Card titles and column names use weight 600 and the primary text color. Card metadata uses 12 px and the muted text color.

## 3. Text and translations

UI messages live in `web/src/i18n/en.ts`. Call `t('card.menu.edit')` with a catalog key. Pass values for named placeholders as an object, for example `{ count, name }`. Use `.one` and `.other` keys for plural messages. Keep repository data, server error text, and the Tasklode name as supplied. `npm run lint` checks JSX for inline text and reports unused catalog keys.

To add a language, create a matching catalog with the same keys and placeholders. Select the catalog and date locale in `web/src/i18n/index.ts`, add any plural forms the language needs, and update the plural selection and the document’s `lang` attribute.
