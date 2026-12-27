# LLP 1084: A grouped list is UIKit's own list on iOS: `list appearance="auto"`

**Type:** RFC
**Status:** Stub; public text pending

A `list` with a grouped `listStyle` (`inset-grouped`, `grouped` or `plain`) is the platform's own grouped list on iOS, with native cells, separators, highlight, Dynamic Type and accessibility; `listStyle="none"` keeps rows of the author's own drawing.

A word after the style changes the whole list. `compact`, after `inset-grouped` or `grouped`, asks for the platform's compact section spacing. The label beside a gap decides it: only a section margin on a side without a label shrinks, and the first card stays in place. `readable`, after `plain`, asks for the platform's readable margins. On iOS the list's own view reports its readable content guide, and Core widens the insets of the rows, headers and footers to it, less what the list's padding already takes. The rows keep the width of the list, and only the list is measured, so a row that scrolls in has its margins at once. A host whose look has no such variant keeps its ordinary spacing. The compiler takes the words out, so a host reads only the style.

A section's `header` that holds one `strong` is a prominent heading in the look's own type and color. A `plain` list has none and draws it at the ordinary size. The values are rows of the metrics table (`grouped-compact-`, `grouped-heading-`). A host that does not draw a variant that its platform has refuses it by name.

Its public text has not been written. Cite it by number, and do not rely on content it does not yet have.

On iOS the minimum height of a standard labelled cell follows Dynamic Type. The platform table records the fitted heights of a one-line UIKit inset-grouped cell at each body size. The three sizes below the default give 49, 50 and 51 points. The default gives 52 and the largest gives 93⅓. A taller label still expands the row. For rows and columns, the active class determines whether the cell supplies vertical padding and the fitted minimum. A tinted or rounded box keeps the ordinary minimum, as does a row with its own height or vertical padding.

A grouped link can end in `Count(value=unread)` before its disclosure on iOS, macOS, Android and the web. At zero the accessory is absent. The title gives up width before the digits do. The link owns the accessible name, including the count once unless the author replaces the name. On Apple hosts the compiler marks the count with a written grouped edge. The sheet implies the edges of the row and title. A live time and a count both use tabular digits, so the font cannot identify the accessory.
