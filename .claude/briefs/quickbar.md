# Phase 4, step 1: the drawing base and the quickbar

- **QB0** (bridge): branch `auto/quickbar` from `auto/flip`. One commit.
- **QB1** (client, `assets`), **QB2** (client, `render`), **QB3a** (drawing the bar), **QB3b** (clicks), **QB3c** (script, harness, cases): branch `auto/quickbar` from
  `phase4` plus the plan. One commit each, in this order. QB0 can run beside QB1 and QB2.

Only the quickbar's two parts are built here (page buttons and slots). The shortcut bar, the item picker, the list of pages, tooltips,
half stacks and the hand's own count come with later steps.

## Measured in the game (2.1, 2026-12-25, interface scale 1, window 1856x1016, real clicks)

**Where things are** (pixels at scale 1, from the bar's top left; the bar is 468 wide and `16 + 40 rows` high, at the bottom of the window):
- Page button of row r (0 at the top): (8, 8 + 40 r), 40x40. Slot n (1 to 10) of row r: (56 + 40 (n - 1), plus 4 when n > 5; 8 + 40 r), 40x40.
- The game's API row 1 is the top row.
- Ours is centred alone: `x0 = floor((window_w - 468 s) / 2)`, `y0 = window_h - (16 + 40 rows) s`. (In the game the shortcut bar stands beside it.)
- How many rows are shown can't be read from the game (it reports a page for every row up to 5): an option `--quickbar-rows N` (1 to 4, default 2, the game's own default).

**Styles** (`gui-style.default` of the dump): the bar's background and edge are those of the style `frame` (`quick_bar_slot_window_frame` has no picture;
measured colours: 45,44,45 with the lighter edge). On it `quick_bar_inner_panel` over the page buttons (8, 8, 40 x 40 rows) and over the slots
(56, 8, 404 x 40 rows). Slots `slot_button`, page buttons `quick_bar_page_button`, counts `count-font`, page numbers `default-bold`, black, centred.

**How it looks:** a slot's icon is 32x32 in the middle, its count white at the bottom right with a dark outline. An item you
have none of is drawn at 0.45 opacity (measured), without a count. Every slot with the hand's item has the `selected` look, with its count as before (the hand's items included; seen with 7 belts and 21 machines).
A hovered slot or page button is orange with a glow (`hovered_graphical_set`). The item in the hand hangs beside the mouse with its count: the icon's top left is
at the mouse, 32x32. A count ends at the icon's right and its baseline is 2 above its bottom (measured against the game's digits). A hovered slot's glow is drawn over its neighbours.

**What a click does** (hand, then slot):

| click | result |
|---|---|
| left, empty hand, filled slot | takes that item in the hand (all of one stack, 29 of 29 furnaces) |
| left, any slot with the item in the hand | the hand is emptied |
| left, another filled slot, item in the hand | takes that slot's item instead |
| left, item in the hand, empty slot | the slot gets the item. Taken from a quickbar slot, by a click or its number key: that slot is emptied (the item moves) and so is the hand. Taken with Q: the hand keeps it and no slot is emptied |
| left, filled slot whose item you have none of | the hand is emptied (an empty hand: nothing) |
| left, empty hand, empty slot | the item picker opens (not here: nothing) |
| right, empty hand, filled slot | takes half (4 of 7) (not here: nothing) |
| right, any slot with the item in the hand | the hand is emptied |
| middle, filled slot | the slot is emptied; the hand stays |
| Shift or Ctrl + left on an empty slot | nothing |
| Q over a filled slot | with an empty hand takes that item; with a full hand only empties it |
| wheel over the bar | nothing seen |
| any other button or modifier | not measured: nothing |

**Pages:** each row has its own page. X (`rotate-active-quick-bars`) turned pages 1,2 into 2,1. Shift+1 put page 1 in the top row.
The page buttons open the list of pages (not here: nothing).

## QB0: the bridge sends every row's page

1. `mod/scripts/inventory.lua`: `qb` gets `pg`, a list of 4: `get_active_quick_bar_page(row)` for rows 1 to 4 (measured: it answers for all of
   them, shown or not); a row it doesn't answer for, or without a quickbar player, is `(p + row - 2) % 10 + 1`. `p` stays. The signature that decides on resending
   is made in two places (`send_quickbar` and the tick): one shared helper, with `pg` in it.
2. `qb_page` takes an optional `r` (the row, 1 to 4; 1 when absent). Rows above 1 only with a quickbar player. `qb.page` follows row 1 only.
3. `docs/PROTOCOL.md`, both rows. Tests beside the present quickbar tests; the fake's `get_active_quick_bar_page` gets rows.

