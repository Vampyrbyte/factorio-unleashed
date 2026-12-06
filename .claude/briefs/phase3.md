# Phase 3, playable: task briefs

Everything is on branch `phase3` (from `main`). See PLAN.md, "Phase 3: playable".

**What was decided (with the user, 2026-12-06):**
- **Scope, wave by wave:** first walking, mining (with the cursor highlight), picking up and
  rotating; then building, with a minimal hand (the quickbar's slots choose the item, a ghost shows
  at the cursor). All other GUI waits for Phase 4.
- **Your own character is predicted from your own input, with local collision:** it moves at once
  from the keys pressed, at its speed from the prototype data and the bridge's `cinfo` multipliers,
  stops at (and slides along, as the game does) buildings, trees, rocks and water from the
  collision boxes and masks in the data dump, and is reconciled with the bridge's `me` (the game's
  word replayed forward with the inputs it hasn't seen yet; differences blended in).
- **Keybinds come from the config the running game actually loaded** (`config.ini`, `[controls]`),
  never assumed. The game logs `Config path: ...` (and `Read data path: ...`) at start in its
  `factorio-current.log`, which it keeps open: the client finds the Factorio process that holds the
  bridge's UDP port and reads that log (KB2). Standalone, portable and Steam installs all differ
  (e.g. Steam: `~/.factorio/config/config.ini`), so no location is assumed; the install's
  `config-path.cfg` rule (KB1's `config_ini`) is only the fallback when no local game is found.
  Factorio writes each control's default there as a comment (`; rotate=R`) and the user's own
  choice as a plain line (`rotate=T`). A built-in copy of the defaults is used only for a control
  the file doesn't mention at all (no `config.ini` yet).
- **The map view (`toggle-map`) is the free camera:** the movement keys pan it and the character
  stands. It draws the world as now (no map chart yet).
- **The character played is whatever `welcome` names.**

**Order:**
- **Wave 1, in parallel** (different files): KB1 (keybinds), PC1 (protocol commands, `cinfo`),
  CO1 (collision data from the dump), WK1 (walk step and predictor), KB2 (the running game's
  config and install).
- **Wave 2** (briefed once wave 1 is merged, against the merged code): wiring KB2 in (keybinds
  from the running game's config; its install for graphics unless `--factorio` is given), the game's ground for the
  predictor, picking the entity under the cursor, input wiring (walk, mine, pick up, rotate, map
  view, zoom), the camera on the predicted character, the cursor box.
- **Wave 3:** building with the hand.

Running cargo in a worktree: `export CARGO_TARGET_DIR=<worktree>/target-own` (a shared target serves
stale builds across worktrees). Checks for every brief: `cargo test --workspace`, `cargo clippy
--workspace --all-targets -- -D warnings` clean, `cargo fmt --check` clean (run from `client/`).

Positions here are in tiles (`f64`) unless said; the protocol's are fixed point, 1/256 tile
(`FIXED_ONE`). Directions are Factorio's 16-way (north 0, east 4, south 8, west 12).

# Wave 1

## KB1: Keybinds from the user's Factorio config

Goal: the client knows, for each control it uses, which keys, mouse buttons and wheel turns the
user's Factorio has bound to it, read from their `config.ini`.

Context: `client/crates/assets/src/install.rs` (`Install`, `home()`), a real config to look at:
the install's `config/config.ini` (`[controls]` section, from about line 427; lines like
`; move-up=W`, `; reverse-rotate=SHIFT + R`, `; mine=mouse-button-2`, `; zoom-in-alternative=SHIFT +
mouse-wheel-up`; blank lines between them). winit's `KeyCode` and `MouseButton`
(`winit::keyboard::KeyCode`, `winit::event::MouseButton`).

Files: `client/crates/assets/src/install.rs` (add `config_ini` and `config_dir_from`),
`client/crates/app/src/keybinds.rs` (new), `client/crates/app/src/main.rs` (only `mod keybinds;`).

Interfaces:
```rust
// assets/src/install.rs
impl Install {
    /// The user's `config.ini`: where the install's `config-path.cfg` puts it, else
    /// `~/.factorio/config/config.ini`. The file may not exist.
    pub fn config_ini(&self) -> PathBuf;
}
/// The config folder `config-path.cfg`'s text names: its `config-path=` value with
/// `__PATH__executable__` replaced by `<root>/bin/x64` and `__PATH__system-write-data__` by
/// `<home>/.factorio`. None when the text has no `config-path=` line.
pub fn config_dir_from(cfg: &str, root: &Path, home: &Path) -> Option<PathBuf>;

// app/src/keybinds.rs
/// The controls the client acts on, by their names in `config.ini`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Control { MoveUp, MoveDown, MoveLeft, MoveRight, Mine, PickItems, Rotate, ReverseRotate, ToggleMap, ZoomIn, ZoomOut }
impl Control {
    pub const ALL: [Control; 11];
    /// "move-up", "move-down", "move-left", "move-right", "mine", "pick-items", "rotate",
    /// "reverse-rotate", "toggle-map", "zoom-in", "zoom-out".
    pub fn name(self) -> &'static str;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods { pub shift: bool, pub control: bool, pub alt: bool }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input { Key(KeyCode), Mouse(MouseButton), WheelUp, WheelDown }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding { pub mods: Mods, pub input: Input }
/// One binding as `config.ini` writes it ("R", "SHIFT + R", "CONTROL + mouse-button-1",
/// "mouse-wheel-up", "KP_PLUS"). None for an empty string or a name not in the table below.
pub fn parse_binding(s: &str) -> Option<Binding>;
#[derive(Debug, Clone, Default)]
pub struct Keybinds { map: HashMap<Control, Vec<Binding>> }
impl Keybinds {
    /// From a `config.ini`'s text (see Steps).
    pub fn parse(text: &str) -> Self;
    /// From the file at `path`; logs which file it read (info), or that it is missing (warn), in
    /// which case every control has its default.
    pub fn load(path: &Path) -> Self;
    /// The control's bindings (main first, then the alternative), possibly none.
    pub fn bindings(&self, c: Control) -> &[Binding];
    /// Whether `input` is bound to `c` whatever the modifiers: for held controls (moving, mining,
    /// picking up), which go on while a modifier is pressed too.
    pub fn held(&self, c: Control, input: Input) -> bool;
    /// Whether `input` with exactly `mods` is bound to `c`: for pressed controls (rotate,
    /// reverse-rotate, toggle-map, zoom).
    pub fn pressed(&self, c: Control, input: Input, mods: Mods) -> bool;
}
```

Steps:
1. `config_dir_from`: find the line starting `config-path=` (trimmed), take the rest, do the two
   replacements, `PathBuf::from` it. `config_ini`: read `<root>/config-path.cfg`; if it reads and
   `config_dir_from(text, &self.root, &home)` is Some(dir), return `dir.join("config.ini")`; else
   `home.join(".factorio/config/config.ini")`. (`home()` may fail: then use `PathBuf::from(".")`
   as home.)
2. `parse_binding`: trim; empty -> None. Split on `+`, trim each part. Every part but the last is a
   modifier: `SHIFT`, `CONTROL`, `ALT` (anything else -> None). The last part is the input:
   `mouse-button-1` Left, `mouse-button-2` Right, `mouse-button-3` Middle, `mouse-button-4` Back,
   `mouse-button-5` Forward, `mouse-wheel-up` WheelUp, `mouse-wheel-down` WheelDown; else a key:
   - `A`..`Z` -> `KeyA`..`KeyZ`; `0`..`9` -> `Digit0`..`Digit9`; `F1`..`F12` -> `F1`..`F12`.
   - `UP` ArrowUp, `DOWN` ArrowDown, `LEFT` ArrowLeft, `RIGHT` ArrowRight, `TAB` Tab, `SPACE`
     Space, `RETURN` Enter, `ESCAPE` Escape, `BACKSPACE` Backspace, `PAUSE` Pause, `PAGEUP`
     PageUp, `PAGEDOWN` PageDown, `HOME` Home, `END` End, `INSERT` Insert, `DELETE` Delete,
     `GRAVE` Backquote, `MINUS` Minus, `EQUALS` Equal, `LEFTBRACKET` BracketLeft, `RIGHTBRACKET`
     BracketRight, `SEMICOLON` Semicolon, `APOSTROPHE` Quote, `COMMA` Comma, `PERIOD` Period,
     `SLASH` Slash, `BACKSLASH` Backslash, `CAPSLOCK` CapsLock.
   - `KP_0`..`KP_9` Numpad0..Numpad9, `KP_PLUS` NumpadAdd, `KP_MINUS` NumpadSubtract,
     `KP_MULTIPLY` NumpadMultiply, `KP_DIVIDE` NumpadDivide, `KP_PERIOD` NumpadDecimal, `KP_ENTER`
     NumpadEnter.
   - `LSHIFT` ShiftLeft, `RSHIFT` ShiftRight, `LCTRL` ControlLeft, `RCTRL` ControlRight, `LALT`
     AltLeft, `RALT` AltRight.
   - Anything else: None.
   (Keys match winit's physical keys, i.e. US positions. Known limit, noted in the module doc.)
3. `Keybinds::parse`: only the lines between `[controls]` and the next line starting `[`. For each
   line, trim; a line starting `;` is a default (strip the `;` and trim again), else the user's.
   Split at the first `=` into name and value (no `=`: skip). Keep only names that are some
   `Control`'s `name()` or that name plus `-alternative`. For each (control, slot) where slot is
   main or alternative: the user's line wins over the default line, whatever order they come in;
   an empty value means unbound (a user line `rotate=` unbinds it). A value that doesn't parse is
   unbound and logged once at warn ("config.ini: can't read the binding {value:?} of {name}").
   Then for each control with neither a main nor an alternative line at all, use `DEFAULTS`.
   `map[c]` = [main, alternative], leaving out the unbound ones.
4. `const DEFAULTS: [(&str, &str, &str); 11]` (name, main, alternative), as Factorio 2.1 writes them:
   move-up W, move-down S, move-left A, move-right D, mine mouse-button-2, pick-items F, rotate R,
   reverse-rotate "SHIFT + R", toggle-map TAB / M, zoom-in mouse-wheel-up / "SHIFT +
   mouse-wheel-up", zoom-out mouse-wheel-down / "SHIFT + mouse-wheel-down" (alternative "" where
   none is given).
5. `held`: any binding of `c` whose `input == input`. `pressed`: any whose `input` and `mods` both equal.

Out of scope: using the bindings anywhere (wave 2), other controls, controller bindings (names
ending `-controller` and `-controller-alternative` are ignored by step 3's filter).

Acceptance (unit tests in `keybinds.rs` and `install.rs`):
- `parse_binding("SHIFT + R")` == `Binding { mods: Mods { shift: true, ..}, input: Key(KeyR) }`;
  `"CONTROL + mouse-button-1"` -> control, `Mouse(Left)`; `"mouse-button-2"` -> `Mouse(Right)`;
  `"KP_PLUS"` -> `Key(NumpadAdd)`; `"mouse-wheel-down"` -> `WheelDown`; `"FOO"` -> None; `""` -> None.
- `parse` of `"[controls]\n; rotate=R\n\nrotate=T\n; rotate-alternative=\n[other]\nmine=G\n"`:
  `bindings(Rotate)` == [T]; `bindings(Mine)` == [mouse-button-2] (the default: `[other]`'s line
  doesn't count).
- A user line `move-up=` with a default `; move-up=W`: `bindings(MoveUp)` is empty.
- The user's line before the default (`move-up=UP` then `; move-up=W`): [UP].
- `parse("")`: every control has its `DEFAULTS` (ToggleMap == [TAB, M]).
- `held(MoveUp, Key(KeyW))` true; `pressed(ReverseRotate, Key(KeyR), Mods{shift:true,..})` true,
  with `Mods::default()` false; `pressed(ZoomIn, WheelUp, shift)` true (the alternative).
- `config_dir_from("config-path=__PATH__executable__/../../config\nuse-system=false", "/f", "/h")`
  == `/f/bin/x64/../../config`; `"config-path=__PATH__system-write-data__/config"` ->
  `/h/.factorio/config`; `"nothing"` -> None.
- `parse` of the real file runs without a warning: `cargo test` reads `~/factorio/config/config.ini`
  only if it exists (skip otherwise) and checks `bindings(PickItems)` is non-empty.

## KB2: The running game's config and install

Goal: the client can find the Factorio process the bridge runs in (the one holding the bridge's
UDP port) and read, from the log that process keeps open, which `config.ini` it loaded and where
its data is.

Context: what a running game shows (checked): `/proc/<pid>/fd/<n>` links include
`/path/to/write-data/factorio-current.log` (the game keeps it open), and the log's first lines are
like
```
   0.006 Program arguments: "/home/u/factorio/bin/x64/factorio" "--start-server" ...
   0.006 Config path: /home/u/factorio/config/config.ini
   0.006 Read data path: /home/u/factorio/data
   0.006 Write data path: /home/u/factorio [377101/1876180MB]
   0.006 Binaries path: /home/u/factorio/bin
```
(Steam: `Config path: /home/u/.factorio/config/config.ini`, `Read data path:
/home/u/.local/share/Steam/steamapps/common/Factorio/data`.) `/proc/net/udp` (and `udp6`) lines:
```
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
 1234: 0100007F:8598 00000000:0000 07 00000000:00000000 00:00000000 00000000  1000        0 987654 2 0000000000000000 0
```
(`local_address` is `hexaddr:hexport`; 34200 is `8598`; the inode is the 10th whitespace field.)
A socket's fd links read `socket:[987654]`. `client/crates/assets/src/install.rs` for the style.

Files: `client/crates/assets/src/running.rs` (new), `client/crates/assets/src/lib.rs` (`pub mod running;` only).

Interfaces:
```rust
// assets/src/running.rs
#[derive(Debug, Clone, PartialEq)]
pub struct RunningGame {
    pub pid: u32,
    /// The log the game keeps open (`factorio-current.log`).
    pub log: PathBuf,
    /// The `config.ini` it loaded (`Config path:`).
    pub config: Option<PathBuf>,
    /// Its data folder (`Read data path:`); the install is this folder's parent.
    pub read_data: Option<PathBuf>,
}
impl RunningGame {
    /// The install folder (the read data path's parent), when the log named one.
    pub fn install_root(&self) -> Option<PathBuf>;
}
/// The local Factorio process with a UDP socket on `port`, and what its log says. None when there
/// is none (the game runs elsewhere, or not on Linux), or its log can't be found or read.
pub fn find(port: u16) -> Option<RunningGame>;
/// The inode of a socket bound to local `port` in a `/proc/net/udp` or `udp6` text.
pub fn udp_inode(table: &str, port: u16) -> Option<u64>;
/// `Config path:` and `Read data path:` from a log's text (first 100 lines).
pub fn log_paths(log: &str) -> (Option<PathBuf>, Option<PathBuf>);
```

Steps:
1. `udp_inode`: skip the header line; per line split on whitespace; field 1 is `local_address`;
   its part after `:` parsed as hex u16 equal to `port` -> field 9 parsed as u64 (skip lines that
   don't parse; an inode of 0 doesn't count).
2. `log_paths`: for each of the first 100 lines, find `"Config path: "` / `"Read data path: "`
   anywhere in it; the path is the rest of the line, trimmed. (Don't parse `Write data path`: it has
   a ` [..MB]` suffix.)
3. `find` (all of it under `#[cfg(target_os = "linux")]`; other targets return None): read
   `/proc/net/udp` and `/proc/net/udp6`, take the first inode found. For each numeric folder in
   `/proc`, read the links in its `fd` folder (unreadable ones skipped); the process with a link
   equal to `socket:[<inode>]` is the game. Among that process's fd links, the one whose file name
   is `factorio-current.log` is the log; read it (at most 64 KiB) and fill `config`/`read_data` with
   `log_paths`. No socket, no process or no log: None. Log at info what was found ("running
   Factorio (pid N): config X, data Y") or at info why not.
4. `install_root`: `read_data.parent()`.

Out of scope: using it (wave 2: keybinds from `config`, falling back to `Install::config_ini()`;
the install from `install_root` unless `--factorio`), Windows/macOS (None for now).

Acceptance (unit tests):
- `udp_inode` of the two-line sample above with 34200 == Some(987654); with 34201 == None; a line
  with inode 0 on that port is skipped.
- `log_paths` of the sample log == (Some("/home/u/factorio/config/config.ini"),
  Some("/home/u/factorio/data")); of "" == (None, None).
- `RunningGame { read_data: Some("/s/Factorio/data"), .. }.install_root()` == Some("/s/Factorio").
- A test that binds a UDP socket on 127.0.0.1 port 0 in the test process, reads its port, and
  checks that `udp_inode` on the real `/proc/net/udp` finds an inode for it, and that the test
  process's own fd folder has `socket:[that inode]` (Linux only, `#[cfg(target_os = "linux")]`).
  (`find` itself then returns None for the test process: it has no `factorio-current.log`. Check
  that too.)

## PC1: Commands for playing, and `cinfo`

Goal: the client can send `walk`, `mine`, `mine_stop`, `pickup`, `pickup_stop` and `rotate`, and the
world keeps the character's `cinfo` (speed multipliers, reach) and where it is mining (`me`'s `mx`, `my`).

Context: `client/crates/protocol/src/lib.rs` (`Command`, `Session::command`, `FIXED_ONE`),
`client/crates/protocol/src/messages.rs` (`Me`, `ServerMsg`, the decoder's match on `t`; how a
JSON-only message such as `u.wd` is decoded), `client/crates/world/src/lib.rs` (`World`,
`PlayerState`, `World::apply`'s `ServerMsg::Me` arm). The bridge's `docs/PROTOCOL.md` rows `walk`,
`mine`, `mine_stop`, `pickup`, `pickup_stop`, `rotate`, `me`, `cinfo` (in
`/home/jim/repos/Unleashed-Bridge/docs/PROTOCOL.md`).

Files: `client/crates/protocol/src/lib.rs`, `client/crates/protocol/src/messages.rs`,
`client/crates/world/src/lib.rs`.

Interfaces:
```rust
// protocol/src/lib.rs
/// An entity named in a command: unit number (0 when it has none) and prototype id, position in
/// 1/256 tile (the entity's identity, as the bridge's records give it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target { pub unit: u64, pub proto: u32, pub x: i64, pub y: i64 }
// new Command variants:
/// Walk in a 16-way direction (only the 8 even ones are used), or stop (None). Repeat every
/// ~150 ms while held: the bridge stops it 0.5 s after the last.
Walk { dir: Option<u8> },
/// Mine `target` (None: nothing named, the bridge mines what is at the point), the cursor being
/// `offset` tiles from the character as the client draws it. Repeat every ~150 ms while held.
Mine { target: Option<Target>, offset: [f64; 2] },
MineStop,
/// Pick up items in reach (Factorio's pick-items held). Repeat every ~150 ms while held.
Pickup,
PickupStop,
/// Rotate the entity (`reverse`: the other way).
Rotate { target: Target, reverse: bool },

// protocol/src/messages.rs, Me gets:
/// While mining: the mined entity's position (1/256 tile).
#[serde(default)] pub mx: Option<i64>,
#[serde(default)] pub my: Option<i64>,
// new:
/// The character tab (`cinfo`): multipliers in thousandths, distances in tenths of a tile.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Default)]
pub struct CharInfo {
    #[serde(default)] pub run: i64,   // running speed, thousandths of normal
    #[serde(default)] pub eqmv: i64,  // equipment's movement bonus, thousandths
    #[serde(default)] pub mine: i64,  // mining speed, thousandths of normal
    #[serde(default)] pub reach: i64,
    #[serde(default)] pub rreach: i64,
    #[serde(default)] pub pick: i64,
}
// ServerMsg gets:  CharInfo(CharInfo),

// world/src/lib.rs, PlayerState gets:
/// Where the character is mining (tiles), while it mines.
pub mining_at: Option<[f64; 2]>,
// World gets:
/// The character tab, once the bridge sent it.
pub char_info: Option<CharInfo>,
impl World {
    /// The character's running speed multiplier: (run + eqmv) / 1000, or 1 before any `cinfo`.
    pub fn run_factor(&self) -> f64;
}
```

Steps:
1. `Session::command` arms (each one message, sent like the others):
   - `Walk { dir: Some(d) }` -> `{"t":"walk","d":d}`; `Walk { dir: None }` -> `{"t":"walk","d":-1}`.
   - `Mine { target, offset }` -> `{"t":"mine","u":..,"p":..,"x":..,"y":..,"ox":..,"oy":..}` with a
     target, `{"t":"mine","n":1,"ox":..,"oy":..}` without; `ox`/`oy` = `(offset * FIXED_ONE).round()`
     as i64.
   - `MineStop` -> `{"t":"mine_stop"}`; `Pickup` -> `{"t":"pickup"}`; `PickupStop` -> `{"t":"pickup_stop"}`.
   - `Rotate { target, reverse }` -> `{"t":"rotate","u":..,"p":..,"x":..,"y":..,"rev":0 or 1}`.
   Put the JSON building in a free function `fn command_json(c: &Command) -> Vec<Value>` only for
   these new variants if that makes testing easier (the existing arms can stay as they are).
2. Decode `"cinfo"` as `ServerMsg::CharInfo` with serde from the message map (unknown fields
   ignored), as the other JSON messages are.
3. `World::apply`: `CharInfo(c)` -> `self.char_info = Some(*c)`; in the `Me` arm set
   `player_state.mining_at` = `Some([mx/256, my/256])` when `m`, `mx` and `my` are all Some, else
   None. Clear `char_info` where the world clears the rest of the character's state on a new
   `welcome` (if it does; if it doesn't, leave it: `cinfo` is resent at the handshake).
4. `run_factor`: `char_info.map_or(1.0, |c| (c.run + c.eqmv) as f64 / 1000.0)`; a result <= 0
   counts as 1.

Out of scope: anything that sends these commands (wave 2), other commands.

Acceptance (unit tests):
- `command_json` (or however step 1 is tested) of `Walk { dir: Some(4) }` == `{"t":"walk","d":4}`;
  `Walk { dir: None }` has `"d":-1`; `Mine { target: None, offset: [1.5, -0.25] }` ==
  `{"t":"mine","n":1,"ox":384,"oy":-64}`; `Rotate { target: Target{unit:7,proto:3,x:256,y:-128},
  reverse: true }` == `{"t":"rotate","u":7,"p":3,"x":256,"y":-128,"rev":1}`.
- Decoding `{"t":"cinfo","k":5,"run":1300,"eqmv":0,"reach":100,"pick":10,"craft":1000}` gives
  `CharInfo { run: 1300, reach: 100, pick: 10, .. }`; after `apply`, `run_factor()` == 1.3.
- `run_factor()` with no `cinfo` == 1.0.
- `apply` of a `me` with `m: 40, mx: 512, my: -256` -> `mining_at == Some([2.0, -1.0])`; a later
  `me` without `m` -> None.

## CO1: Collision data from the dump

Goal: the assets know, from the data dump, each character prototype's running speed and collision
box, which entity prototypes block the character (and their north-facing collision boxes), which
tiles block it, and each tile's walking speed modifier.

Context: `client/crates/assets/src/lib.rs` (`GraphicsDb`, `GraphicsDb::from_dump`, `is_entity`: how
it walks the dump's types), any of the dump readers (e.g. `smoke.rs`) for the style. The dump is
`data-raw-dump.json`, `{type: {name: prototype}}`. What it holds (checked in Factorio 2.1's dump):
- `character.character`: `running_speed` 0.15, `collision_box` [[-0.2,-0.2],[0.2,0.2]], no `collision_mask`.
- `utility-constants.default.default_collision_masks`: `{type: {"layers": {layer: true, ...}, ...}}`,
  e.g. `character` {player, train, is_object}, `container` {item, object, player, water_tile,
  is_object, is_lower_object}, `transport-belt` {floor, meltable, object, transport_belt,
  water_tile}, `resource` {resource}.
- A prototype's own `collision_mask` (same shape, `{"layers": {...}}`) replaces its type's default.
- Tiles: `tile.<name>.collision_mask.layers` (water has `player`), `walking_speed_modifier`
  (concrete 1.4; absent means 1).

Files: `client/crates/assets/src/collision.rs` (new), `client/crates/assets/src/lib.rs` (`pub mod
collision;`, a `pub collision: collision::CollisionDb` field on `GraphicsDb`, filled in `from_dump`).

Interfaces:
```rust
// assets/src/collision.rs
/// A box relative to the entity's position, tiles: [[x1, y1], [x2, y2]].
pub type BoxTiles = [[f64; 2]; 2];
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterMotion { pub running_speed: f64, pub collision_box: BoxTiles }
#[derive(Debug, Clone, Default)]
pub struct CollisionDb {
    /// Character prototypes, by name.
    pub characters: HashMap<String, CharacterMotion>,
    /// Entity prototypes that block a character, by name: their north-facing collision box.
    pub blocking: HashMap<String, BoxTiles>,
    /// Tiles a character can't walk on, by name.
    pub blocking_tiles: HashSet<String>,
    /// Tiles' walking speed modifiers other than 1, by name.
    pub tile_speed: HashMap<String, f64>,
}
impl CollisionDb {
    pub fn from_dump(dump: &Value) -> Self;
    /// The collision box of a blocking entity turned to 16-way direction `dir` (see Steps).
    pub fn turned(b: BoxTiles, dir: u8) -> BoxTiles;
    /// The tile's walking speed modifier (1 when not listed).
    pub fn tile_speed(&self, tile: &str) -> f64;
}
```

Steps:
1. `fn layers(mask: &Value) -> HashSet<String>`: the keys of `mask["layers"]` whose value is `true`.
   `fn entity_mask(dump, type_name, proto) -> HashSet<String>`: `layers(proto["collision_mask"])` if
   the prototype has one, else `layers(defaults[type_name])` with `defaults =
   dump["utility-constants"]["default"]["default_collision_masks"]`, else empty.
2. Characters: for each `dump["character"]` entry, `running_speed` (number, default 0.15) and
   `collision_box` (default [[-0.2,-0.2],[0.2,0.2]]). The character's layers: `entity_mask(dump,
   "character", character.character)` (the prototype named `character`; if missing, the
   `character` type default).
3. Blocking entities: for every type in the dump except `character`, `cliff` (its boxes depend on the
   cliff's orientation, not sent yet: left for later) and `tile`, every prototype with a
   `collision_box`: if `entity_mask` shares a layer with the character's layers, insert its
   `collision_box` (as `[[x1,y1],[x2,y2]]` f64) into `blocking` under its name. A prototype whose
   box has zero width or height is skipped.
4. Tiles: for each `dump["tile"]` entry: if `layers(tile["collision_mask"])` shares a layer with
   the character's, insert into `blocking_tiles`; if `walking_speed_modifier` is a number other
   than 1.0, insert it into `tile_speed`.
5. `turned(b, dir)`: the quarter `q = ((dir + 2) % 16) / 4` (0 north, 1 east, 2 south, 3 west);
   turn the box clockwise `q` times, one turn mapping `[[x1,y1],[x2,y2]]` to `[[-y2,x1],[-y1,x2]]`.
6. `GraphicsDb::from_dump` sets `db.collision = CollisionDb::from_dump(dump)`; log at info
   "collision: {} blocking entity prototypes, {} blocking tiles".

Out of scope: using any of it (WK1 and wave 2), cliffs, vehicles' and units' own collision.

Acceptance (unit tests in `collision.rs` with a small JSON dump built in the test with `json!`:
a character (no mask), default masks for character {player, train, is_object}, container {object,
player}, transport-belt {floor, transport_belt}, resource {resource}; a `container.wooden-chest`
box [[-0.35,-0.35],[0.35,0.35]], a `transport-belt.transport-belt` box [[-0.4,-0.4],[0.4,0.4]], a
`resource.iron-ore` box [[-0.1,-0.1],[0.1,0.1]], a `simple-entity.rock` with its own mask {player}
and box [[-1.5,-1.1],[1.5,1.1]], a `cliff.cliff` with a box, tiles `water` {player, water_tile},
`grass-1` {ground_tile}, `concrete` {ground_tile} with walking_speed_modifier 1.4):
- `blocking` has exactly `wooden-chest` and `rock` (not the belt, the ore or the cliff).
- `blocking_tiles` == {water}; `tile_speed("concrete")` == 1.4, `tile_speed("grass-1")` == 1.0.
- `characters["character"]` == `{ running_speed: 0.15, collision_box: [[-0.2,-0.2],[0.2,0.2]] }`.
- `turned([[-1.5,-1.1],[1.5,1.1]], 4)` == `[[-1.1,-1.5],[1.1,1.5]]`; with 8 ==
  `[[-1.5,-1.1],[1.5,1.1]]`; `turned([[-1.0,-2.0],[0.0,1.0]], 4)` == `[[-1.0,-1.0],[2.0,0.0]]`;
  `turned(b, 0)` == b.

## WK1: Walking one tick, and the predicted character

Goal: `world::walk` steps a character one tick (8-way, sliding along obstacles, on the tile's
speed), and `WalkPredictor` shows the character where the client's own input has taken it: the
bridge's last `me` replayed forward with the inputs the game hasn't acted on yet.

Context: `client/crates/world/src/motion.rs` (`Pose`, `Predicted`: how it keeps the shown position
continuous with a decaying `offset`, `CORRECTION_TICKS`, `SNAP`, `distance`, `speed`; reuse those
constants and that approach), `client/crates/world/src/lib.rs` (module list).

Files: `client/crates/world/src/walk.rs` (new), `client/crates/world/src/lib.rs` (`pub mod walk;`).

Interfaces:
```rust
// world/src/walk.rs
/// An axis-aligned box in tiles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect { pub min: [f64; 2], pub max: [f64; 2] }
impl Rect {
    /// Whether the two overlap with some area (touching edges don't).
    pub fn overlaps(&self, o: &Rect) -> bool;
}
/// What the character walks on and into.
pub trait Ground {
    /// Whether the box hits something that blocks a character (a building, a tree, water...).
    fn blocked(&self, r: &Rect) -> bool;
    /// The walking speed modifier of the tile at `pos` (1 for most).
    fn speed_modifier(&self, pos: [f64; 2]) -> f64;
}
/// The walking character: its speed before the tile's modifier (tiles per tick: the prototype's
/// `running_speed` times `World::run_factor`) and its collision box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Walker { pub speed: f64, pub collision_box: [[f64; 2]; 2] }
/// Snaps a position to the game's 1/256 tile.
pub fn snap(p: [f64; 2]) -> [f64; 2];
/// The character's position after one tick walking in 16-way direction `dir` (None: standing).
pub fn step(pos: [f64; 2], dir: Option<u8>, w: &Walker, g: &impl Ground) -> [f64; 2];

/// The controlled character, predicted from the client's own input.
#[derive(Debug, Default)]
pub struct WalkPredictor { /* private */ }
impl WalkPredictor {
    /// From clock tick `clock_tick` on, the client asks to walk `dir` (None: stand).
    pub fn set_input(&mut self, clock_tick: u64, dir: Option<u8>);
    /// The game's word: the character was at `pos` on game tick `tick`, walking or not.
    pub fn push(&mut self, tick: u64, pos: [f64; 2], walking: bool);
    /// Ticks between the client asking and the game acting (measured; 2 until measured).
    pub fn lag(&self) -> u64;
    /// The pose to show at clock time `t` (ticks). None before the first `push`.
    pub fn at(&mut self, t: f64, w: &Walker, g: &impl Ground) -> Option<Pose>;
    /// Forgets everything (a new session or character).
    pub fn clear(&mut self);
}
```

Steps:
1. `snap`: each axis `(v * 256.0).round() / 256.0`.
2. `step`: if `dir` is None or `w.speed <= 0`, return `pos`. Angle `a = dir as f64 / 16.0 *
   TAU`; `v = [sin(a), -cos(a)] * w.speed * g.speed_modifier(pos)`; zero any component with
   `abs < 1e-9`. The box at p: `Rect { min: p + collision_box[0], max: p + collision_box[1] }`.
   If the box at `pos` is already blocked, return `snap(pos + v)` (never stuck inside something).
   Else try, in order: `pos + v`; if `v[0] != 0`, `[pos[0] + v[0], pos[1]]`; if `v[1] != 0`,
   `[pos[0], pos[1] + v[1]]`. The first whose `snap`ped box isn't blocked is returned (snapped).
   None: return `pos`. (The game slides along what it walks into; this is our rule for it.)
3. `WalkPredictor` state: `inputs: VecDeque<(u64, Option<u8>)>` (clock tick, dir; non-decreasing
   ticks; `set_input` with the same dir as the newest entry is ignored), `base: Option<(u64,
   [f64; 2])>` (the newest `push`), `lag_obs: VecDeque<u64>` (at most 5), `walk_asked:
   Option<u64>` (the clock tick a walk started from standing, until the game shows walking),
   `fresh: bool`, `offset`, `prev: Option<(f64, [f64; 2])>`, `distance`, `speed`, `orientation`.
4. `input_at(c: i64) -> Option<u8>`: the dir of the newest entry with tick <= c; None if none.
   `set_input`: if the newest entry's dir is None (or there is none) and `dir` is Some, set
   `walk_asked = Some(clock_tick)`; push. Prune: drop the oldest entries while the second-oldest
   has tick <= base tick - lag - 1 (so the entry in effect at the base stays).
5. `push(tick, pos, walking)`: ignore if `tick` < the base's tick. `base = Some((tick, pos))`,
   `fresh = true`. If `walking` and `walk_asked == Some(c0)` and `tick >= c0`: push `(tick -
   c0).min(30)` onto `lag_obs` (pop front past 5), `walk_asked = None`. `lag()` = the median of
   `lag_obs` (sorted, the middle element; for an even count the lower middle), or 2 when empty.
6. `replay(n: u64, w, g) -> [f64; 2]`: from `base.pos`, for game ticks `g_t = base.tick + 1 ..=
   base.tick + n` (n at most 60), `pos = step(pos, input_at(g_t as i64 - lag as i64), w, g)`.
   `raw(t)`: with `b = base.tick as f64`, if `t <= b` the base pos; else `i = (t - b).floor()`, `f
   = t - b - i`, `p0 = replay(i)`, `p1 = replay(i + 1)` (compute both in one pass), the lerp `p0 +
   (p1 - p0) * f`.
7. `at(t, w, g)`: as `Predicted::at` (same `t` handling: NaN means the last shown, a smaller `t` is
   treated as the previous one; on `fresh`, the offset keeps the shown position where it was and
   is dropped when larger than `SNAP`; the offset decays by `exp(-(t - pt) / CORRECTION_TICKS)`;
   `distance` and `speed` as there), with `raw` from step 6. `orientation`: `input_at(t.floor() as
   i64 - lag)` as `dir / 16.0` while Some; while None, the last orientation it had (0 at first).
8. `clear`: `*self = Self::default()`.

Out of scope: where the ground comes from (wave 2 builds it from the world), vehicles, the angled
`walk` (`a`).

Acceptance (unit tests in `walk.rs`, with a test `Ground` holding a list of `Rect`s and a
`modifier: f64`; `Walker { speed: 0.15, collision_box: [[-0.2,-0.2],[0.2,0.2]] }`):
- `step([0.5, 0.5], Some(0), ..)` with no obstacles == `[0.5, 90.0 / 256.0]` (0.35 snaps to 90/256).
- `step([0.0, 0.0], Some(2), ..)` == `[27.0 / 256.0, -27.0 / 256.0]`.
- `step([0.0, 0.0], None, ..)` == `[0.0, 0.0]`.
- With modifier 1.4: `step([0.0, 0.0], Some(0), ..)` == `[0.0, -54.0 / 256.0]`.
- A wall `Rect { min: [-10, -1], max: [10, -0.5] }`: from `[0.0, -0.25]`, `Some(2)` (north-east)
  slides: `[27.0 / 256.0, -0.25]`; `Some(0)` (north) stays at `[0.0, -0.25]`.
- Starting inside the wall (`[0.0, -0.75]`), `Some(0)` moves: `[0.0, snap(-0.9)]` = `[0.0, -230.0 /
  256.0]` (-0.9 * 256 = -230.4).
- `Rect::overlaps`: `[0,0]-[1,1]` and `[1,0]-[2,1]` (touching) false; with `[0.5,0.5]-[2,2]` true.
- Predictor, no obstacles: `push(100, [0,0], false)`, `set_input(100, Some(4))`, lag 2 (none
  measured): `at(105.0)` pos == `[152.0 / 256.0, 0.0]` (game ticks 102..105 walk east: 38, 76,
  114, 152 /256); `at(105.5)` pos x == `171.0 / 256.0` (half way to 190/256); orientation 0.25.
- Lag: `set_input(10, Some(4))` then `push(14, [0.1, 0], true)` -> `lag()` == 4; observations 4, 6,
  3 -> 4; with none -> 2.
- Continuity: after `at(105.0)` above, `push(104, [0.5, 0], true)` and `at(105.0)` again: the shown
  pos is unchanged (the offset makes up the difference, about -0.055 tile); `at(125.0)` then
  differs from the raw replay by less than 0.01 tile (the offset has decayed by `exp(-20/4)`).
  (That push also measures a lag of 4: walking asked at clock 100, seen at game tick 104.)
- A correction larger than `SNAP` (push a position 5 tiles away) is shown at once.

# Wave 2

Wave 1 is merged into `phase3` (51e0a9e): `keybinds.rs` (app), `running.rs` and `collision.rs`
(assets, `GraphicsDb::collision`), `world::walk`, the play commands and `World::char_info` /
`run_factor` / `PlayerState::mining_at`.

**Order:** 2a: CB1 and GR1 in parallel (different files). 2b: GW1 (game.rs), after both. 2c: IW1
(main.rs and the new control.rs), after GW1. Then tester, look.py.

**Decided here:**
- The ground the predictor walks on is built each frame from the static entities (chunk records)
  and tiles within 24 tiles of the character; movers (biters, cars) are not obstacles (the game
  corrects).
- The entity under the cursor: of the static entities whose selection box (turned by their
  direction) holds the cursor, a non-resource before a resource, then the smallest box. Movers
  aren't picked yet.
- The cursor box is the game's own (`utility-sprites.cursor_box.regular`), drawn over everything
  in the object pass. (At night it is lit like the world: a known difference for now.)
- When the client controls the character (not `--spectate`, not in a vehicle, the collision data
  loaded), the character is drawn from `WalkPredictor`; otherwise from Phase 2's `Predicted` as now.

## CB1: The cursor box

Goal: the graphics can draw Factorio's cursor box (the four corner brackets) round a rectangle.

Context: the dump's `utility-sprites.default.cursor_box.regular` is a list:
```
{"sprite": {filename: "__core__/graphics/cursor-boxes-32x32.png", width 64, height 64, scale 0.5, x 0, y 0, shift [0,0]}, "is_whole_box": true, "side_length": 1, "side_height": 1}
{"sprite": {"filename": "__core__/graphics/cursor-boxes.png", ..., "x": 256, "y": 0, "shift": [0.46875, 0.46875]}, "max_side_length": 0.4}
{"sprite": {..., "x": 192, "shift": [0.5, 0.5]}, "max_side_length": 0.7}
{"sprite": {..., "x": 128, "shift": [0.5, 0.5]}, "max_side_length": 1.05}
{"sprite": {..., "x": 64,  "shift": [0.5, 0.5]}, "max_side_length": 3.5}
{"sprite": {..., "x": 0,   "shift": [0.5, 0.5]}, "max_side_length": 4}
```
Each non-whole sprite is the box's **top-left corner** bracket (its pixels are in the frame's top
left; the shift puts the frame's top-left corner on the anchor point). `client/crates/assets/src/
graphics.rs` (`single_layer`, `Layer`: `rect`, `scale`, `shift`, `size_tiles()`),
`client/crates/assets/src/lib.rs` (`GraphicsDb`, `from_dump`: how `wire_pictures` / `daytime_lut`
are read from `utility-sprites`), `client/crates/app/src/graphics.rs` (`push_layer(rect, centre,
size, rotation, tint, key, out)`: rotation in radians, clockwise on screen, about the centre;
`place_wires` as an example; `SortKey`).

Files: `client/crates/assets/src/cursor.rs` (new), `client/crates/assets/src/lib.rs` (`pub mod
cursor;`, a `pub cursor_box: Option<cursor::CursorBox>` on `GraphicsDb`, filled in `from_dump`),
`client/crates/app/src/graphics.rs` (`place_cursor_box`).

Interfaces:
```rust
// assets/src/cursor.rs
#[derive(Debug, Clone)]
pub struct CursorBox {
    /// The picture for a box of exactly one tile (`is_whole_box`), centred on it.
    pub whole: Option<Layer>,
    /// The top-left corner brackets, by the largest box side they are for, smallest first.
    pub corners: Vec<(f32, Layer)>,
}
impl CursorBox {
    /// From `utility-sprites.default.cursor_box.regular`; None when absent or with no corners.
    pub fn from_dump(dump: &Value) -> Option<Self>;
    /// The corner for a box whose shorter side is `side` tiles: the first with `max >= side`, else
    /// the last.
    pub fn corner_for(&self, side: f64) -> &Layer;
}
/// Where the corner sprite goes for each corner of the box `[x1, y1, x2, y2]` (tiles): (centre,
/// rotation in radians clockwise), top-left, top-right, bottom-right, bottom-left. The top-left
/// one is the corner point plus `shift`; each next one turns `shift` a quarter clockwise
/// (`[sx, sy] -> [-sy, sx]`) about its own corner point, with rotation `k * PI / 2`.
pub fn corner_places(b: [f64; 4], shift: [f32; 2]) -> [((f64, f64), f32); 4];

// app/src/graphics.rs, Graphics:
/// Adds the cursor box round `b` (`[x1, y1, x2, y2]`, tiles): the whole-box picture when `b` is
/// within 0.01 of one tile both ways, else the four corners from `corner_places`. Sort key
/// `(2, RenderLayer::AirObject, i64::MAX, i64::MAX, i)` (over everything in the object pass).
/// Nothing when the database has no cursor box.
pub fn place_cursor_box(&mut self, b: [f64; 4], out: &mut Vec<(SortKey, SpriteInstance)>);
```

Steps:
1. `from_dump`: each entry's `sprite` through `single_layer`; `is_whole_box: true` -> `whole`; else
   with a numeric `max_side_length` -> `corners`; sort corners by max.
2. `corner_places`: the corner points `[x1,y1]`, `[x2,y1]`, `[x2,y2]`, `[x1,y2]`; shift `s0 =
   shift`, `s1 = [-s0[1], s0[0]]`, `s2 = [-s1[1], s1[0]]`, `s3 = [-s2[1], s2[0]]`; centre k = point k
   + s_k; rotation `k * FRAC_PI_2`.
3. `place_cursor_box`: side = min(width, height); for the whole box, centre = the box's centre +
   its shift; size = `layer.size_tiles()`; tint `layer.tint`. Corners: `corner_for(side)`, size its
   `size_tiles()`, at `corner_places(b, layer.shift)`.

Out of scope: picking what to box (GR1), calling it (GW1), other cursor kinds (`not_allowed`...).

Acceptance (unit tests in `cursor.rs`):
- `corner_places([0.0, 0.0, 2.0, 1.0], [0.5, 0.5])` == `[((0.5, 0.5), 0.0), ((1.5, 0.5), PI/2),
  ((1.5, 0.5), PI), ((0.5, 0.5), 3PI/2)]` (to 1e-6; with a 2x1 box the right corners' centres
  come out at x 2-0.5).
- `from_dump` of a JSON copy of the six entries above: `whole` Some, 5 corners, `corner_for(0.3)`
  is the x 256 one, `corner_for(0.7)` the x 192 one, `corner_for(2.0)` the x 64 one, `corner_for(9.0)`
  the x 0 one (the last).
- `from_dump(&json!({}))` is None.

## GR1: The ground under the character, and what is under the cursor

Goal: `ground.rs` gives `world::walk` the obstacles and tile speeds near the character, and
`pick.rs` finds the static entity under a point.

Context: `client/crates/world/src/walk.rs` (`Ground`, `Rect`), `client/crates/assets/src/
collision.rs` (`CollisionDb`: `blocking`, `blocking_tiles`, `tile_speed`, `turned`),
`client/crates/world/src/lib.rs` (`World::chunks`, `Chunk::entities`, `Entity` (x, y in 1/256 tile,
`dir` 16-way, `unit`, `proto`), `entity_protos` (`EntityProto { name, kind, selection: [x1,y1,x2,y2]
north-facing }`), `tile_protos`, `tile_at(x, y)`, `CHUNK_SIZE`), `client/crates/protocol/src/lib.rs`
(`Target`).

Files: `client/crates/app/src/ground.rs` (new), `client/crates/app/src/pick.rs` (new),
`client/crates/app/src/main.rs` (only `mod ground; mod pick;`).

Interfaces:
```rust
// app/src/ground.rs
/// What blocks the character near one point, gathered once a frame.
pub struct NearGround<'a> {
    world: &'a World,
    db: &'a CollisionDb,
    rects: Vec<Rect>,
}
/// How far round the character obstacles are gathered (tiles).
pub const GROUND_RADIUS: f64 = 24.0;
impl<'a> NearGround<'a> {
    /// The blocking static entities whose turned collision box is within `GROUND_RADIUS` of `at`.
    pub fn gather(world: &'a World, db: &'a CollisionDb, at: [f64; 2]) -> Self;
}
impl Ground for NearGround<'_> { ... }

// app/src/pick.rs
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Picked {
    pub target: Target,
    /// Its selection box in the world, `[x1, y1, x2, y2]` tiles.
    pub sel: [f64; 4],
}
/// The static entity under `p` (tiles), if any (see Steps).
pub fn pick(world: &World, p: [f64; 2]) -> Option<Picked>;
/// A north-facing box `[x1, y1, x2, y2]` turned to 16-way `dir` (the nearest quarter, as
/// `CollisionDb::turned`).
pub fn turn_box(b: [f64; 4], dir: u8) -> [f64; 4];
```

Steps:
1. `gather`: for chunks `(cx, cy)` from `floor((at - R) / CHUNK_SIZE)` to `floor((at + R) /
   CHUNK_SIZE)`, each entity whose prototype's name is in `db.blocking`: box =
   `CollisionDb::turned(b, e.dir)` offset by the entity's position (`x / 256`, `y / 256`); keep it if
   it overlaps the square `at ± R`. 
2. `blocked(r)`: any gathered rect `overlaps(r)`; else any tile overlapped by `r` (tile columns
   `floor(r.min.x) ..= ceil(r.max.x) - 1`, rows likewise) whose `tile_at` id names (via
   `tile_protos`) a tile in `db.blocking_tiles`. Unknown tiles (no chunk yet) don't block.
3. `speed_modifier(pos)`: the tile at `pos`'s `db.tile_speed(name)`, 1.0 when unknown.
4. `turn_box`: as `CollisionDb::turned` on `[[x1,y1],[x2,y2]]`.
5. `pick`: chunks round `p` (the one holding it and its 8 neighbours); for each entity with a
   prototype, its `turn_box(selection, dir)` offset by its position; those with `x1 <= p.x <= x2`
   and `y1 <= p.y <= y2`. Best: a prototype of kind other than `"resource"` before a resource;
   then the smaller area; then the lower unit number. `Target { unit, proto, x, y }` from the entity.

Out of scope: movers (not obstacles, not picked), cliffs, calling these (GW1).

Acceptance (unit tests, with a `World` built in the test: one chunk (0,0) of 32x32 tiles all
grass (id 1) except tile (5, 5) water (id 2); tile protos 1 `grass-1`, 2 `water`, 3 `concrete`;
entity protos 10 `wooden-chest` (kind container, selection [-0.5,-0.5,0.5,0.5]), 11 `iron-ore`
(kind resource, selection [-0.5,-0.5,0.5,0.5]), 12 `furnace` (kind furnace, selection
[-1,-1,1,1]), 13 `transport-belt` (selection [-0.5,-0.5,0.5,0.5]); a `CollisionDb` with
`blocking` {wooden-chest: [[-0.35,-0.35],[0.35,0.35]], furnace: [[-0.9,-0.9],[0.9,0.9]], rock:
[[-1.5,-1.0],[1.5,1.0]]}, `blocking_tiles` {water}, `tile_speed` {concrete: 1.4}):
- A chest at (2.5, 2.5): `blocked(Rect{min:[2.0,2.0],max:[2.3,2.3]})` true; at `[1.0,1.0]-[1.5,1.5]`
  false. A belt at (8.5, 8.5) blocks nothing.
- `blocked` of a rect over tile (5, 5) (`[5.2,5.2]-[5.4,5.4]`) true; `[4.0,4.0]-[5.0,5.0]` (touching
  the water tile's corner only) false.
- A rock entity (proto 14 `rock`, selection [-1.5,-1,1.5,1]) at (10, 10) facing east (dir 4):
  its gathered rect is `[9.0, 8.5]-[11.0, 11.5]`.
- A chest at (40.5, 2.5) (chunk (1,0), 38 tiles from `at` (2.5,2.5)) isn't gathered (outside R).
- `speed_modifier` on a concrete tile 1.4, on grass 1.0, off the map 1.0.
- `pick`: a chest at (3.5, 3.5) over iron ore at (3.5, 3.5): `pick([3.6, 3.4])` is the chest; ore
  alone at (6.5, 6.5): `pick([6.5, 6.5])` is the ore with `sel` `[6.0, 6.0, 7.0, 7.0]`; a furnace
  at (12.0, 12.0) and a chest at (12.5, 12.5): `pick([12.6, 12.6])` is the chest (smaller);
  `pick([20.0, 20.0])` None.
- `turn_box([-1.0, -2.0, 0.0, 1.0], 4)` == `[-1.0, -1.0, 2.0, 0.0]`.

## GW1: The game plays: the predicted character, the cursor, the commands

Goal: `Game` predicts the controlled character with `WalkPredictor` on the `NearGround`, finds and
boxes the entity under the cursor, and passes play commands to the bridge.

Context: `client/crates/app/src/game.rs` (`Game`, `connect`, `update`'s `ServerMsg::Me` and
`Welcome`/`Surface` arms where `predicted` is pushed and cleared, `player_pose`, `scene`: where the
player's look is made and where `self.sorted` is filled and sorted), `ground.rs`, `pick.rs` (GR1),
`graphics.rs` `place_cursor_box` (CB1), `client/crates/world/src/walk.rs`, `World::run_factor`,
`GraphicsDb::collision` (`characters`).

Files: `client/crates/app/src/game.rs`.

Interfaces:
```rust
// Game gets:
/// The controlled character predicted from the client's own input (see `world::walk`).
walk: WalkPredictor,
/// The client plays (sends input and predicts): false for `--spectate` and offscreen.
pub playing: bool,
/// The entity the cursor is on, boxed in the scene (set by the app each frame).
pub hovered: Option<Picked>,
impl Game {
    /// The walk the client asks for from now (clock time `ticks`): the predictor's input. Sends
    /// nothing (the app sends `Command::Walk`).
    pub fn set_walk(&mut self, ticks: f64, dir: Option<u8>);
    /// Sends a command to the bridge.
    pub fn send(&self, c: Command);
    /// The static entity under `p` (tiles).
    pub fn pick(&self, p: [f64; 2]) -> Option<Picked>;
    /// Whether the controlled character is drawn from the walk prediction.
    fn walk_predicted(&self) -> bool;
}
```

Steps:
1. `connect`: `walk: Default::default()`, `playing: true`, `hovered: None`. The offscreen path
   (`offscreen.rs`) sets `playing = false` where it sets `glide_movers = false`.
2. `update`: in the `Me` arm, also `self.walk.push(tick, pos, walking)` (same values as
   `predicted`); `Welcome`/`Surface` also `self.walk.clear()`.
3. `fn walker(&self) -> Option<Walker>`: the graphics db's `collision.characters` entry for the
   name of the first `entity_protos` of kind `"character"` (as `scene` picks the player's
   prototype); `Walker { speed: running_speed * self.world.run_factor(), collision_box }`. None
   without graphics, db or entry.
4. `walk_predicted`: `playing && glide_movers && world.player_state.vehicle.is_none() &&
   walker().is_some()`.
5. `player_pose(ticks)`: when `walk_predicted()`, gather `NearGround` (its `ids`: a
   `blocking: HashMap<u32, BoxTiles>` field on `Game` from `ground::blocking_ids`, rebuilt when
   the number of `entity_protos` or the graphics db changes: keep `(proto count, db loaded)` it was
   built for) at the last shown position
   (else the world's player position) and return `self.walk.at(ticks, &walker, &ground)`, falling
   back to the current path when it returns None. Otherwise as now. (`walk` borrows `self.walk`
   mutably while the ground borrows `self.world` and the db: split the borrows by taking the
   fields directly.)
6. While `walk_predicted()`, the player's facing in `scene` comes from the pose's orientation
   when walking (`pose.speed > 0`), else as now.
7. `set_walk`: `self.walk.set_input(ticks.floor().max(0.0) as u64, dir)`.
8. `scene`: after the entities, when `hovered` is Some and graphics exist,
   `place_cursor_box(h.sel, &mut self.sorted)` (before the sort).
9. `pick`: `pick::pick(&self.world, p)`. `send`: `self.conn.send(c)`.

Out of scope: input handling (IW1), vehicles (they keep Phase 2's path).

Acceptance: `cargo test --workspace` (existing tests pass; add one: a `Game`-free test isn't
possible for `player_pose`, so test `walker`'s arithmetic as a free fn `fn walker_of(running_speed,
collision_box, run_factor) -> Walker` with 0.15, the box, 1.3 -> speed 0.195). Clippy, fmt clean.
`cargo run --release -- --offline --exit-after 2` still runs (no bridge needed).

## IW1: Input: walking, mining, picking up, rotating, the map view

Goal: the client plays: the user's keybinds walk the character, mine and rotate what's under the
cursor, pick up items, zoom, and switch to the map view (free camera), with the commands sent to
the bridge as Factorio sends its input.

Context: `client/crates/app/src/main.rs` (`App`, `init`, `key`, `redraw`, `window_event`; the camera's
keys, drag, edge scroll, follow), `keybinds.rs` (`Keybinds::load`, `held`, `pressed`, `Control`,
`Input`, `Mods`), `client/crates/assets/src/running.rs` (`find`, `install_root`),
`client/crates/assets/src/install.rs` (`Install::find`, `config_ini`), `game.rs` (GW1's `set_walk`,
`send`, `pick`, `hovered`, `playing`, `player_pose`, `world.player_state.mining`), `camera.rs`
(`screen_to_world`, `keys`), the protocol's `Command` and `Target`.

Files: `client/crates/app/src/control.rs` (new), `client/crates/app/src/main.rs`.

Interfaces:
```rust
// app/src/control.rs
/// How often held input is repeated to the bridge (it drops a walk 0.5 s after the last).
pub const REPEAT: Duration = Duration::from_millis(150);
/// The 16-way direction of the held movement keys (None: none, or they cancel out).
pub fn walk_dir(up: bool, down: bool, left: bool, right: bool) -> Option<u8>;
/// Held input, and what was last sent for it.
#[derive(Default)]
pub struct Controls {
    pub up: bool, pub down: bool, pub left: bool, pub right: bool,
    pub mine: bool, pub pick: bool,
    /// The map view: the movement keys pan the camera, the character stands.
    pub map: bool,
    sent_walk: Option<(Option<u8>, Instant)>,
    sent_mine: Option<(Option<Target>, Instant)>,
    sent_pick: Option<Instant>,
}
impl Controls {
    /// The walk to ask for now: the held direction, None in the map view.
    pub fn walk(&self) -> Option<u8>;
    /// The commands due at `now` given the walk, the hovered target and the cursor's offset from the
    /// character, updating what was sent (see Steps).
    pub fn due(&mut self, now: Instant, target: Option<Target>, offset: [f64; 2]) -> Vec<Command>;
}
```

Steps:
1. `walk_dir`: dx = right - left, dy = down - up (each -1, 0, 1); (0, 0) None; else the 16-way
   direction of that vector: (0,-1) 0, (1,-1) 2, (1,0) 4, (1,1) 6, (0,1) 8, (-1,1) 10, (-1,0) 12,
   (-1,-1) 14.
2. `due`:
   - Walk: `w = self.walk()`. If `w` differs from the last sent walk's dir (or nothing sent yet and
     `w` is Some), send `Walk { dir: w }` now. Else if `w` is Some and `REPEAT` has passed since
     the last send, send it again. (A None is sent once, on the change.)
   - Mine: while `mine`: send `Mine { target, offset }` when the target differs from the last
     sent or `REPEAT` has passed; on release (mine false, something sent) send `MineStop` once and
     forget.
   - Pick: while `pick`: `Pickup` every `REPEAT` (at once on press); on release `PickupStop` once.
3. `main.rs`, `Options`: `--spectate` (no input sent, the map view always; `--auto-pan` implies it)
   and `--factorio-config PATH` (the `config.ini` to read keybinds from). Add both to `USAGE`, and
   replace USAGE's "Keys:" text: "Keys: Factorio's own (from the config.ini the running game
   loaded): move, mine, pick up, rotate, zoom, map view (free camera: move keys pan, drag, screen
   edges). F11 fullscreen, F10 next present mode, Ctrl+Q quits."
4. `init`: `let running = unleashed_assets::running::find(self.opts.bridge_port)` (not offline).
   The install: `--factorio` if given, else `running.install_root()`, else `Install::find(None)`
   as now. Keybinds: `--factorio-config`, else `running.config`, else `install.config_ini()`;
   `Keybinds::load(path)`; keep them on `App`. Log which config was used and why.
5. Input events: keys -> `Input::Key(code)`, mouse buttons -> `Input::Mouse(button)`, wheel (each
   line step) -> `WheelUp` / `WheelDown`; mods from `self.modifiers` (`shift_key()`,
   `control_key()`, `alt_key()`). For each input: held controls (`held`): MoveUp/Down/Left/Right
   set `controls.up` etc. (and in the map view `camera.keys` the same way), Mine sets `mine`,
   PickItems sets `pick`, on press and release. Pressed controls (`pressed`, on press only):
   ToggleMap flips `map` (leaving it: follow the character again; entering: stop following),
   Rotate / ReverseRotate send `Rotate { target, reverse }` for the hovered entity (none: nothing),
   ZoomIn / ZoomOut zoom one step (`zoom_at(+1/-1, anchor)` as the wheel did). The old hard-coded
   WASD, Home and F follow-toggle go; F11, F10 and Ctrl+Q stay. With `--spectate`, ignore the
   held/pressed play controls except the move keys (pan) and zoom.
6. Drag panning (left or middle button) and edge scrolling only in the map view (or spectating).
   Outside the map view the camera always follows the character (`follow` true).
7. `redraw`, before `game.scene`: when playing (not spectating, connected):
   - cursor world position = `camera.screen_to_world(cursor, viewport)`; `game.hovered =
     game.pick(pos)` (None when the cursor is outside the window).
   - The character's shown position = `game.player_pose(ticks)`'s pos; `offset` = cursor - that.
   - The walk asked for: `controls.walk()`, but None while mining (`controls.mine` held and the
     world says `player_state.mining` is Some: the game stands the character while it mines).
     `game.set_walk(ticks, that)`.
   - Send each of `controls.due(now, game.hovered.map(|h| h.target), offset)` with `game.send`.
   When spectating, `game.playing = false` and nothing is sent.
8. Window focus lost (`WindowEvent::Focused(false)`): clear every held flag in `controls` and
   `camera.keys` (so a key released elsewhere doesn't keep walking).

Out of scope: building, the quickbar, vehicles' driving keys, shooting, the map chart.

Acceptance (unit tests in `control.rs`):
- `walk_dir(true, false, false, false)` 0; `(true,false,false,true)` 2; `(false,true,true,false)`
  10; `(true,true,false,false)` None; `(false,false,true,false)` 12.
- `due` with up held at t0: [Walk{Some(0)}]; at t0+100 ms: []; at t0+160 ms: [Walk{Some(0)}];
  released at t0+200 ms: [Walk{None}]; at t0+400 ms: [].
- In the map view with up held: `walk()` None, and `due` sends Walk{None} once if a walk was sent.
- Mine held with target A at t0: [Mine{A}]; target B at t0+50 ms: [Mine{B}]; released: [MineStop];
  then []. Pick held: [Pickup] at once, again after 150 ms, [PickupStop] on release.
Then `cargo run --release -- --offline --exit-after 2` and `--spectate --offline --exit-after 2` run.

# Play test fixes (from look.py, 2026-12-06)

The user's play test: `play-water` passed; `play-walk` and `play-hands` failed. Fixed before wave
3. **Order:** EC1, RS1, SH1 and SH2 in parallel (different files); SH3 once SH1 and SH2 are merged.

## EC1: Entity changes: `add`, `upd`, `del`, `mnd`

Goal: the client's world takes in the bridge's entity changes at once, so a mined, built or
rotated entity changes in the client when it changes in the game, not when its chunk is sent again.

Context: `client/crates/protocol/src/messages.rs` (`ServerMsg`, `parse_value`, `EntityRecord::parse`
(private: make it `pub(crate)`), `EntsMsg`), `client/crates/world/src/lib.rs` (`World::apply`,
`World::ents`, `Entity::from(&EntityRecord)`, the tests at the bottom). The bridge's PROTOCOL.md
(`/home/jim/repos/Unleashed-Bridge/docs/PROTOCOL.md`, lines 329-331): `add` / `upd` carry `e`, one
entity record (the same array as in `ents`); `del` carries `u`, `p`, `x`, `y` (x, y fixed point,
1/256 tile); `mnd` carries the same `u`, `p`, `x`, `y` plus `g` (1: the entity is gone, 0: still
there) and other fields the client doesn't use yet. An entity belongs to the chunk holding its
centre: `(x.div_euclid(32 * 256), y.div_euclid(32 * 256))` on the fixed-point position (that is how
the bridge sorts `ents`).

Files: `client/crates/protocol/src/messages.rs`, `client/crates/world/src/lib.rs`.

Interfaces:
```rust
// protocol/src/messages.rs
/// Which entity a `del` or `mnd` names: unit number (0 for trees, rocks, resources...), prototype id
/// and position (1/256 tile).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntityRef { pub unit: u64, pub proto: u32, pub x: i64, pub y: i64 }
// New ServerMsg variants:
    /// `add`: a new entity.
    Added(EntityRecord),
    /// `upd`: an entity changed (turned, rewired, repainted...): its whole record again.
    Updated(EntityRecord),
    /// `del`: an entity went.
    Removed(EntityRef),
    /// `mnd`: the character's hand mining finished; `gone` when the entity went with it.
    Mined { target: EntityRef, gone: bool },

// world/src/lib.rs, impl World (private helpers):
/// The chunk holding fixed-point position (x, y).
fn chunk_of(x: i64, y: i64) -> (i32, i32);
/// Removes the entity `r` names from its chunk: the one with r's unit when r.unit != 0, else the
/// one with r's proto, x and y. True if one was removed.
fn remove_entity(&mut self, r: &EntityRef) -> bool;
/// Puts the record's entity in its chunk, replacing the one it names (as remove_entity) if there.
fn put_entity(&mut self, r: &EntityRecord);
```

Steps:
1. `parse_value`: `"add"` and `"upd"`: the `e` field through `EntityRecord::parse` (error "add: no
   `e`" / "upd: no `e`" when missing or unparsable). `"del"`: `u`, `p`, `x`, `y` (u, p default 0 when
   absent; x, y required, error when missing). `"mnd"`: the same, and `gone = g == 1` (absent: false).
2. `World::apply`: `Added(r) | Updated(r) => self.put_entity(r)`, `Removed(r) => { self.remove_entity(r); }`,
   `Mined { target, gone: true } => { self.remove_entity(target); }`, `Mined { gone: false, .. } => {}`.
   Remove the new variants from nothing else; the catch-all arm for `Other` stays.
3. `put_entity`: only into a chunk the world has (`self.chunks.get_mut`): a change to a chunk the
   client doesn't hold is dropped (its snapshot will have it). Remove the same entity first, so an
   `add` repeated after a resend doesn't double it. If the entity's prototype is a lamp
   (`entity_protos[proto].kind == "lamp"`), forget its `states`, `lamp_colours`, `always_on`
   entries, as `ents` does.
4. `remove_entity` also removes the unit (when not 0) from `states`, `lamp_colours`, `always_on`,
   `speeds`, `statuses` and `modules`.
5. A `del` that names nothing the world has is not an error (the `mnd` before it took it).

Out of scope: the items flying to the character on `mnd`, ground items (`gi`), `tiles` messages,
anything in `client/crates/app`.

Acceptance (tests in `world/src/lib.rs` and `messages.rs`):
- `parse_line(r#"{"t":"del","u":7,"p":3,"x":256,"y":-128}"#)` is `Removed(EntityRef { unit: 7,
  proto: 3, x: 256, y: -128 })`; `{"t":"mnd","u":0,"p":4,"x":512,"y":512,"g":1,"l":[]}` is `Mined {
  target: EntityRef { unit: 0, proto: 4, x: 512, y: 512 }, gone: true }`; `{"t":"add","e":[9,3,256,256,4]}`
  is `Added` with unit 9, dir 4; `{"t":"upd"}` is an error.
- A world with chunk (0, 0) holding entity unit 9 (proto 3 at 256, 256, dir 0) and a tree (unit 0,
  proto 4 at 512, 512): `upd` of unit 9 with dir 4 leaves one entity of unit 9, with dir 4;
  `Mined { tree, gone: true }` removes the tree; `Mined { gone: false }` of unit 9 keeps it; `del` of
  unit 9 empties the chunk; a second `del` of it changes nothing.
- `add` at x = -1 (fixed) goes to chunk (-1, 0) when the world has it, and is dropped when it hasn't.
- `add` twice of the same unit leaves one.
- Removing unit 9 drops `states[9]` and `statuses[9]`.

## RS1: Running on the spot

Goal: the predicted character runs on the spot (running legs, its speed) while a move key is held
against something that blocks it, as the game's does; today it stands.

Context: `client/crates/world/src/walk.rs` (`WalkPredictor::at`, `input_at`, `lag`, `step`, the
tests: `W`, `wall()`, `walking_east()`), `client/crates/app/src/movers.rs` (`mover_look`: a
character runs when `Pose::speed > MOVING` (0.01), its frame from `Pose::distance`).

Files: `client/crates/world/src/walk.rs`.

Interfaces: none new. `WalkPredictor::at` changes as below.

Steps:
1. In `at`, once `pos` is known and `prev` is `Some((pt, shown))` with `t > pt`: `asking =
   self.input_at(t.floor() as i64 - self.lag() as i64).is_some() && w.speed > 0.0`.
2. When the step is a snap (`step > SNAP`), unchanged (speed 0, no distance).
3. Else, when `asking`: `k = w.speed * g.speed_modifier(pos)`; `run = k * (t - pt)`; `distance +=
   step.max(run)`; `speed = (step / (t - pt)).max(k)`. So blocked or sliding, the legs go at the
   walking speed; a fast correction still counts in full.
4. Else (not asking), as now.

Out of scope: the character drawn from `me` without prediction (spectating, `--no-glide`), other
movers.

Acceptance (tests in `walk.rs`):
- Against the wall: `push(100, [0.0, -0.25], true)`, `set_input(100, Some(0))`; `a = at(110.0)`,
  `b = at(111.0)` (W, `wall()`): `a.pos == b.pos == [0.0, -0.25]`, `b.distance - a.distance` within
  1e-9 of 0.15, `b.speed` within 1e-9 of 0.15.
- Standing: `push(100, [0.0, 0.0], false)`, no input; `at(110.0)`, `at(111.0)` on `open()`: speed 0,
  distance 0.
- Walking free (`walking_east()`, `open()`): `at(105.0)`, `at(106.0)`: the distance grows by the
  position's change (0.15 within 1/256) and `predicts_ahead_of_the_game` still passes.

## SH1: The pictures and facts for secondary highlights

Goal: the graphics database has the blue (electricity) cursor box, the inserter indication
arrow and line, and which entities use electricity and how far each pole's power reaches.

Context: `client/crates/assets/src/cursor.rs` (`CursorBox::from_dump` reads
`utility-sprites.default.cursor_box.regular`), `client/crates/assets/src/lib.rs` (`GraphicsDb`,
`from_dump`: `db.cursor_box = ...`), `client/crates/assets/src/graphics.rs` (`single_layer`,
`Layer`). The dump (`~/.cache/factorio-unleashed/dumps/*/data-raw-dump.json`) is
`{type: {name: prototype}}`. `cursor_box.electricity` has the same shape as `regular` (a whole-box
entry and corners). `utility-sprites.default.indication_arrow` and `indication_line` are single
sprites (`{"filename": "__core__/graphics/arrows/indication-arrow.png", "width": 64, "height": 64,
"scale": 0.5, ...}`). An electric pole prototype has `supply_area_distance` (small pole 2.5); an
entity powered by electricity has `energy_source.type == "electric"` (a burner inserter's is
"burner").

Files: `client/crates/assets/src/cursor.rs`, `client/crates/assets/src/power.rs` (new),
`client/crates/assets/src/lib.rs`.

Interfaces:
```rust
// cursor.rs
impl CursorBox {
    /// From `utility-sprites.default.cursor_box.<kind>` ("regular", "electricity", ...). None when
    /// absent or with no corners.
    pub fn from_dump_kind(dump: &Value, kind: &str) -> Option<Self>;
    /// `from_dump_kind(dump, "regular")` (kept).
    pub fn from_dump(dump: &Value) -> Option<Self>;
}
/// `utility-sprites.default.<name>` through `single_layer`.
pub fn utility_layer(dump: &Value, name: &str) -> Option<Layer>;

// power.rs
#[derive(Debug, Clone, Default)]
pub struct PowerDb {
    /// Electric poles by prototype name: how far their power reaches from their centre (tiles,
    /// `supply_area_distance`, > 0 only).
    pub supply: HashMap<String, f64>,
    /// Prototype names whose `energy_source.type` is "electric".
    pub electric: HashSet<String>,
}
impl PowerDb { pub fn from_dump(dump: &Value) -> Self; }

// lib.rs, GraphicsDb: new fields, filled in from_dump next to cursor_box:
    pub cursor_power: Option<cursor::CursorBox>,   // "electricity"
    pub indication_arrow: Option<Layer>,
    pub indication_line: Option<Layer>,
    pub power: power::PowerDb,
```

Steps:
1. Move `from_dump`'s body to `from_dump_kind` with the kind as the key; `from_dump` calls it.
2. `PowerDb::from_dump`: for every type object and every prototype in it: a numeric
   `supply_area_distance` > 0 goes in `supply`; `energy_source.type == "electric"` puts the name in
   `electric`. A dump that isn't an object gives the default.
3. `pub mod power;` in lib.rs and fill the four fields in `GraphicsDb::from_dump`.

Out of scope: drawing (SH3), anything in `client/crates/app`.

Acceptance (unit tests):
- `from_dump_kind` of a JSON with `regular` and `electricity` lists (copy the test's existing
  `regular` entries for both, the electricity ones with `x` changed): each kind reads its own;
  `from_dump_kind(.., "copy")` is None.
- `utility_layer(&json!({"utility-sprites": {"default": {"indication_arrow": {"filename":
  "__core__/graphics/arrows/indication-arrow.png", "width": 64, "height": 64, "scale": 0.5}}}}),
  "indication_arrow")` is Some with `size_tiles() == [1.0, 1.0]`; an absent name is None.
- `PowerDb::from_dump` of `{"electric-pole": {"small-electric-pole": {"supply_area_distance": 2.5}},
  "inserter": {"inserter": {"energy_source": {"type": "electric"}}, "burner-inserter":
  {"energy_source": {"type": "burner"}}}}`: supply has the pole at 2.5, electric is exactly
  {"inserter"}.

## SH2: Which entities the hovered one highlights

Goal: a pure function says what to highlight round the hovered entity: an inserter's pickup and
drop targets, the inserters that take from or put into it, and the poles that power it.

Context: `client/crates/app/src/pick.rs` (`pick`, `Picked`, `turn_box`), `client/crates/app/src/
game.rs` (`arm_spec`: how an inserter's north-facing pickup and drop points are turned by
`crate::belts::dir4(e.dir)` and offset by its position), `client/crates/world/src/lib.rs`
(`World::chunks`, `entity_protos`, `Entity`, `CHUNK_SIZE`), `unleashed_protocol::FIXED_ONE`.

The rules (the game's look as the user described it; plausible, not exact):
- **Hovered inserter:** the entity at its pickup point and the one at its drop point (each by
  `pick::pick` at that point, skipping the inserter itself and resources) get a white box; the
  inserter's own arrows are drawn.
- **Any hovered entity (an inserter too):** each inserter (not the hovered one) whose pickup or drop
  point lies in the hovered entity's selection box (edges included) gets a white box and its arrows.
- **Hovered entity using electricity (and not a pole itself):** each electric pole whose supply
  square `[px - s, py - s, px + s, py + s]` overlaps the hovered selection box (with area; touching
  edges don't count) gets a blue box.
- Inserters and poles are looked for in the chunk holding the hovered entity's centre and the eight
  round it. Each entity is boxed once (white wins over blue if both apply).

Files: `client/crates/app/src/highlight.rs` (new), `client/crates/app/src/main.rs` (`mod highlight;`),
`client/crates/app/src/game.rs` (only: `arm_spec`'s `turned` closure uses `highlight::turn_quarter`).

Interfaces:
```rust
// highlight.rs
/// What the highlights need from the prototypes (SH3 implements it for GraphicsDb).
pub trait Facts {
    /// An inserter's north-facing pickup and drop points (tiles from its position); None if not one.
    fn arm(&self, name: &str) -> Option<([f32; 2], [f32; 2])>;
    /// A pole's supply distance (tiles); None if not a pole.
    fn supply(&self, name: &str) -> Option<f64>;
    /// Whether the prototype runs on electricity.
    fn electric(&self, name: &str) -> bool;
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    /// A box round a selection box `[x1, y1, x2, y2]`: white (false) or blue, for power (true).
    Box { sel: [f64; 4], power: bool },
    /// An inserter's arrows: from its pickup point to its drop point (tiles).
    Arrows { pickup: [f64; 2], drop: [f64; 2] },
}
/// `v` turned a quarter clockwise `dir4` times (0 north .. 3 west), as `arm_spec` turns.
pub fn turn_quarter(v: [f64; 2], dir4: u8) -> [f64; 2];
/// The marks round `hovered`: boxes first (in the order found), then arrows.
pub fn secondary(world: &World, hovered: &Picked, facts: &impl Facts) -> Vec<Mark>;
```

Steps:
1. `turn_quarter`: `0 => (x, y)`, `1 => (-y, x)`, `2 => (-x, -y)`, `_ => (y, -x)`. `arm_spec`'s
   closure becomes `let t = turn_quarter([x as f64, y as f64], dir4); [pos[0] + t[0], pos[1] + t[1]]`.
2. Find the hovered entity in the world: in the chunk holding `hovered.target` (x, y fixed point),
   the entity with its unit (unit != 0) or its proto, x and y. Not found: no marks. Its name is
   `world.entity_protos[proto].name`.
3. An inserter's points: `facts.arm(name)`, each turned by `belts::dir4(e.dir)` and offset by its
   position in tiles.
4. A neighbour's selection box: `turn_box(proto.selection, e.dir)` offset by its position, as `pick`
   does.
5. Apply the rules above. Use a `Vec<(u64 unit, i64 x, i64 y)>` of boxed entities to box each once;
   a blue box is skipped for one already boxed white, and white boxes are found before blue ones.

Out of scope: drawing (SH3), hovering movers, the pole's own supply area when a pole is hovered.

Acceptance (tests in `highlight.rs`, with a test `Facts` and a one-chunk world built as `pick.rs`'s
tests build theirs; protos: 10 `wooden-chest` container [-0.5,-0.5,0.5,0.5], 20 `inserter` inserter
[-0.5,-0.5,0.5,0.5] (arm pickup [0,-1], drop [0,1.2], electric), 30 `small-electric-pole`
electric-pole [-0.5,-0.5,0.5,0.5] (supply 2.5), 40 `iron-ore` resource [-0.5,-0.5,0.5,0.5]):
- `turn_quarter([0.0, -1.0], 1) == [1.0, 0.0]`, `turn_quarter([0.0, -1.0], 2) == [0.0, 1.0]`.
- Chest A at (0.5, 0.5), inserter I (unit 2, dir 0) at (0.5, 1.5), chest B at (0.5, 2.5), pole P at
  (2.5, 1.5) (its square [0, -1, 5, 4] overlaps I's box [0, 1, 1, 2]), ore at (0.5, 5.5). Hovered I: `[Box A white, Box B white, Box P blue, Arrows { pickup:
  [0.5, 0.5], drop: [0.5, 2.7] }]` (I's own box isn't marked; B is found by its drop at y 2.7). Hovered
  A: `[Box I white, Arrows of I]` (no blue: a chest isn't electric). Hovered P: no marks.
- With P moved to (5.5, 1.5) (its square [3, -1, 8, 4] misses I's box [0, 1, 1, 2]): hovered I has no
  blue box.
- With B taken away and the ore at (0.5, 2.5): hovered I boxes only A (resources are skipped).

## SH3: Drawing the secondary highlights

Goal: the client draws SH2's marks round the hovered entity: white and blue cursor boxes, and each
inserter's indication line and arrow.

Context: SH1 (the database's `cursor_power`, `indication_arrow`, `indication_line`, `power`) and SH2
(`highlight::secondary`, `Facts`, `Mark`). `client/crates/app/src/graphics.rs`
(`place_cursor_box`, `push_layer`), `client/crates/app/src/game.rs` (`scene`: where
`place_cursor_box(h.sel, ..)` is called for `self.hovered`).

Files: `client/crates/app/src/graphics.rs`, `client/crates/app/src/game.rs`,
`client/crates/app/src/highlight.rs` (only the `Facts` impl).

Interfaces:
```rust
// graphics.rs
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BoxKind { Regular, Power }
impl Graphics {
    /// As place_cursor_box with the picture of `kind` (Power: `cursor_power`) and sort sub-index
    /// base `sub` (the corners take `sub..sub + 4`).
    pub fn place_cursor_box_kind(&mut self, kind: BoxKind, b: [f64; 4], sub: u16, out: &mut Vec<(SortKey, SpriteInstance)>);
    /// An inserter's indication: `indication_line` at `pickup` and `indication_arrow` at `drop`, both
    /// turned by the angle from pickup to drop (`atan2(dx, -dy)`, radians clockwise from north).
    pub fn place_indication(&mut self, pickup: [f64; 2], drop: [f64; 2], sub: u16, out: &mut Vec<(SortKey, SpriteInstance)>);
}
// highlight.rs
impl Facts for unleashed_assets::GraphicsDb { ... }
```

Steps:
1. `place_cursor_box(b, out)` becomes `place_cursor_box_kind(BoxKind::Regular, b, 0, out)`; the
   sort key's last field is `sub + i`.
2. `place_indication`: each picture at its point plus its own `shift`, size `size_tiles()`, tint
   its `tint`, sort key `(2, RenderLayer::AirObject, i64::MAX, i64::MAX, sub)` (line) and `sub + 1`
   (arrow). Missing pictures are skipped.
3. `Facts for GraphicsDb`: `arm` from `entities[name].inserter` (`pickup`, `drop`); `supply` from
   `power.supply`; `electric` from `power.electric`.
4. `scene`: when `self.hovered` is Some and the database is loaded, `highlight::secondary(&self.world,
   &h, db)`; boxes placed with sub `10 + 4 * i`, arrows with `200 + 2 * i`, before the hovered
   entity's own box (sub 0). Work them out before `g` is borrowed mutably (collect the marks into a
   Vec first).

Out of scope: the rules (SH2), other cursor box kinds.

Acceptance: `cargo test --workspace`, clippy and fmt clean; a unit test in `graphics.rs` or
`highlight.rs` for the indication angle: from [0,0] to [0,1] (south) the rotation is PI, to [1,0]
(east) PI/2. The look is checked in look.py's `play-hands` afterwards.
