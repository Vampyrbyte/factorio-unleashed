# Phase 4, step 1: the drawing base and the quickbar

- **QB0** (bridge): branch `auto/quickbar` from `auto/flip`. One commit.
- **QB1** (client, `assets`), **QB2** (client, `render`), then **QB3** (client, `app` and `protocol`): branch `auto/quickbar` from
  `phase4` plus the plan. One commit each, in this order. QB0 can run beside QB1 and QB2.

Only the quickbar's two parts are built here (page buttons and slots). The shortcut bar, the item picker, the list of pages, tooltips,
half stacks and the hand's own count come with later steps.

## Measured in the game (2.1, 2026-12-25, interface scale 1, window 1856x1016, real clicks)

**Where things are** (pixels, from the window's left and top; the bar's outer frame spans x 670 to 1137 and y 920 to 1016,
468 x 96, at the bottom):
- Page buttons 40x40, centres x 698, rows at y 948 and 988. Slots 40x40, centres x 746 + 40 (n - 1), with 4 more pixels after slot 5.
- The bar and the shortcut bar are centred together at the bottom (892 wide). Without a shortcut bar ours is centred alone.

**Styles** (`gui-style.default` of the dump): the frame `quick_bar_slot_window_frame`, the inner panels `quick_bar_inner_panel`, the slots
`slot_button`, the page buttons `quick_bar_page_button`, the counts `count-font` (default-bold, 13, with a border), the page numbers
`default-bold` 14.

**How it looks:** a slot's icon is 32x32 in the middle, its count white at the bottom right with a dark outline. An item you
have none of is drawn darker, without a count. The slot of the item in the hand has an orange background and no count.
A hovered slot or page button is orange with a glow (`hovered_graphical_set`). The item in the hand hangs beside the mouse with its count.

**What a click does** (hand, then slot):

| click | result |
|---|---|
| left, empty hand, filled slot | takes that item in the hand (all of one stack, 29 of 29 furnaces) |
| left, the slot of the item in the hand | the hand is emptied |
| left, another filled slot, item in the hand | takes that slot's item instead |
| left, item in the hand, empty slot | the slot gets the item. Taken from a quickbar slot: that slot is emptied (the item moves) and so is the hand. Taken with Q: the hand keeps it and no slot is emptied |
| left, filled slot whose item you have none of | nothing |
| left, empty hand, empty slot | the item picker opens (not here: nothing) |
| right, empty hand, filled slot | takes half (4 of 7) (not here: nothing) |
| right, the slot of the item in the hand | the hand is emptied |
| middle, filled slot | the slot is emptied |
| Shift or Ctrl + left on an empty slot | nothing |
| Q over a filled slot | takes that item, as the pipette does |
| wheel over the bar | nothing seen |

**Pages:** each row has its own page. X (`rotate-active-quick-bars`) turned pages 1,2 into 2,1. Shift+1 put page 1 in the top row.
The page buttons open the list of pages (not here: nothing).

## QB0: the bridge sends every row's page

1. `mod/scripts/inventory.lua`: `qb` gets `pg`, a list: `get_active_quick_bar_page(row)` for rows 1, 2, ... up to 4, ending at the first
   that is nil (or raises); without a quickbar player it is `[page]`. `p` stays. The signature that decides on resending includes `pg`.
2. `qb_page` takes an optional `r` (the row, 1 to 4; 1 when absent). Rows above 1 only with a quickbar player. `qb.page` follows row 1 only.
3. `docs/PROTOCOL.md`, both rows. Tests beside the present quickbar tests; the fake's `get_active_quick_bar_page` gets rows.

## QB1: styles, icons and fonts (`assets`)

New `assets/src/gui.rs`, filled in `GraphicsDb::from_dump` as `pub gui: GuiDb`:

```rust
/// One part of a picture stretched over a rectangle: which pixels of the sheet, and how they are laid.
pub struct Piece { pub file: Arc<str>, pub x: u32, pub y: u32, pub corner: u32, pub centre: Option<[u32; 4]>, pub size: Option<[u32; 2]>,
    pub scale: f32, pub tint: [f32; 4], pub outer: bool, pub shift: [f32; 4] }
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
   the four `*_outer_border_shift` in `shift` (top, right, bottom, left). Colours as `colour()` reads them. A look given directly as a layer is `base`.
3. `icons`: every prototype with `stack_size`, from `icons` or `icon` (never `pictures`, unlike `ItemGraphics`), each entry with its
   `icon_size` (64 when absent), `tint`, `scale` and `shift` as the prototype docs define them (`IconData`), so that the whole icon is 32 pixels at scale 1.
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

1. Its own atlas (display values, linear filter, 2048 pages, the sprite pass's packer reused, not copied); `Rgba8Unorm`, so colours aren't
   changed on the way. `set_ui` keeps the quads until the next call; an empty list draws nothing.
2. A picture is added once and kept; when a page is full, a new one; None at the device's limit.
3. Tests: shader validation without a GPU, and the ignored GPU tests as the overlay has: a quad's pixels exact, order, alpha, day and night alike.

## QB3: the quickbar (`app`, `protocol`)

1. `protocol`: `ServerMsg::Quickbar` gets `pages: Vec<u32>` (from `pg`, else `[p]`); `Command::QuickbarSet { slot: u32, item: String }` (`qb_set`) and
   `Command::QuickbarPage { row: u32, page: u32 }` (`qb_page` with `r`). `World::quickbar_pages`; `quickbar_page` stays the first row's.
2. `app/src/ui.rs`: the drawing helper. It owns the pictures it has added and turns calls into `UiQuad`s: a `Look` over a rectangle (shadow,
   then base, then glow; nine parts, corners unscaled), an icon, and one line of text (left, centre or right; with the border as a dark outline).
   Letters are rasterised with `ab_glyph` at their final pixel size and added one by one. Positions are whole pixels.
3. `app/src/quickbar.rs`: a pure part, tested without a GPU: `Layout::new(window, scale, rows)` with `hit(point) -> Option<Hit>` (`Hit::Slot(1..=100)`,
   `Hit::Page(row)`, `Hit::Bar`), and `click(...)` giving the table above as a list of actions (take item, empty the hand, set slot, clear slot).
   The scale is the window's scale factor.
4. `Hand` gets `from_slot: Option<u32>`: the quickbar slot its item was taken from (a click or a number key); None after the pipette or anything else.
5. Input: a press over the bar goes to the bar and nowhere else (no building, mining, shooting, throwing, map drag); its release is
   swallowed too. A hold begun in the world goes on. While the mouse is over the bar, nothing in the world is hovered or previewed.
   Q over a filled slot takes the item. X swaps as measured: with rows showing pages a, b, c it sends b, c, a.
6. The item in the hand is drawn beside the mouse with its count while the mouse is over the bar. In the world the present preview stays.
7. Drawn only while following one's own character or in the map view: not with `--spectate`, not offscreen, not while dead.
8. The input script gets `{"cursor": ["quickbar", N]}`: the mouse over slot N of the first row. It is a press like any other from there.
9. Auto cases: take with a click and build; click again empties the hand; set an empty slot (the item moves); middle click clears; a click on the bar builds and mines nothing
   beneath it; X changes the page. Expect gets `quickbar: {"N": "item or empty"}`, from the game's own slots.
10. The death screen stays as it is in this piece; it moves onto `ui.rs` with the next one.

Checks for each: fmt, clippy, all tests; QB3 also `auto.py --self-test` and `build --release`. No Factorio run by the coders. After QB3 a picture of
our bar beside the game's, at the same size, goes to the user.