## QB1: styles, icons and fonts (`assets`)

New `assets/src/gui.rs`, filled in `GraphicsDb::from_dump` as `pub gui: GuiDb`:

```rust
/// One part of a picture stretched over a rectangle: which pixels of the sheet, and how they are laid.
pub struct Piece { pub file: Arc<str>, pub x: u32, pub y: u32, pub corner: u32, pub centre: Option<[u32; 4]>, pub size: Option<[u32; 2]>,
    pub scale: f32, pub tint: [f32; 4], pub outer: bool, pub shift: [f32; 4] }  // see step 2 for the three forms
pub struct Look { pub base: Option<Piece>, pub shadow: Option<Piece>, pub glow: Option<Piece> }
pub struct ButtonStyle { pub size: [f32; 2], pub font: String, pub normal: Look, pub hovered: Look, pub clicked: Look, pub disabled: Look, pub selected: Look }
pub struct FrameStyle { pub padding: [f32; 4], pub look: Look }
pub struct FontStyle { pub from: String, pub size: f32, pub border: bool }
pub struct GuiDb { pub buttons: HashMap<String, ButtonStyle>, pub frames: HashMap<String, FrameStyle>, pub fonts: HashMap<String, FontStyle>,
    pub icons: HashMap<String, Vec<Layer>> }
```

1. A style is its `parent`'s fields with its own over them, field by field, up the chain (a missing or looping parent ends it with what there is).
   All `button_style` and `frame_style` entries are read; one that can't be read is left out and logged once, never a panic.
2. A `Piece` comes from an `ElementImageSetLayer`. With `corner_size`: `position` is the top left of three by three parts: corners of `corner_size`,
   and between them sides one pixel wide (so the whole is `2 corner_size + 1`); `center` replaces the middle. With `border` and
   `size` (the slots): the picture is `size` square, its outer `border` pixels are the edges. `filename` or the style sheet's
   `default_tileset`; `scale` or `default_sprite_scale`; `draw_type` `outer` is drawn outside the rectangle;
   the four `*_outer_border_shift` in `shift` (top, right, bottom, left): sheet pixels, times `scale` on screen, added to that edge's coordinate (+ is
   down or right). Colours as `colour()` reads them. A look given directly as a layer is `base`.
   A layer with only `center` is one stretched piece: `centre = [x, y, w, h]`, `corner` 0. The three forms: corner (`x`, `y`, `corner`), square (`x`, `y`, `size`, `corner` =
   its border), centre only. Any other form is None. `padding` is top, right, bottom, left; `padding` first, then `top_padding` and so on over it. `size` is `size`, else
   `width`/`height`, else `minimal_width`/`minimal_height`, else 0.
3. `icons`: every prototype with `stack_size`, from `icons` or `icon` (never `pictures`, unlike `ItemGraphics`), each entry with its
   `icon_size` (64 when absent), `tint`, `scale` and `shift` as the prototype docs define them (`IconData`), so that the whole icon is 32 pixels at scale 1:
   `layer.scale = entry.scale`, else `32 / icon_size`; `layer.shift = entry.shift / 32`; drawn pixels are the size in tiles times 32 times the interface scale.
4. Font files: `font_file(install, from) -> Result<PathBuf>` through `font_from_info`, as `death_fonts` does; `death_fonts` uses it.
5. Tests with small made-up dumps: parent chain, loop, both kinds of piece, icon tints and shifts, the defaults.

## QB2: drawing it (`render`)

New `render/src/ui_pass.rs` and `ui.wgsl`: textured rectangles in window pixels, in the order given, with ordinary (not premultiplied) alpha, written
through the display-value view as the overlay is, after the night lights and before the overlay.

```rust
pub struct UiQuad { pub at: [f32; 2], pub size: [f32; 2], pub region: UiRegion, pub tint: [f32; 4] }
pub struct UiRegion { pub layer: u32, pub uv_min: [f32; 2], pub uv_max: [f32; 2] }
impl Renderer {
    pub fn add_ui_picture(&mut self, w: u32, h: u32, rgba: &[u8]) -> Option<UiRegion>;
    pub fn set_ui(&mut self, quads: &[UiQuad]);
}
```

