# The windows of blueprints and planners (phase 4, step 4b-2)

After step 4b-1 (`blueprints.md`): blueprints and planners can be held, placed and dragged. This step gives them their windows. Parts, each with its own commits:

- **4b-2a:** the blueprint's window ("Set up new blueprint", "Blueprint item"): name, icons, description, components, preview, create or save, copy, delete, new contents; snap to grid.
- **4b-2b:** the planners' windows (deconstruction filters, upgrade mappings), and the notes for 4b-2 in `blueprints.md`.
- **Later:** export to string (4c), "Upgrade items and entities", "Parametrise".

## Measured

In the game without mods, hidden, 1856x1016, interface scale 1. Places are in screen pixels, for the layout's proportions.

**The blueprint's window** is 804 wide and 667 high, in the middle of the screen. Title "Set up new blueprint" for a new one (button "Create blueprint", header buttons upgrade, parametrise, export), "Blueprint item" for one in a slot (button "Save blueprint", header buttons new contents, copy, upgrade, parametrise, export, delete).

- **Left panel** (432 wide), from the top: the header with the name (`<Unnamed blueprint>` when it has none) and the pencil, then the header buttons at its right; "Icon" with the blueprint's own picture at 64 pixels and four slots; "Description" with a text field of 400 by 120; "Snap to grid"; "Components" with rows of ten slots, sorted by count and then not by name (12 kinds: 21, 8, 8, then seven each), at least one row. The left panel keeps its width.
- **Right panel** (338 wide): the header "Preview" with "Right-click to remove, Left-click to restore."; below it the picture on a dark ground, in the middle, at zoom 2 for three by three tiles. A large blueprint (30 by 30 tiles) makes the window as high as the screen and the panel 1020 wide, and is drawn at zoom 0.86, about two tiles of margin on each side. Zoom 2 is the most.
- **Name:** the pencil turns the name into a text field; Enter ends it.
- **Icons:** a left click on a slot opens "Select a signal" (items, fluids, virtual signals); a right click empties it. The big picture follows at once. With no icon at all, saving is refused with "Blueprint has to have at least one icon" at the cursor and the window stays.
- **Components:** each item with its count. A right click on one takes all of it out: the count is 0, the slot dark red, the things in the preview blue. A left click brings them back.
- **Preview:** a right click on a thing takes that one out (it goes blue and the count drops by one), a left click brings it back. The hovered one has the yellow selection box.
- **Snap to grid** off: its fields are empty and greyed. On: width and height are the blueprint's size, grid position 0, 0; "Absolute" adds its own X, Y. The preview shows the grid as a green dashed frame with a red flag in its middle.
- **Nothing changes before saving.** Save (the button, or E) writes everything at once, closes the window and the character's window is there again, as before the right click. The close button drops the changes, and no window is left open.
- **Escape** without changes closes it, and the character's window is open again. With changes it asks first: a small window "Confirmation", "There are unconfirmed changes.", with "Back" and a red "Discard changes". The close button doesn't ask.
- **Copy** puts a copy in the hand, with the changed name, and the character's window is open again. The changes to the blueprint itself aren't saved.
- **New contents:** an empty blueprint is in the hand (temporary) and no window is open. A drag then opens "Blueprint item" again with what was in the area and with the name and icons from before.
- **Delete** destroys it at once, without asking, and the character's window is open again.
- **Tooltips:** "Select new contents for the blueprint.", "Create copy of this", "Upgrade items and entities in the blueprint.", "Parametrise/reconfigure the blueprint.", "Export to string", "Destroy blueprint", "Here you can change what icons will represent this blueprint.", "Dimensions of building repetition pattern.", "Shift + Left-click in the preview to change the grid position.", "Right-click to remove all components of that type. Left-click to add all components of that type back.", "Confirm (E)" on the green button. All of them come from the game's locale at runtime; find the keys, never write the words down in the client.

**The planners' windows** are 884 wide and 459 high: the character's inventory at the left, the planner at the right. Its header has the name with a pencil and three buttons: copy, export, delete.

- **Deconstruction planner:** a tick box "Trees/rocks only"; tabs "Entities" and "Tiles"; a switch "Whitelist / Blacklist"; three rows of ten slots.
- **Upgrade planner:** four columns of "From" and "To" slots, four rows.
- A click on a "From" slot opens "Set the filter", on a "To" slot "Select upgrade": pickers with the tabs that have something, showing only what can be upgraded (chests, belts, inserters, small and medium poles, modules and so on). The slot is orange while its picker is open. A "To" slot can be filled first.

From step 4b-1: Shift+drag with the copy tool opens the new blueprint's window, and what E confirms there is temporary. A plain drag with Alt+B opens it too, and what is confirmed is kept. A drag with an empty blueprint from a slot fills that very item through the window. Escape throws a new one away.