1. Its own atlas (display values, linear filter, 2048 pages, the sprite pass's `Page` and `place` made `pub(crate)` with the page size as an argument: 4096 there, 2048 here; the same 1 pixel extruded edge); `Rgba8Unorm`, so colours aren't
   changed on the way. `set_ui` keeps the quads until the next call; an empty list draws nothing.
2. A picture is added once and kept; when a page is full, a new one; None at the device's limit.
3. Tests: shader validation without a GPU, and the ignored GPU tests as the overlay has: a quad's pixels exact, order, alpha, day and night alike.

## QB3a: drawing the bar (`protocol`, `world`, `app`)

1. `protocol`: `ServerMsg::Quickbar` gets `pages: Vec<u32>` (from `pg`, else `[p]`). `World::quickbar_pages`; `quickbar_page` stays the first row's.
2. `app/src/ui.rs`: the drawing helper. It owns the pictures it has added and turns calls into `UiQuad`s: a `Look` over a rectangle (shadow, base, glow),
   an icon, one line of text (left, centre or right; with the border as a one pixel dark outline). Each of the nine parts is its own
   `add_ui_picture` (so a stretched part never blends with its neighbour). A corner on screen is `corner * scale * interface scale` pixels (`scale` is 0.5
   for most). Letters are rasterised with `ab_glyph` at their final pixel size and added one by one. Positions are whole pixels.
3. `app/src/quickbar.rs`, pure and tested without a GPU: `Layout::new(window: (u32, u32), scale: f64, rows: u32)`, its rectangles, and
   `hit(point) -> Option<Hit>` with `Hit::Slot { row: u32, col: u32 }` (both 0 based), `Hit::Page { row: u32 }`, `Hit::Bar`;
   `slot_index(pages, row, col) -> usize` is `(pages[row] - 1) * 10 + col` (0 based). The scale is the window's scale factor.
4. The bar is drawn from the world's quickbar, pages and slots, with hover, hand and counts as above; the item in the hand beside the mouse only
   while the mouse is over the bar. Only while following one's own character or in the map view: not with `--spectate`, not offscreen, not dead.
   The death screen stays as it is.

### QB3a, second round (from the first picture beside the game's, 331c4f6)

Positions, icons, faint items, colours and the selected look match. To fix, each seen in the picture:
1. Text is too small. A font's `size` is its em size; `ab_glyph`'s `PxScale` is the height from ascent to descent. Scale by
   `(ascent - descent) / units_per_em` of the face. The death screen keeps its own sizes.
2. Pieces with `draw_type` `outer` are drawn inside the rectangle: the glow shows as a ring in a hovered slot, and the dark and light lines round the two inner
   panels are missing. An outer piece's inner edge is the rectangle, moved by `shift * interface scale` on each side (measured: not times the picture's own `scale`); its corners and sides lie outside
   that, and its middle isn't drawn.
3. To confirm in the next picture: the count beside the mouse with the item in the hand (the mouse was too low to show it).

4. Two stronger tests in `render/src/ui_pass.rs` (from the QB2 review): `quads_are_drawn_the_same_at_night` uses a colour table that changes colours
   (all black), so an interface drawn under the night lighting fails it; and a one pixel checker added before two atlas growths, then drawn 1:1,
   comes out exact in every pixel.

5. Counts are shortened as measured in the game, cut off and never rounded: below 1000 the number; 1000 to 9999 one decimal and
   `k` (1000 "1.0k", 1049 "1.0k", 1099 "1.0k", 1999 "1.9k", 9999 "9.9k"); from 10000 whole thousands (10000 "10k", 12345 "12k",
   100501 "100k"). From a million on isn't measured: whole thousands. Used for slots and for the count beside the mouse. A pure
   function, tested on these values.
6. With an older bridge that sends no `pg`, the missing rows get `(p + row - 1) % 10 + 1` (row from 0): rows 1 and 2 are pages 1
   and 2, not 1 and 1. Tested.

## QB3b: clicks (`protocol`, `app`)

1. `Command::QuickbarSet { slot: u32, item: String }`, sent as `{"t":"qb_set","i":slot,"item":item}` (`""` clears), and `Command::QuickbarPage { row: u32, page: u32 }`,
   `{"t":"qb_page","r":row,"p":page}` (row from 1).
2. `quickbar.rs`: `click(button, hit_item, ...)` gives the table above as a list of actions (take item, empty the hand, set slot, clear slot), tested row by row.
3. `Hand` gets `from_slot: Option<u32>` (1 to 100): set by a click or a number key, None by `clear`, the pipette and everything else.
4. Input: in `App::input` after the dead check and before movement and mining. Over the bar, mouse buttons and wheel notches go to the bar
   and nowhere else (the wheel does nothing there); which buttons it took is remembered, their releases are swallowed, and the memory is cleared when
   the window loses focus. `window_event` sets `dragging` before `input`: it asks the bar too. Keys act as before, except the pipette key over a filled slot.
   All of it works in the map view too.
5. While the mouse is over the bar nothing in the world is hovered or previewed, and `redraw` skips held building, mining, dropping, throwing, fast transfer, pasting and
   repairing without ending them: they go on when the mouse leaves the bar with the button still down.
6. `Control` for `rotate-active-quick-bars` (default X): with the shown rows' pages a, b, c it sends b, c, a.
7. A bar click logs `hand_line` and calls `forget_hand_left` as `hand_keys` does.

### QB3b, review round (decisions)

1. A held mine stops over the bar: `Controls::due` gets an `over_bar` flag. Over the bar it sends no `Mine` and stops a running mine once (`MineStop`); the mine key stays held, so mining starts again (same press) when the mouse leaves the bar. Tested on `due`.
2. A floor drag cut off by the bar starts afresh at the mouse's way back in, with the build key still held, as a new press does: its brush is laid there (`floor_press`). Nothing is joined across the bar. Tested.
3. The drop key over the bar does nothing, pressed or held: no spot over the bar. Shooting is unchanged.
4. A move (click on an empty slot with an item from another slot) clears the source slot only while that slot still holds the item in the hand; the hand empties either way. `click` takes the source slot's current item. Tested.
5. The held actions that wait over the bar keep their single `over_bar` gate in `redraw`; no separate function (a function of that one flag would add nothing). The mine's pause is the `due` flag (1).
6. Auto case `play-quickbar-mines-nothing-beneath`: hold the mine key on open ground, move onto slot 1, wait, release. Twelve wooden chests stand under the bar at zoom 2 (dx -3 to -1, dy 3 to 6, which covers slot 1's tile for both an 800x600 and a 1280x720 window); all must stay and the inventory must not change. Zoom 2 keeps the chests within the bar's reach of 10 tiles.

### QB3b, second review round (decisions)

7. A floor mine taken up under the mine key is forgotten when the bar takes the mouse, whether or not a laying drag exists (`bar_cuts_floor` clears `floor_mine`). The way back in takes only its own brush. Tested.
8. Held actions wait while the last cursor point is on the bar, also after the mouse has left the window from there (`bar_point`, read without the in-window check). Hover, highlight and the preview keep `over_bar` as before. The premise (a point on the bar's last pixel row is on the bar) is tested on `Layout::hit`; the App's choice itself has no unit test.
9. `play-quickbar-click-empties-hand` expects the log line `hand: transport-belt` (the start of `hand_line`'s "hand: ITEM (N in the inventory)"), so clicks that do nothing fail.
10. `play-quickbar-mines-nothing-beneath` adds iron ore (3 by 3, dx 4 to 6, dy -1 to 1, 500 each) and a play text for a person: walk to the ore on the right and hold the mine key; move down onto the right end of the bar and mining stops; back up onto the ore and mining goes on. The state reports only the `player` and `enemy` forces, so the neutral ore is not an extra under `exact`. The ore is 4 to 6 tiles away, beyond a character's resource reach of 2.7, so the person walks up to it; the auto run doesn't mine it.

## QB3c: script, harness, cases (`app/src/input_script.rs`, `tools/capture`)

1. Steps `{"quickbar": N}` (1 to 10: the mouse over slot N of the top row; another number is an error; sets `cursor` and `cursor_inside` at once and clears
   `script_mouse`) and `{"click": "left" | "right" | "middle"}` (press, and release on the next frame, as `tap`).
2. `control.lua`: a setup with `quickbar` first clears all 100 slots and puts rows 1 and 2 on pages 1 and 2. The state reply gains `quickbar`
   (`{"N": item}`, filled slots of 1 to 100) and `quickbar_pages` (rows 1 and 2). `auto.py`: both in `expect`; for `quickbar` a named slot with `""` must be empty.
3. Cases: take with a click and build; click again empties the hand and nothing is built; an item moved to an empty slot; middle click clears; a click on the bar builds and mines nothing
   beneath it; X swaps the pages. Titles and play text in the other cases' style, marked as needing a play test.

Checks for each: fmt, clippy, all tests; QB3b and QB3c also `build --release`, QB3c `auto.py --self-test`. No Factorio run by the coders. After QB3a a picture of
our bar beside the game's, at the same size, goes to the user.
