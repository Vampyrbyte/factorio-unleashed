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

# Wave 3: building

Waves 1 and 2 and the play-test fixes are merged into `phase3` (= `main`, 4d0314b).

**Decided (with the user, 2026-12-06):**
- **The hand:** a quickbar key picks that slot's item (the bridge's `qb`: the active page's ten
  slots); the same key again, or an empty slot, empties the hand. Clear-cursor (Q) empties it;
  pipette (also Q, when the hand is empty) takes the hovered entity's item. Rotate turns the hand's
  entity instead of the hovered one while the hand holds an item; flip-horizontal / flip-vertical
  flip it (the build's `m`), for entities that can be flipped.
- **The preview:** the hand's entity is drawn at the cursor, snapped as the bridge snaps it, over
  everything. **The client checks whether it can go there** from the dump's collision boxes and
  masks and what the bridge sent (entities, tiles, the character, the reach from `cinfo`), as the
  walking prediction does: blocked -> the game's `not_buildable` tint, out of reach ->
  `buildable_too_far`, else `building_no_tint`. A ghost build (Shift, or none of the item left)
  -> the ghost tint, no reach.
- **Build:** the build key sends `build` at once (whatever the preview says, so a refusal comes
  back as the bridge's `msg`); held, it builds again at each spot the cursor reaches whose footprint
  doesn't overlap the last one built, while the preview says it can go there (plain drag: no smart
  belts, no underground jumps). Shift: a ghost; Ctrl+Shift: super-forced ghost.
- **Ghosts:** the bridge's entity ghosts (`extra.gh`) are drawn as the entity they stand for, in the
  game's shaderless ghost tint, no shadows; an entity added on a ghost's spot drops the ghost (the
  bridge says the client must).
- **Known limits (later):** rails and rolling stock aren't built from the hand (rail planner);
  the preview of an underground belt always shows an entrance; a flipped entity's preview isn't
  drawn mirrored; planet conditions and cliffs aren't checked (the bridge refuses with a `msg`).

**Order:**
- **3a, in parallel** (different files): BD0 (keybinds), BD1 (protocol and world), BD2 (build data
  from the dump), BD3 (tinted placement in the graphics).
- **3b, in parallel**, after 3a is merged: BD4 (the hand), BD5 (the placement check, picking ghosts).
  Both add a `mod` line to `app/src/main.rs`: the planner merges that.
- **3c:** BD6 (game.rs). **3d:** BD7 (input: control.rs, main.rs).
- Then (planner) a look.py play case `play-build`, the tester, the user's look.py.

## BD0: The building controls

Goal: the keybinds know the controls for building: build, build-ghost, super-forced-build,
clear-cursor, pipette, flip-horizontal, flip-vertical and quick-bar-button-1 to 10.

Context: `client/crates/app/src/keybinds.rs` (`Control`, `Control::ALL`, `name`, `DEFAULTS`,
`Keybinds::parse`, `summary`, the tests).

Files: `client/crates/app/src/keybinds.rs`.

Interfaces:
```rust
pub enum Control {
    // ... the eleven there now, then:
    Build,
    BuildGhost,
    SuperForcedBuild,
    ClearCursor,
    Pipette,
    FlipHorizontal,
    FlipVertical,
    /// quick-bar-button-1 to 10: the number (1-10).
    QuickBar(u8),
}
impl Control {
    pub const ALL: [Control; 28]; // the eleven, the seven above in that order, QuickBar(1)..=QuickBar(10)
}
```

Steps:
1. Names: "build", "build-ghost", "super-forced-build", "clear-cursor", "pipette",
   "flip-horizontal", "flip-vertical", and "quick-bar-button-1" ... "quick-bar-button-10" (a
   `const QUICK_BAR_NAMES: [&str; 10]` indexed by n - 1; `name` returns `&'static str` as now).
2. `DEFAULTS` grows to 28, same order as `ALL` (Factorio 2.1's, as its config.ini writes them):
   build `mouse-button-1`; build-ghost `SHIFT + mouse-button-1`; super-forced-build
   `CONTROL + SHIFT + mouse-button-1`; clear-cursor `Q`; pipette `Q`; flip-horizontal `H`;
   flip-vertical `V`; quick-bar-button-1 to 9 `1` to `9`, quick-bar-button-10 `0`. No alternatives.
3. Nothing else changes: `parse` already looks controls up through `ALL` and `name`.

Out of scope: acting on the controls (BD7).

Acceptance (tests in `keybinds.rs`; update any test that counts the controls):
- `parse("")`: `bindings(Control::BuildGhost)` is one binding, shift, `Input::Mouse(Left)`;
  `bindings(Control::QuickBar(10))` is `Key(Digit0)`; `bindings(Control::QuickBar(3))` is `Key(Digit3)`.
- `parse("[controls]\nquick-bar-button-2=F2\n; pipette=Q\npipette=\n")`: QuickBar(2) is `Key(F2)`,
  Pipette has no bindings, ClearCursor is `Key(KeyQ)` (from the built-in default).
- `pressed(Control::Build, Mouse(Left), Mods::default())` is true and with shift false;
  `pressed(Control::BuildGhost, Mouse(Left), shift)` is true.
- Every `Control::ALL` entry has a distinct `name`, and `DEFAULTS[i].0 == ALL[i].name()` for each i.

## BD1: The protocol and world for building

Goal: the client can send `build`, reads the quickbar (`qb`), the main inventory (`slots`) and the
build distance (`cinfo.build`), and knows entity ghosts (`extra.gh`), dropping a ghost when its
entity is added on its spot.

Context: `client/crates/protocol/src/lib.rs` (`Command`, `command_json`, the match that routes
commands to `command_json` near line 282, the tests near 470), `client/crates/protocol/src/messages.rs`
(`ServerMsg`, `parse_value`, `CharInfo`, `array`), `client/crates/world/src/lib.rs` (`World`,
`World::apply`, `put_entity`, `Entity`, `impl From<&EntityRecord> for Entity`, the tests).
The bridge's `/home/jim/repos/Unleashed-Bridge/docs/PROTOCOL.md`: `build` (line 180), `qb` (338),
`slots` (337), `cinfo` (349), `gh` (450), "Blueprints, ghosts and planners" (670).

Files: `client/crates/protocol/src/lib.rs`, `client/crates/protocol/src/messages.rs`,
`client/crates/world/src/lib.rs`.

Interfaces:
```rust
// protocol/src/lib.rs, Command:
    /// Build one `item` at `x`, `y` (1/256 tile; the bridge snaps it) facing `dir` (16-way).
    /// `ghost`: an entity ghost instead; `super_forced`: a super-forced ghost; `mirror`: flipped;
    /// `slot`: the main inventory slot (1-based) the hand takes it from.
    Build { item: String, x: i64, y: i64, dir: u8, ghost: bool, super_forced: bool, mirror: bool, slot: Option<u32> },

// protocol/src/messages.rs
// ServerMsg:
    /// `qb`: the quickbar: the active page (1-10) and its 100 slots' item names ("" empty).
    Quickbar { page: u32, items: Vec<String> },
    /// `slots`: the main inventory's slots in order (None empty), when the message has `main`.
    Slots { main: Option<Vec<Option<(String, u32)>>> },
// CharInfo gains:
    /// Build distance, tenths of a tile.
    #[serde(default)]
    pub build: i64,

// world/src/lib.rs
// World gains:
    /// The quickbar's 100 slots (`qb`), "" for empty; empty until the bridge sends it.
    pub quickbar: Vec<String>,
    /// The quickbar's active page, 1-10 (1 until the bridge says).
    pub quickbar_page: u32,
    /// The main inventory's slots (`slots`), None for an empty one.
    pub main_slots: Vec<Option<(String, u32)>>,
// Entity gains:
    /// An entity ghost: the prototype id of the entity it stands for (`extra.gh`).
    pub ghost: Option<u32>,
impl World {
    /// How far from the character (its centre to the entity's centre, tiles) a build may go, as the
    /// bridge checks it: `cinfo.build` / 10 (10 when no `cinfo` yet, or 0) plus `REACH_SLACK`.
    pub fn build_reach(&self) -> f64;
}
/// The bridge's allowance on the build distance (it measures to the entity's centre).
pub const REACH_SLACK: f64 = 1.5;
```

Steps:
1. `command_json(Build)`: `{"t": "build", "item": item, "x": x, "y": y, "d": dir}`, plus `"ghost": 1`
   when ghost, `"sf": 1` when super_forced, `"m": 1` when mirror, `"hs": slot` when Some. Leave the
   others out. Route `Command::Build { .. }` with the other play commands to `command_json`.
2. `"qb"`: `page` = `p` as u32 (absent: 1); `items` = `l`'s entries, strings as given, anything
   else "".
3. `"slots"`: `l.main` when it's an array: each entry `[name, count, ...]` -> `Some((name, count))`
   (count as u32), anything else (0, a malformed entry) -> None. `l` without `main` (or `l` not an
   object): `main: None`.
4. `World::apply`: `Quickbar` sets `quickbar` and `quickbar_page`; `Slots { main: Some(m) }` sets
   `main_slots`; `Slots { main: None }` does nothing. Default `quickbar_page` 1.
5. `Entity::from`: `ghost = extra.gh` as u32 when it's an integer.
6. `put_entity`: when the record isn't a ghost (no `gh`), after putting it, remove from the same
   chunk every entity with `ghost == Some(r.proto)` and the record's exact `x`, `y`.

Out of scope: anything in `client/crates/app`, `iprotos`' third value (the dump has `place_result`).

Acceptance (tests):
- `command_json(&Build { item: "transport-belt", x: 384, y: -128, dir: 4, ghost: false,
  super_forced: false, mirror: false, slot: Some(3) })` == `[{"t":"build","item":"transport-belt",
  "x":384,"y":-128,"d":4,"hs":3}]`; with ghost, super_forced and mirror true and slot None it has
  `"ghost":1,"sf":1,"m":1` and no `hs`.
- `parse_line(r#"{"t":"qb","p":2,"sel":0,"held":"","l":["iron-chest","",5]}"#)` is `Quickbar { page: 2,
  items: ["iron-chest", "", ""] }`; without `p`, page 1.
- `{"t":"slots","l":{"main":[["iron-plate",50],0,["copper-cable",7,"rare"]],"guns":[0]}}` is
  `Slots { main: Some([Some(("iron-plate",50)), None, Some(("copper-cable",7))]) }`;
  `{"t":"slots","l":{}}` is `Slots { main: None }`.
- `cinfo` with `"build":100` gives `build: 100`; a world with it has `build_reach()` 11.5; a world
  without `cinfo` 11.5 too; with `"build":60`, 7.5.
- A world with chunk (0, 0) holding a ghost (unit 5, proto 9 (entity-ghost), x 384, y 384, extra
  `{"gh": 3}`): its `Entity::ghost` is `Some(3)`; `Added` of proto 3 at 384, 384 leaves only the new
  entity; `Added` of proto 3 at 640, 384 keeps the ghost; `Added` of proto 4 at 384, 384 keeps it.
- `Quickbar` and `Slots` messages fill `quickbar`, `quickbar_page`, `main_slots`; `Slots { main:
  None }` keeps the old `main_slots`.

## BD2: What building needs from the dump

Goal: `assets::building::BuildDb` gives each entity prototype's footprint, grid, rotation step,
fast-replace group, collision box and mask, tile rules and whether it flips; each item's entity;
each entity's items; the tiles' collision layers; and the game's preview and ghost tints.

Context: `client/crates/assets/src/collision.rs` (`layers`, `entity_mask`, `box_of`, `BoxTiles`,
`CollisionDb::turned`, how `from_dump` walks the dump: top-level keys are prototype types, each a map
of name -> prototype), `client/crates/assets/src/lib.rs` (`GraphicsDb`, `GraphicsDb::from_dump`:
add the field as `collision` is added), `client/crates/assets/src/items.rs` (items are prototypes
of any type with a `stack_size`). The dump is `~/factorio/script-output/data-raw-dump.json` (read
it with python to see shapes; don't commit it). Examples from it:
- `assembling-machine-1`: `collision_box [[-1.2,-1.2],[1.2,1.2]]`, `fast_replaceable_group
  "assembling-machine"`, `fluid_boxes` none (assembler 2 has them), no `collision_mask` (its type's
  default from `utility-constants.default.default_collision_masks`).
- `offshore-pump`: `tile_width 1`, `tile_height 1`, `flags [..., "filter-directions"]`,
  `collision_mask {"layers": {"object": true, "train": true, ...}}`, `tile_buildability_rules [{"area":
  [[-0.4,-0.4],[0.4,0.4]], "required_tiles": {"layers": {"ground_tile": true}}, "colliding_tiles":
  {"layers": {"water_tile": true}}, "remove_on_collision": true}, {"area": [[-1,-2],[1,-1]],
  "required_tiles": {"layers": {"water_tile": true}}, "colliding_tiles": {"layers": {}}}]`.
- `straight-rail`: `flags [..., "building-direction-8-way"]`, `placeable_by {"item": "rail", "count": 1}`.
- `utility-constants.default.build_preview_tints.entity`: `buildable [0.4,1,0.4,1]`, `not_buildable
  [1,0.4,0.4,1]`, `buildable_too_far [0.6,0.6,0.3,0.1]`; `building_no_tint [1,1,1,1]`;
  `ghost_shaderless_tint.ghost_tint [15,133,255,112]` (0-255).
- tiles: `water` `collision_mask {"layers": {"water_tile": true, "resource": true, "item": true,
  "player": true, "doodad": true, "floor": true}}`, `grass-1` `{"layers": {"ground_tile": true}}`.

Files: `client/crates/assets/src/building.rs` (new), `client/crates/assets/src/lib.rs` (`pub mod
building;`, `pub building: building::BuildDb` on `GraphicsDb`, filled in `from_dump`),
`client/crates/assets/src/collision.rs` (make `layers` and `box_of` `pub(crate)`; add `mask_value`).

Interfaces:
```rust
// collision.rs
/// A prototype's collision mask object: its own `collision_mask`, else its type's default from
/// `utility-constants`. `entity_mask` becomes `mask_value(...).map(layers).unwrap_or_default()`.
pub(crate) fn mask_value<'a>(dump: &'a Value, type_name: &str, proto: &'a Value) -> Option<&'a Value>;

// building.rs
use std::collections::{HashMap, HashSet};
use crate::collision::BoxTiles;

#[derive(Debug, Clone, PartialEq)]
pub struct TileRule {
    /// North-facing, relative to the entity's position.
    pub area: BoxTiles,
    /// The tile must have one of these layers (none: no need).
    pub required: HashSet<String>,
    /// The tile must have none of these layers.
    pub colliding: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BuildProto {
    /// Its type (`assembling-machine`...).
    pub kind: String,
    /// Tiles wide and high, facing north.
    pub size: [u32; 2],
    /// `build_grid_size` (2 for rails), else 1.
    pub grid: u32,
    /// How far one rotate turns it, in 16-way steps: 0 with `not-rotatable`, 1 with
    /// `building-direction-16-way`, 2 with `building-direction-8-way`, else 4.
    pub rotation: u8,
    pub fast_replace: Option<String>,
    /// North-facing.
    pub collision_box: BoxTiles,
    pub layers: HashSet<String>,
    /// The mask's `colliding_with_tiles_only`.
    pub tiles_only: bool,
    /// The mask's `not_colliding_with_itself`.
    pub not_self: bool,
    pub tile_rules: Vec<TileRule>,
    /// It has fluid boxes (`fluid_box`, `fluid_boxes`, `input_fluid_box` or `output_fluid_box`):
    /// flipping changes it.
    pub flippable: bool,
}

/// RGBA 0-1, straight alpha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreviewTints {
    pub buildable: [f32; 4],
    pub not_buildable: [f32; 4],
    pub too_far: [f32; 4],
    pub ghost: [f32; 4],
}

#[derive(Debug, Clone, Default)]
pub struct BuildDb {
    /// Every entity prototype with a `collision_box`, by name.
    pub entities: HashMap<String, BuildProto>,
    /// Item -> the entity it builds (`place_result`), for items the hand can build with.
    pub places: HashMap<String, String>,
    /// Entity -> the items that build it: its `placeable_by` items first (in their order), then the
    /// other items whose `place_result` is it, by name; no repeats.
    pub placed_by: HashMap<String, Vec<String>>,
    /// Tiles' collision layers, by name (empty for a tile without a mask).
    pub tile_layers: HashMap<String, HashSet<String>>,
    pub tints: PreviewTints,
}

/// One coordinate snapped as the bridge snaps a build (building.lua `snap`): grid 2 ->
/// `floor(v / 2) * 2 + 1`; an odd size -> `floor(v) + 0.5`; an even size -> `floor(v + 0.5)`.
pub fn snap(v: f64, size: u32, grid: u32) -> f64;

impl BuildProto {
    /// `size`, swapped when `dir` is exactly east (4) or west (12), as the bridge does.
    pub fn turned_size(&self, dir: u8) -> [u32; 2];
    /// Where the bridge puts it for a cursor at `p` (tiles) facing `dir`: each axis through `snap`
    /// with `turned_size` and `grid`.
    pub fn snapped(&self, p: [f64; 2], dir: u8) -> [f64; 2];
}

impl BuildDb {
    pub fn from_dump(dump: &Value) -> Self;
    /// The entity `item` builds and its data; None for items that build nothing, or whose entity
    /// isn't in `entities`.
    pub fn item_entity(&self, item: &str) -> Option<(&str, &BuildProto)>;
}

impl Default for PreviewTints // the values above: [1,1,1,1], [1,0.4,0.4,1], [0.6,0.6,0.3,0.1], [15/255,133/255,1,112/255]
```

Steps:
1. Entities: every prototype (any type) with a `collision_box` that `box_of` reads. `size`:
   `tile_width` / `tile_height` when given, else `max(1, ceil(x2 - x1 - 1e-6))` and the same for y.
   `grid`: `build_grid_size` as u32, else 1. `rotation` from `flags` as in the doc comment
   (`not-rotatable` wins). `fast_replace`: a non-empty `fast_replaceable_group`. Mask: `mask_value`
   with the type name; `layers` from it; `tiles_only` / `not_self` its booleans (absent: false).
   `tile_rules`: each `tile_buildability_rules` entry with a readable `area`; `required` /
   `colliding` through `layers` (absent: empty).
2. Items: every prototype with a `stack_size` and a non-empty string `place_result`, except
   prototypes of type `rail-planner` and items whose entity is of type `locomotive`, `cargo-wagon`,
   `fluid-wagon`, `artillery-wagon` or `infinity-cargo-wagon` (the bridge builds those its own way:
   out of scope). Iterate types and names in sorted order so the result is the same every run.
3. `placed_by`: for each entity with `placeable_by` (an object with `item`, or a list of them),
   those items first (only items `places` has); then every item in `places` that names it, sorted
   by name, skipping repeats. Entities with no item are left out.
4. Tiles: every prototype of the `tile` type: `layers(collision_mask)` (no mask: empty).
5. Tints from `utility-constants.default`: `buildable` = `building_no_tint`, `not_buildable` =
   `build_preview_tints.entity.not_buildable`, `too_far` = `build_preview_tints.entity.buildable_too_far`,
   `ghost` = `ghost_shaderless_tint.ghost_tint`. A colour is an array of 3 or 4 numbers or an
   object `{r, g, b, a?}`; alpha defaults to 1 (255 when the others are 0-255); when any component
   is over 1, divide all four by 255. A missing or unreadable one keeps its default.

Out of scope: anything in `client/crates/app`; rail planners; tiles placed from items (`place_as_tile`).

Acceptance (tests in `building.rs`, on small `json!` dumps built from the examples above):
- `snap(3.2, 1, 1)` 3.5; `snap(-0.2, 1, 1)` -0.5; `snap(3.6, 2, 1)` 4.0; `snap(3.4, 2, 1)` 3.0;
  `snap(3.2, 3, 1)` 3.5; `snap(2.5, 1, 2)` 3.0; `snap(-0.5, 2, 2)` -1.0.
- `assembling-machine-1` with the type default mask `{"layers": {"object": true, "item": true}}`:
  size [3, 3], grid 1, rotation 4, fast_replace "assembling-machine", layers {object, item},
  flippable false; `snapped([10.2, -3.9], 0)` == [10.5, -3.5].
- An entity with `collision_box [[-1.4,-0.9],[1.4,0.9]]` (size [3, 2]): `turned_size(4)` [2, 3],
  `turned_size(8)` [3, 2], `snapped([0.3, 0.3], 0)` == [0.5, 0.0], `snapped([0.3, 0.3], 4)` == [0.0, 0.5].
- The offshore pump: size [1, 1] (tile_width wins over its box), two tile rules, the first's
  required {ground_tile} and colliding {water_tile}, the second's colliding empty.
- flags `["not-rotatable", "building-direction-8-way"]` -> rotation 0; `["building-direction-8-way"]` -> 2.
- An entity with `fluid_boxes: []` is flippable.
- Items: `transport-belt` (place_result "transport-belt"), `fast-belt-item` (place_result
  "transport-belt"), `rail` of type `rail-planner` (place_result "straight-rail"), `locomotive`
  (place_result "locomotive", whose entity is of type `locomotive`): `places` has the first two
  only; `placed_by["transport-belt"]` == ["fast-belt-item", "transport-belt"]; with
  `"placeable_by": {"item": "transport-belt", "count": 1}` on the belt entity it is
  ["transport-belt", "fast-belt-item"]. `item_entity("transport-belt")` is Some(("transport-belt", _)),
  `item_entity("iron-plate")` None.
- Tints from the example constants: buildable [1,1,1,1], not_buildable [1,0.4,0.4,1], too_far
  [0.6,0.6,0.3,0.1], ghost [15/255,133/255,1,112/255] (to 1e-6); from `{}`: the defaults.
- `tile_layers["water"]` has 6 layers incl. "water_tile"; `tile_layers["grass-1"]` == {ground_tile}.

## BD3: Tinted entities: ghosts and the build preview

Goal: `Graphics::place` can draw an entity tinted and on a chosen render layer, without its
shadow, lights or glow: what ghosts and the build preview need.

Context: `client/crates/app/src/graphics.rs` (`Placed`, `Graphics::place` (line ~535): every
sprite it pushes goes into `out` as `(SortKey, SpriteInstance)`; `SortKey = (pass, RenderLayer,
y, x, sub)`), `client/crates/render/src/sprite_pass.rs` (`SpriteInstance::tint` multiplies the
texel, straight alpha; flags `SPRITE_SHADOW`, `SPRITE_LIGHT`, `SPRITE_ADDITIVE`),
`client/crates/app/src/game.rs` (the full `Placed { .. }` literals: `grep -n 'Placed {'`; those
built with `..placed` need nothing).

Files: `client/crates/app/src/graphics.rs`, `client/crates/app/src/game.rs` (only the new fields in
its `Placed` literals).

Interfaces:
```rust
// Placed gains:
    /// Some: a ghost or build preview: shadows, lights and additive glow are left out and each
    /// sprite's tint is multiplied by this.
    pub tint: Option<[f32; 4]>,
    /// Some: every sprite goes on this render layer instead of its own.
    pub layer: Option<RenderLayer>,

/// Turns the sprites `out[start..]` into a tinted entity's: drops those whose flags have
/// SPRITE_SHADOW, SPRITE_LIGHT or SPRITE_ADDITIVE; multiplies each other's tint by `tint`
/// (component-wise); with `layer`, sets their key's render layer to it.
pub fn tint_placed(out: &mut Vec<(SortKey, SpriteInstance)>, start: usize, tint: [f32; 4], layer: Option<RenderLayer>);
```

Steps:
1. Add the two fields; every full `Placed { .. }` literal in game.rs and graphics.rs (tests too)
   gets `tint: None, layer: None`.
2. `place`: rename the present body into a private `place_inner(&mut self, e, out) -> bool`. The
   new `place` notes `let start = out.len();`, calls `place_inner`, then: when `e.tint` is Some,
   `tint_placed(out, start, tint, e.layer)`; when only `e.layer` is Some, sets the render layer of
   each key in `out[start..]` (nothing dropped, tints kept). It returns what `place_inner` returned.
3. `tint_placed` keeps the order of the sprites it keeps (use `retain`-like filtering on the tail).

Out of scope: what is drawn tinted, and when (BD6).

Acceptance (tests in `graphics.rs`, on hand-made `(SortKey, SpriteInstance)` lists; build
`SpriteInstance` with `bytemuck::Zeroable::zeroed()` or its fields):
- `out` = [A (before start), B shadow, C plain tint [1,1,1,1], D light, E additive, F plain tint
  [0.5,1,1,1]], start 1, tint [1, 0.4, 0.4, 0.5], layer Some(AirObject): `out` is [A, C, F]; A
  untouched; C's tint [1, 0.4, 0.4, 0.5]; F's [0.5, 0.4, 0.4, 0.5]; C's and F's key layer AirObject.
- With layer None the kept sprites keep their own layers.
- `cargo test --workspace` passes with the new fields (the existing scene tests still compile).

## BD4: The hand

Goal: `hand.rs` holds what the hand holds (item, direction, flip) and the rules for choosing,
turning and flipping it, and when a held build key builds again.

Context: after 3a: `assets::building` (`BuildDb`, `BuildProto::rotation`, `flippable`,
`placed_by`, `item_entity`), `world::World::{quickbar, quickbar_page, main_slots}`.

Files: `client/crates/app/src/hand.rs` (new), `client/crates/app/src/main.rs` (`mod hand;` only).

Interfaces:
```rust
use unleashed_assets::building::{BuildDb, BuildProto};

/// A main inventory slot as the world keeps it.
pub type Slot = Option<(String, u32)>;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hand {
    pub item: Option<String>,
    /// The way the hand's entity faces, 16-way.
    pub dir: u8,
    /// Flipped (the build's `m`).
    pub mirror: bool,
}

impl Hand {
    /// Quickbar key `key` (1-10) on page `page` (1-10) of `bar` (100 names): the slot's item, or an
    /// empty hand when the slot is empty, missing or holds the item already in the hand. A new item
    /// starts unflipped; the direction is kept.
    pub fn quickbar(&mut self, key: u8, page: u32, bar: &[String]);
    /// Pipette: the first of `db.placed_by[entity]` the slots hold any of, else its first; facing
    /// `dir`, unflipped. Nothing changes when no item builds it.
    pub fn pipette(&mut self, entity: &str, dir: u8, db: &BuildDb, slots: &[Slot]);
    pub fn clear(&mut self);
    /// Rotate (or reverse) with an item in the hand: turns `dir` by its entity's `rotation` step
    /// (not at all for 0 or an item that builds nothing). True when the hand holds an item (the key
    /// is the hand's), false when empty (the caller rotates the hovered entity).
    pub fn rotate(&mut self, reverse: bool, db: &BuildDb) -> bool;
    /// Flip-horizontal / flip-vertical, only for a `flippable` entity: horizontal toggles `mirror`;
    /// vertical toggles it and turns `dir` by 8 when the entity rotates (rotation > 0).
    pub fn flip(&mut self, vertical: bool, db: &BuildDb);
    /// The direction to build facing: 0 for an entity that doesn't rotate, else `dir` rounded down
    /// to a multiple of its rotation step.
    pub fn build_dir(&self, proto: &BuildProto) -> u8;
}

/// How many of `item` the slots hold.
pub fn count(slots: &[Slot], item: &str) -> u32;
/// The first slot (1-based) holding `item`: the stack the hand takes from (the build's `hs`).
pub fn held_slot(slots: &[Slot], item: &str) -> Option<u32>;
/// The tiles an entity of turned size `size` covers at `pos`: [x1, y1, x2, y2].
pub fn footprint(pos: [f64; 2], size: [u32; 2]) -> [f64; 4];

/// A held build key: where it last built.
#[derive(Debug, Clone, Default)]
pub struct Drag { last: Option<[f64; 4]> }
impl Drag {
    /// Remembers a build's footprint.
    pub fn built(&mut self, fp: [f64; 4]);
    /// Whether to build at `fp`: nothing built yet, or `fp` doesn't overlap the last (touching
    /// edges don't overlap).
    pub fn due(&self, fp: [f64; 4]) -> bool;
    pub fn stop(&mut self);
}
```

Steps:
1. `quickbar`: index `(page.clamp(1, 10) - 1) * 10 + (key.clamp(1, 10) - 1)`.
2. `rotate`: forward `dir = (dir + step) % 16`, reverse `(dir + 16 - step) % 16`, step = the
   entity's `rotation`; the entity from `db.item_entity(item)`.
3. `footprint`: `[pos.x - w/2, pos.y - h/2, pos.x + w/2, pos.y + h/2]`.

Out of scope: drawing, sending, the keys (BD6, BD7).

Acceptance (tests in `hand.rs`, with a `BuildDb` built by hand: entity "belt" rotation 4, entity
"pump" rotation 4 flippable, entity "chest" rotation 0; places belt-item -> belt, pump-item -> pump,
chest-item -> chest; placed_by belt -> ["belt-a", "belt-item"] (both in places)):
- bar with "belt-item" at index 12: `quickbar(3, 2, &bar)` holds "belt-item"; again -> empty; key 4
  on page 2 (index 13 "") -> empty.
- `rotate(false)` with belt-item, dir 0 -> dir 4, true; reverse from 0 -> 12; with chest-item dir
  stays, true; empty hand -> false.
- `flip(true)` with pump-item dir 4 -> mirror true, dir 12; `flip(false)` again -> mirror false;
  with belt-item nothing changes.
- `pipette("belt", 8, ..)` with slots [None, Some(("belt-item", 5))] holds "belt-item", dir 8; with
  no slots holds "belt-a"; `pipette("tree", ..)` changes nothing.
- `count` of [Some(("a", 5)), None, Some(("a", 7))] for "a" is 12; `held_slot` is Some(1); for "b"
  None.
- `footprint([0.5, 0.5], [1, 1])` == [0,0,1,1]; `Drag`: nothing built -> due; after built([0,0,1,1]):
  due([1,0,2,1]) true, due([0.5,0,1.5,1]) false; after stop: due anything.
- `build_dir` of a rotation-2 entity with dir 5 is 4; of a rotation-0 one 0.

## BD5: Can it go there, and picking ghosts

Goal: `placement.rs` says whether the hand's entity can be built at a spot (buildable, blocked, out
of reach), from the world and the build data; `pick` picks ghosts by the entity they stand for.

Context: after 3a: `assets::building` (`BuildDb`, `BuildProto`: `collision_box`, `layers`,
`tiles_only`, `not_self`, `fast_replace`, `tile_rules`, `turned_size`), `assets::collision::
CollisionDb::turned` (turns a north box to a 16-way direction), `world::{World, CHUNK_SIZE,
Entity::ghost}` (`chunks`, `entity_protos`, `tile_protos`, `tile_at`), `client/crates/app/src/pick.rs`
(`pick`, `turn_box`), `client/crates/world/src/walk.rs` (`Rect::overlaps`: touching edges don't).

Files: `client/crates/app/src/placement.rs` (new), `client/crates/app/src/pick.rs`,
`client/crates/app/src/main.rs` (`mod placement;` only).

Interfaces:
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict { Buildable, Blocked, TooFar }

/// The character, for the check: its position and its prototype's build data.
pub struct Builder<'a> { pub pos: [f64; 2], pub proto: &'a BuildProto }

/// Whether `proto` (named `name`) can go at `pos` (tiles, already snapped) facing `dir`.
/// `reach`: None for a ghost (no reach); `me`: the character (None: no character check, no reach).
pub fn check(world: &World, db: &BuildDb, name: &str, proto: &BuildProto, pos: [f64; 2], dir: u8,
             me: Option<&Builder>, reach: Option<f64>) -> Verdict;

/// Whether two masks collide: false when either is `tiles_only`, or both are the same prototype
/// and either is `not_self`; else whether their layers share one.
pub fn masks_collide(a: &BuildProto, b: &BuildProto, same: bool) -> bool;
```

Steps:
1. The box: `CollisionDb::turned(proto.collision_box, dir)` moved to `pos`.
2. Entities, in the chunks the box touches and one round them: skip ghosts (`ghost.is_some()`),
   prototypes not in `world.entity_protos` or `db.entities`, and those whose masks don't collide.
   Its box (turned by its `dir`, at `x / 256`, `y / 256`) overlapping ours blocks, unless it is at
   our exact spot (`x == (pos[0] * 256).round()` and the same for y) and either has our name (the
   bridge turns it) or shares our non-None `fast_replace` with the same `turned_size` (the bridge
   replaces it).
3. The character: `me`'s box (its proto's box at its pos, not turned) blocks when the masks
   collide and the boxes overlap.
4. Tiles: with `tile_rules`, for each rule its area turned by `dir` at `pos`, and each tile whose
   unit square overlaps it (strictly): blocked when the rule's `required` is non-empty and the
   tile's layers share none of it, or its layers share one with `colliding`. Without rules: each
   tile overlapping our box blocks when its layers share one with ours. A tile the world hasn't got
   (no chunk) blocks. Tile layers: `db.tile_layers[world.tile_protos[id].name]`, empty when unknown.
5. Blocked -> `Blocked`. Else with `reach` and `me`: the distance from `me.pos` to `pos` over
   `reach` -> `TooFar`. Else `Buildable`.
6. `pick`: for an entity with `ghost: Some(id)`, use the selection box of `entity_protos[id]`
   (the entity it stands for) instead of its own; it ranks as a non-resource. `Picked` and the
   rest unchanged.

Out of scope: drawing, sending (BD6); planet conditions, cliffs, rails, movers (not checked).

Acceptance (tests in `placement.rs`, on a world built by hand as the `pick.rs` and `ground.rs`
tests do: chunk (0, 0) all grass (tile id 1 "grass-1", layers {ground_tile}) with water (tile id 2
"water", layers {water_tile, player}) on tiles x 8-13, y 8-11; a `BuildDb` with
"chest" (box ±0.35, layers {object}), "belt" (box ±0.4, layers {object, water_tile},
fast_replace "belt"), "fast-belt" (same, fast_replace "belt"), "pump" (box [[-0.6,-1.05],[0.6,0.3]],
layers {object}, tile rules as the offshore pump's), "character" (box ±0.2, layers {player}),
"pipe" (box ±0.29, layers {object}, tiles_only)):
- a chest at 5.5, 5.5 on grass, no entities: Buildable. With a chest entity at 5.5, 5.5: a chest
  at 5.5, 5.5 is Buildable (the same entity at the exact spot: the bridge turns it); "box" at 5.5,
  5.5 is Blocked; a chest at 5.5, 5.75 (not snapped: exercises the exact-spot rule) is Blocked.
- a belt over a belt at the same spot facing another way: Buildable; "fast-belt" over it: Buildable;
  a chest over it: Blocked.
- a belt at 10.5, 10.5 (water): Blocked; a chest there: Buildable (its layers miss water's).
- a ghost entity (ghost Some) at 5.5, 5.5: a chest there is Buildable.
- the character at 5.5, 5.5: a chest there is Buildable (layers {object} and {player} share
  none); "box" (box ±0.35, layers {object, player}) there is Blocked; at 7.5, 5.5 it is Buildable.
- reach 5 with the character at 0.5, 0.5: a chest at 6.5, 0.5 TooFar, at 4.5, 0.5 Buildable; with
  reach None (ghost) at 20.5, 0.5 Buildable.
- "pipe" (tiles_only) over a chest: Buildable.
- the pump at 10.5, 12.5 facing north (dir 0): its second rule's area (x 9.5-11.5, y 10.5-11.5)
  is all water and its first (round 10.5, 12.5) grass: Buildable; at 5.5, 5.5: Blocked (no water
  ahead); at 10.5, 10.5: Blocked (water under its first rule).
- a spot in a chunk the world hasn't got: Blocked.
- pick.rs: a ghost (proto "entity-ghost" with a zero selection box, `ghost: Some(id of chest)`)
  is picked under the cursor by the chest's selection box.

## BD6: The game builds: preview, ghosts, commands

Goal: `Game` keeps the hand, works out and draws the build preview, draws the world's ghosts, and
gives `main.rs` simple calls for the building keys.

Context: after 3b: `hand.rs`, `placement.rs`, `graphics.rs` (`Placed::tint`, `layer`),
`client/crates/app/src/game.rs` (`Game`, `scene` (the static entity loop near line 980, the
hovered cursor box near line 1316), `pick`, `send`, `player_pose`), `world::World::{build_reach,
main_slots, quickbar, quickbar_page}`, `GraphicsDb::building`.

Files: `client/crates/app/src/game.rs`, `client/crates/app/src/placement.rs` (only `Preview`).

Interfaces:
```rust
// placement.rs gains:
/// What the build preview shows: the hand's entity where it would go.
#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    pub item: String,
    pub entity: String,
    /// Snapped, tiles.
    pub pos: [f64; 2],
    pub dir: u8,
    pub size: [u32; 2], // turned
    pub verdict: Verdict,
    /// Built as a ghost: Shift held, or none of the item left.
    pub ghost: bool,
}

// game.rs, Game gains:
    pub hand: Hand,
    /// The preview to draw this frame (set by main.rs, drawn by `scene`).
    pub preview: Option<Preview>,
impl Game {
    /// The preview for the cursor at `at` (tiles): None without an item that builds something, without
    /// build data, or while not playing. `shift`: Shift held (a ghost). The character from `me`
    /// (its pose) and the `character` prototype of `entity_protos` (kind "character") in the build data.
    pub fn work_out_preview(&self, at: [f64; 2], me: Option<[f64; 2]>, shift: bool) -> Option<Preview>;
    /// The `build` command for `p`: the hand's item, `p.pos` * 256 rounded, `p.dir`, `ghost: p.ghost`,
    /// `super_forced`, `mirror` when the hand is flipped and the entity `flippable`, `slot` from
    /// `held_slot` (None for a ghost).
    pub fn build_command(&self, p: &Preview, super_forced: bool) -> Command;
    /// Quickbar key `n` (1-10).
    pub fn quickbar_key(&mut self, n: u8);
    /// Q: clear-cursor with an item in the hand empties it; else pipette over a hovered entity takes
    /// its item (a ghost: the entity it stands for), facing as it does.
    pub fn clear_or_pipette(&mut self, clear: bool, pipette: bool);
    /// Rotate with an item in the hand: true when the hand took it.
    pub fn rotate_hand(&mut self, reverse: bool) -> bool;
    pub fn flip_hand(&mut self, vertical: bool);
}
```

Steps:
1. `work_out_preview`: `db.building.item_entity(item)`; `dir = hand.build_dir(proto)`; `pos =
   proto.snapped(at, dir)`; `ghost = shift || count(main_slots, item) == 0`; `verdict =
   placement::check(.., me as Builder (if the character's build data is found), reach: if ghost
   None else Some(world.build_reach()))`.
2. `scene`: when `self.preview` is Some and graphics have it, place `Placed { name: entity, x, y:
   pos * 256 rounded, dir16: dir, variation 0, everything else empty/None/false/Straight,
   tint: Some(tint), layer: Some(RenderLayer::AirObject) }` with tint: Blocked -> `not_buildable`,
   TooFar -> `too_far`, else ghost -> `ghost`, else `buildable` (`db.building.tints`). While a
   preview is drawn, the hovered entity's cursor boxes and secondary marks aren't (the game shows
   the preview instead).
3. `scene`, the static entity loop: an entity with `ghost: Some(id)` isn't drawn by the usual
   path; collect `(name of entity_protos[id], x, y, dir)` and after the loop place each as above
   with tint `ghost` and `layer: None` (its own layers). Ghosts aren't added to the belts' or poles'
   neighbour lists.
4. `clear_or_pipette`: the hovered entity is found by `hovered.target` in its chunk (unit, else
   proto and x, y), its name from `entity_protos` (for a ghost, its `ghost` id's); `Hand::pipette`
   with its `dir`.
5. Without graphics or build data, the hand calls do nothing (and `work_out_preview` is None).

Out of scope: input (BD7).

Acceptance (tests in `game.rs`; build the Game state the existing tests do, or test the pieces
through small free functions if `Game` is hard to build: e.g. `fn preview_tint(v: Verdict, ghost:
bool, t: &PreviewTints) -> [f32; 4]` and `fn build_json_of(p: &Preview, hand: &Hand, flippable:
bool, slots: &[Slot], super_forced: bool) -> Command`):
- `preview_tint(Blocked, true, ..)` is `not_buildable`; `(TooFar, false)` `too_far`; `(Buildable,
  true)` `ghost`; `(Buildable, false)` `buildable`.
- A preview of "transport-belt" at [3.5, -0.5] dir 4, not ghost, hand unflipped, slots [None,
  Some(("transport-belt", 9))]: `Build { item: "transport-belt", x: 896, y: -128, dir: 4, ghost:
  false, super_forced: false, mirror: false, slot: Some(2) }`; as a ghost with super_forced:
  `ghost: true, super_forced: true, slot: None`; flipped hand with a non-flippable entity: mirror false.
- `cargo clippy` clean; the existing scene tests pass.

## BD7: Building input

Goal: the building keys work: quickbar keys, Q, rotate and flip with the hand, and the build key
(plain, ghost, super-forced) with drag.

Context: after BD6: `client/crates/app/src/main.rs` (`App::input`: how held and pressed controls
are read; `redraw`: where `game.pick` and `controls.due` run while playing), `control.rs`
(`Controls`), `keybinds.rs` (BD0's controls), `game.rs` (BD6's calls, `Game::preview`), `hand.rs`
(`Drag`, `footprint`).

Files: `client/crates/app/src/control.rs`, `client/crates/app/src/main.rs`.

Interfaces:
```rust
// control.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildMode { Normal, Ghost, SuperForced }
// Controls gains:
    /// The build key held, and how it was pressed (Shift: ghost, Ctrl+Shift: super-forced).
    pub build: Option<BuildMode>,
    /// The build key was just pressed: build once at the next frame whatever the preview says.
    pub build_pressed: bool,
    pub drag: Drag,
```

Steps:
1. `input`, not spectating, not in the map view, on press: `SuperForcedBuild` pressed (exact
   mods) -> `build = Some(SuperForced)`; else `BuildGhost` -> `Ghost`; else `Build` -> `Normal`;
   each sets `build_pressed = true`. On release of an input that `held` any of the three: `build =
   None`, `build_pressed = false`, `drag.stop()`. `release_all` does the same. The map view
   toggling on clears them too.
2. `input`, on press, not spectating, not in the map view: `QuickBar(n)` pressed -> `game.quickbar_key(n)`.
   `ClearCursor` / `Pipette`: `game.clear_or_pipette(pressed(ClearCursor), pressed(Pipette))` when
   either is pressed. `FlipHorizontal` / `FlipVertical` -> `game.flip_hand(vertical)`. Rotate /
   ReverseRotate: `if !game.rotate_hand(reverse) { send Rotate for the hovered as now }`.
3. `redraw`, playing: after `game.hovered`, `game.preview = game.work_out_preview(at, me, shift
   held || build == Some(Ghost) || build == Some(SuperForced))`. Then with `build` Some and a
   preview `p`: `fp = footprint(p.pos, p.size)`; if `build_pressed`: send `game.build_command(&p,
   build == Some(SuperForced))`, `drag.built(fp)`, `build_pressed = false`; else if `drag.due(fp)`
   and `p.verdict == Buildable`: send it and `drag.built(fp)`. Not playing, or in the map view:
   `game.preview = None`.
4. The left button keeps dragging the camera in the map view only (as now).

Out of scope: drag direction for belts (smart belts), the quickbar's GUI.

Acceptance:
- Unit tests in `control.rs` for any pure helper added (e.g. `fn build_mode(kb, input, mods) ->
  Option<BuildMode>`: Ctrl+Shift+left -> SuperForced, Shift+left -> Ghost, left -> Normal, right ->
  None, with the default keybinds).
- `cargo test --workspace`, clippy and fmt clean; `cargo build --release` builds.
- The live check is the planner's look.py case (`play-build`), not the coder's.

# Play-test fixes for building (look.py play-build, 2026-12-06 19:01)

The user's verdict (fail) and answers:
- **Buildable preview:** green (`build_preview_tints.entity.buildable`), and animated as it would be
  once placed (a belt's belt moves).
- **Ghosts:** the game's light ghost blue, not dark; one even layer with no darker lines where
  pieces overlap (belt frames overlap, a machine's layers stack); not animated.
- **Pipette** of an entity whose item the inventory doesn't hold is refused (the game plays an error
  sound; the client logs it); the hand doesn't change.
- **Out of reach:** a brighter, lighter ghost is drawn; a plain click is refused by the bridge ("Out
  of reach", as now); Shift-click places a ghost anywhere (as now).
- **Blocked:** the red preview, plus each blocked tile marked with the game's
  `utility-sprites.buildability_collision` (a red square with diagonal stripes).
- **Bulk/stack inserters** swung once per item: the bridge sends a pick each time the hand's count
  rises while it fills (and a drop each time it puts one on a belt), and the client starts a swing
  on each. The user chose: **the bridge says when a hand sets off** (new event, for clients whose
  hello says `so`), and the client swings only then.

**Order:** BF1 (render: the ghost pass), BF3 (placement: blocked tiles; tints), IS1 (bridge: set-off
events) in parallel; then BF2 (graphics: ghost sprites, the collision mark) after BF1; IS2 (client:
set-off) after IS1; BF5 (game.rs wiring) after BF2 and BF3. The pipette refusal (BF4) the planner
does.

## BF1: The ghost pass

Goal: sprites flagged `SPRITE_GHOST` are drawn into their own buffer and laid over the frame once,
translucent, so overlapping ghost pieces don't darken each other.

Context: `client/crates/render/src/lib.rs` (`encode`: the shadow buffer is the model to copy: a
buffer drawn with its own pipeline, then applied with a full-screen pass; `light_start`,
`shadow_run` and their tests), `render/src/shadow_pass.rs`, `render/src/shadow.wgsl`,
`render/src/sprite_pass.rs` (the `SPRITE_*` flags, pipelines, `draw`, `draw_shadows`),
`render/src/sprite.wgsl` (`fs_sprite`: premultiplied output, `display_tint`).

Files: `render/src/sprite_pass.rs`, `render/src/sprite.wgsl`, `render/src/ghost_pass.rs` (new),
`render/src/ghost.wgsl` (new), `render/src/lib.rs`.

Interfaces:
```rust
// sprite_pass.rs
/// Drawn into the ghost buffer (`fs_ghost`), not the frame; laid over the frame once (ghost.wgsl).
pub const SPRITE_GHOST: u32 = 16;
impl SpritePass { pub fn draw_ghosts(&self, pass: &mut wgpu::RenderPass, camera: &wgpu::BindGroup, range: Range<u32>); }

// lib.rs
/// Where the ghosts start and end in a frame's sprites: one run, after the objects and before the
/// lights (both at the light start when there are none).
fn ghost_run(sprites: &[SpriteInstance], lights: u32) -> (u32, u32);
```

Steps:
1. `sprite.wgsl`: `fs_ghost`: `texel = masked_texel(in)`; `l = dot(texel.rgb, vec3(0.2126, 0.7152,
   0.0722))`; colour `l * display_tint(in.tint.rgb)`; output premultiplied `vec4(colour * texel.a,
   texel.a)` (the tint's alpha is not used: the whole layer's transparency is applied once).
2. `sprite_pass.rs`: a ghost pipeline like the sprite pipeline with `fs_ghost`, premultiplied alpha
   blending (as `fs_sprite`'s), into the ghost buffer's format; `draw_ghosts` uses it.
3. `ghost_pass.rs`: like `ShadowPass`: a buffer the size of the frame (frame format, recreated on
   resize), its bind group, and `apply(&mut pass)` drawing `ghost.wgsl` full screen with
   premultiplied alpha blending.
4. `ghost.wgsl`: `c = textureLoad(ghosts, frag.xy)`; output `c * GHOST_ALPHA` with `const GHOST_ALPHA:
   f32 = 0.5;` (premultiplied: the colour and its coverage both scaled).
5. `encode`: the object sprites are `shadows..ghost_start`; then, when `ghost_end > ghost_start`:
   clear the ghost buffer, `draw_ghosts(ghost_start..ghost_end)`, then a pass on `target` (the same
   view the object sprites use) applying it. `draw_boxes` stays in the object pass, so the ghost
   layer goes over the boxes. Then the lights as now (`ghost_end == lights`).
6. A sprite with `SPRITE_GHOST` and `SPRITE_LIGHT` doesn't happen (the app drops lights from ghosts).

Out of scope: the app side (which sprites get the flag: BF2).

Acceptance:
- `ghost_run` tests: no ghosts -> `(lights, lights)`; `[obj, ghost, ghost, light]` with lights 3 ->
  `(1, 3)`; `[shadow, obj, ghost]` with lights 3 -> `(2, 3)`; a debug assertion like `shadow_run`'s
  that ghosts are one run ending at the lights.
- `cargo test --workspace`, clippy, fmt clean. The look is checked by the tester and look.py.

## BF2: Ghost sprites and the collision mark in the graphics

Goal: `Placed` can be drawn as a ghost (into the ghost pass), and the graphics can draw the game's
buildability collision mark on a tile.

Context: after BF1. `client/crates/app/src/graphics.rs` (`Placed::tint`, `layer`, `tint_placed`,
`place`, `SHADOW_PASS`, `LIGHT_PASS`, `SortKey`, `place_indication` (draws a utility layer: the
model for the mark)), `client/crates/assets/src/lib.rs` (`indication_arrow` read with
`cursor::utility_layer`: the model), `unleashed_render::SPRITE_GHOST`.

Files: `client/crates/app/src/graphics.rs`, `client/crates/assets/src/lib.rs`.

Interfaces:
```rust
// assets lib.rs, GraphicsDb gains:
    /// The red striped square marking a tile that blocks a build (`utility-sprites.buildability_collision`).
    pub buildability_collision: Option<Layer>,

// graphics.rs
/// Ghost sprites: after the objects (2), before the lights (now 4).
const GHOST_PASS: u8 = 3;
const LIGHT_PASS: u8 = 4;
// Placed gains:
    /// Drawn as a ghost (with `tint` as its colour): into the ghost pass.
    pub ghost: bool,
/// As `tint_placed`, and the kept sprites get `SPRITE_GHOST` and their key's pass set to `GHOST_PASS`.
pub fn ghost_placed(out: &mut Vec<(SortKey, SpriteInstance)>, start: usize, tint: [f32; 4], layer: Option<RenderLayer>);
impl Graphics {
    /// The collision mark on tile (tx, ty): the layer centred on the tile's centre plus its shift, its
    /// own size, key `(2, RenderLayer::AirObject, i64::MAX - 1, i64::MAX - 1, sub)`. Nothing without it.
    pub fn place_collision_mark(&mut self, tile: [i64; 2], sub: u16, out: &mut Vec<(SortKey, SpriteInstance)>);
}
```

Steps:
1. Renumber `LIGHT_PASS` to 4 (check every use) and add `GHOST_PASS` 3.
2. `place`: when `e.ghost`, call `ghost_placed(out, start, e.tint.unwrap_or([1.0; 4]), e.layer)`
   instead of `tint_placed`.
3. Every full `Placed { .. }` literal gets `ghost: false`.

Acceptance (tests in graphics.rs, like BD3's): `ghost_placed` on [A before start, B shadow, C plain]
with start 1: [A, C]; C has `SPRITE_GHOST` in its flags, key pass 3, tint multiplied; A untouched. The
existing tests pass with the renumbered light pass.

## BF3: Which tiles block, and the preview tints

Goal: the placement check also says which tiles of the footprint are blocked, and the build data has
the tints the user asked for.

Context: `client/crates/app/src/placement.rs` (`check` and its private helpers: entities, the
character, tiles, rules; `Preview`), `client/crates/assets/src/building.rs` (`PreviewTints`,
`from_dump`'s tints, their tests).

Files: `client/crates/app/src/placement.rs`, `client/crates/assets/src/building.rs`.

Interfaces:
```rust
// placement.rs
/// The tiles (x, y) under the entity's collision box (turned, at `pos`) where something blocks it:
/// a tile whose square overlaps an obstacle's box (entity or character, by the same rules as
/// `check`, the exact-spot exceptions included) within our box, a tile whose layers collide with
/// ours (no rules), or a tile failing a rule (rule areas' tiles, even outside our box). Sorted, no
/// repeats. Empty when `check` would find nothing blocking.
pub fn blocked_tiles(world: &World, db: &BuildDb, name: &str, proto: &BuildProto, pos: [f64; 2], dir: u8,
                     me: Option<&Builder>) -> Vec<[i64; 2]>;
// Preview gains:
    /// The blocked tiles (`blocked_tiles`), for the collision marks; empty unless Blocked.
    pub blocked: Vec<[i64; 2]>,

// building.rs, PreviewTints: same fields, new sources and defaults:
//   buildable: build_preview_tints.entity.buildable (default [0.4, 1, 0.4, 1]);
//   not_buildable: as now; ghost: ghost_shader_tint.ghost_tint, alpha forced to 1 (default
//   [147/255, 168/255, 1, 1]); too_far: a lighter ghost: each of `ghost`'s rgb moved halfway to 1,
//   alpha 1.
```

Steps:
1. Refactor the obstacle tests in `check` so both `check` and `blocked_tiles` use them (one place
   decides what blocks). For an obstacle box: the tiles whose unit squares overlap both it and our
   box (strictly).
2. Update BD2's tint tests to the new values.

Acceptance (tests in placement.rs, reuse the fixtures): a chest entity at 5.5, 5.5 and an assembler
(3x3) previewed at 6.5, 6.5: blocked tiles == [[5, 5]]; a belt on water at 10.5, 10.5: [[10, 10]];
the pump at 5.5, 5.5 (no water ahead): its rule-2 tiles x 4..6, y 3..4 (compute from the turned area
and state it) all listed; a Buildable spot: empty. Tint tests: buildable [0.4, 1, 0.4, 1], ghost
[147/255, 168/255, 1, 1], too_far [(1+147/255)/2, (1+168/255)/2, 1, 1].

## BF4 (planner): Pipette refuses what the inventory hasn't got

`Hand::pipette` takes nothing when none of the entity's items is in the slots (the game refuses with
an error sound), and returns whether it took one; `clear_or_pipette` logs `pipette: no <item> in the
inventory` when refused.

## BF5: The game draws the preview and ghosts the way the game does

Goal: the preview is green and animated when it can go, red with collision marks when blocked, a
light ghost when out of reach, the ghost blue when a ghost; the world's ghosts go through the ghost
pass, and ghost belts join up as belts do.

Context: after BF2, BF3, BF4. `client/crates/app/src/game.rs` (`scene`: the ghosts collected and
drawn with `tinted`; the preview drawn on `AirObject`; `belt_rates` and how a belt's `frame` is
worked out for placed belts; `self.belts` (`Belts::add`, `pieces`) and how belt shapes and caps are
chosen), `placement::Preview::blocked`, `graphics::Placed::ghost`, `place_collision_mark`,
`PreviewTints`.

Files: `client/crates/app/src/game.rs`.

Steps:
1. The preview, by state: Buildable and not ghost -> `tint: buildable`, `ghost: false`, `layer:
   AirObject`, and for a prototype in `belt_rates` the same belt `frame` a placed one would have now
   (the animation); Blocked -> `not_buildable`, not ghost, AirObject, plus `place_collision_mark` on
   each of `preview.blocked` (sub 0, 1, ...); TooFar (not a ghost build) -> `too_far`, `ghost: true`;
   a ghost build (`preview.ghost`) that isn't Blocked -> `ghost` tint, `ghost: true`; a Blocked ghost
   build -> as Blocked.
2. The world's ghosts: `tint: ghost`, `ghost: true`, `layer: None`, frame 0 (not animated).
3. Ghost transport belts take their piece shape from a second `Belts` (`ghost_belts`, cleared with
   `belts`) holding both the real belts and the ghost belts (the inner prototype's kind), so ghost
   belts curve with each other and with real belts while real belts are not changed by ghosts; their
   caps as real belts get theirs, from `ghost_belts`.

4. Remove the `#[expect(dead_code)]` on `Graphics::place_collision_mark` (BF2 put it there until
   this caller exists).
5. Known and accepted: the marks are in the object pass, so a world ghost on a marked tile is laid
   over the mark and dims it.

Acceptance: unit tests for any pure helper added (e.g. `fn preview_look(v: Verdict, ghost_build: bool)
-> (Look)` mapping each state to (tint field, ghost flag, marks?)); the existing tests pass; clippy,
fmt clean. The look: the tester and the user's look.py `play-build`.

## IS1 (bridge): Set-off events for inserter hands

Goal: for a client whose hello says `so`, the bridge sends an `ie` record of a new kind 7, "set off",
the tick a hand leaves its pickup or drop, so the client can hold a hand still while it fills or
empties one item at a time.

Context: `/home/jim/repos/Unleashed-Bridge/mod/scripts/inserters.lua` (`emit`, the kinds at line ~67,
`set_off`, the `collect` and `drop_wait` modes, `check_idle_leg`'s collect timeout ("Left with what it
had: it set off at its last pick"), how `PLACED` is sent only when `storage.f3d.client.ho`), how the
hello's flags reach `storage.f3d.client` (grep `ho` in the scripts), `docs/PROTOCOL.md` (the `ie`
row, line ~359, and the hello's flags), the tests in `tests/` (`fake_factorio.lua`,
`tests/world/01_world_belts_inserters.py`). Read "Respecting upstream" in the client repo's PLAN.md:
additive only; old clients see no change.

Files: `mod/scripts/inserters.lua`, the hello handling that stores client flags (only if `so` needs
adding there), `docs/PROTOCOL.md`, a test.

Steps:
1. `local SET_OFF = 7`. A record `[7, unit, tick, a = the hand's count, b = its item, c = 1 (to the
   drop) or 2 (to the pickup), hand x, hand y (fixed, where it was at `tick`), 0]`, emitted only when
   the client's hello has `so`.
2. Emit it in `set_off` (tick `now`, the hand position given, else the hand's position now).
3. The collect timeout: emit it at tick `st.collect_from` with the hand position `st.hx, st.hy`
   (where it was at its last pick).
4. In `collect` mode, a check that finds the hand moved from `st.hx, st.hy` by more than 8/256 tile
   (either axis) ends the collect at once as the timeout does, set-off tick = the last collect check
   that found it unmoved (keep `st.collect_checked`; `st.collect_from` when none).
5. PROTOCOL.md: kind 7 in the `ie` row, and `so` in the hello's flags ("the client swings a hand only
   on set-off; picks and drops while filling or emptying don't move it").

Acceptance: the repo's tests pass (`python -m pytest tests` or as the README says); a new test with
the fake Factorio: a bulk-style inserter (cap 4) whose count goes 1, 2, 3, 4 on ticks 10, 12, 14, 16
sends picks on each and one set-off (c 1) on tick 16; with the count stopping at 2 and the hand moving
on tick 20, one set-off at tick 18 or earlier with the tick-12 position; without `so` in the hello,
no kind 7 at all.

## IS2: The client swings hands on set-off

Goal: the client asks for set-off events and, once it has seen one, swings a hand only on set-off:
picks and drops while a hand fills or empties keep it where it is.

Context: after IS1 is merged in the bridge. `client/crates/app/src/inserters.rs` (`Hands::apply`,
`Leg`, `Target`, `insert_leg`, the tests), `client/crates/protocol/src/lib.rs` (the hello: `ie`, `ho`
at line ~467 and their test).

Files: `client/crates/app/src/inserters.rs`, `client/crates/protocol/src/lib.rs`.

Steps:
1. Hello: `m["so"] = json!(1)`, tested like `ho`.
2. `Hands` gains `set_offs: bool`, set by the first kind 7 it applies (an older bridge never sends
   one: until then the old rules apply unchanged).
3. With `set_offs`: kind 1 (pick) and kind 2 (drop) make a `Stay` leg at `e.hand` holding `a` (the
   hand stays put, its held count updated); kind 7 makes the swing: `to` Drop when `c == 1`, Pickup
   when `c == 2`, from `e.hand`, its side chosen as kind 1's (to the drop) or kind 2's (to the
   pickup) is now; kind 3 and 4 (not `belt == 1` probes) while the leg in force is `Stay` keep a
   `Stay` at `e.hand` (a resting hand doesn't set off by itself); otherwise as now.
4. `insert_leg`: a leg of kind 1 or 2 never replaces a set-off leg with the same start (events of
   one tick may arrive in any order). Keep that in `Leg` (e.g. `set_off: bool`).
   A set-off may arrive late, tick in the past (the bridge back-dates a collect's end by up to half
   a swing): it goes in by its tick like any leg, and the `Stay` legs from kind 3/4 events after it
   (later ticks, sent earlier) must not hold the hand: a `Stay` from kind 3/4 that starts after a
   set-off leg and before that leg ends is dropped.
5. Kind 7 is added to the kinds `apply` accepts; `Event::kind`'s doc lists it.

Acceptance (tests in inserters.rs): with set-offs on: picks at 100 (a 1), 102 (a 2), 104 (a 3) at
the pickup, then set-off at 104 (c 1): the hand stays at the pickup until 104 and then swings to the
drop (its position at 103 is the pickup, at 104 + the leg's ticks the drop); a set-off applied before
a pick of the same tick still swings; drops onto a belt at 200 (a 3), 201 (a 2), 202 (a 1), 203 (a 0)
then set-off at 203 (c 2): stays at the drop until 203; a status (kind 3) at 106 applied
before a set-off at 104 (c 1): the hand swings from 104 as if the status weren't there. Before any set-off is seen, the existing tests
pass unchanged (old behaviour).

# Play-test fixes for building, round 2 (look.py play-build, 2026-12-06 20:42)

The user's verdict (fail) and answers:
- **Good now:** the green pipette preview; the red striped blocked-tile marks; the pipette refusal.
- **Ghosts are still too dark** (world ghosts and the Shift preview): what's underneath should
  clearly show through. **Out-of-reach previews** are dark and should be light.
- **Inserters in the hand and inserter ghosts have no hand** (placed inserters are fine). The
  inserter in the hand should also show the game's direction marks: `utility-sprites.indication_line`
  at the pickup point and `indication_arrow` at the drop point (`__core__/graphics/arrows/`, 64x64 at
  scale 0.5; at rest the arrow points north and the line runs east-west).
- **Splitter ghosts' belts have no end caps.** The splitter's own belts (and an underground's open side)
  get the belt endings that a transport belt gets where nothing joins it: placed, ghost and preview.
- **Belt drag:** while the build key is held with belts, the drag stays on the line the belt faces.
  Pressing rotate (or reverse-rotate) mid-drag turns the head belt to the new direction, which makes the
  curve, and the drag carries on along the new line, up to the build reach.
- **Auto-undergrounds:** when a belt drag meets an obstacle and the cursor has gone past it, the game
  replaces the last belt before the obstacle with an underground entrance and puts the exit on the first
  free tile after it, if that tile is within the underground's `max_distance` and the inventory holds the
  belt's `related_underground_belt` (2 needed; ghosts need none). Otherwise (user): "it will build right
  up to the obstacle, and then continue building after it", leaving a gap.

**Order:** GH1, IP1, SC1, BD8, all in parallel (they touch different parts of `game.rs` and
`graphics.rs`; merge conflicts are small).

## GH1: Ghosts as light as the game's (measured)

Goal: world ghosts and ghost previews look like the game's ghosts: translucent and light, with the
ground showing through. Out-of-reach previews are clearly lighter than ghosts.

Who: a Sonnet general-purpose agent that can run the capture instance (`tools/capture`, under the
capture lock, as SM8/SP1 did). Not a Haiku coder: the numbers come from measuring.

Context: `client/crates/render/src/sprite.wgsl` (`fs_ghost`: the texel's luminance times the tint's
hue), `render/src/ghost.wgsl` (`GHOST_ALPHA` 0.5), `assets/src/building.rs` (`PreviewTints`, `lighter`,
`tints`), `app/src/game.rs` (`preview_look`). Why it's dark: luminance times a blue tint leaves dark
pictures dark, and the too-far tint (near white) times a dark luminance is still dark.

Steps:
1. Add a capture scene (cases.json + the capture mod, as earlier scenes) with ghosts on grass, made
   by script (`surface.create_entity{name = "entity-ghost", inner_name = ..., force = "player"}`):
   a transport belt row with a turn, an inserter, a wooden chest, an assembling machine 2, a splitter,
   an underground pair. Put the same entities, real, in a row beside them.
2. Capture the game and the client at zoom 1 and 2. On the ghosts' pixels, compare the game's colour
   with the ground under it (capture the same spot without the ghosts) and the real entity's colour.
3. Fit the ghost model to those pixels by least squares:
   `out = ground * (1 - A * texel.a) + A * texel.a * tint * mix(vec3(lift), vec3(1.0), l)`, with
   `l` the texel's luminance, `A` the layer's alpha (`GHOST_ALPHA`) and `lift` the luminance floor. If
   this fits badly (mean error over 0.05), try keeping some of the texel's own colour,
   `mix(vec3(l), texel.rgb, S)` in place of `l`, and fit S too. Use the simplest model that fits.
4. Put the fitted constants in `fs_ghost`/`ghost.wgsl` as named consts, each with a comment that says
   it was measured, on what, and when. Keep the one-layer ghost buffer (no darker overlaps).
5. Out of reach: the tint stays `lighter(ghost)`; with the lift, check that it comes out visibly lighter
   than a ghost (mean luminance over the preview at least 0.1 higher). If it doesn't, lift the too-far
   tint further (e.g. 3/4 of the way to white) and say what you chose.
6. Run the harness `play-build`-adjacent cases that show ghosts (the new scene) and report the scores
   and images: the game's ghosts and ours side by side.

Acceptance: the new scene's ghost pixels within 0.05 mean error of the game's (or report what's left
and why); `cargo test --workspace`, clippy, fmt clean; images in the report.

## IP1: The inserter in the hand: its hand, and the direction marks

Goal: the inserter's hand is drawn in the build preview and in inserter ghosts, as it is for placed
inserters. The build preview of an inserter also shows the line at the pickup point and the arrow at the
drop point.

Who: a Sonnet `unleashed-coder` (step 1 is a bug hunt).

Context: `client/crates/app/src/graphics.rs` (`place`, `place_inner`'s arm drawing from "An inserter's
arm": `hand_base` / `hand_open` pieces via `push_layer`, `tint_placed`, `ghost_placed`,
`place_collision_mark` and `collision_mark_at`, the arm tests near "A hand 1.2 tiles along"),
`app/src/game.rs` (`tinted`, the preview drawing after "The build preview", the ghosts after "Ghosts:"),
`assets/src/lib.rs` (`buildability_collision`, read with `cursor::utility_layer`).

Steps:
1. Find why the hand piece is missing when `Placed::tint` is set (preview) or `ghost` is set (ghosts) but
   not for a plain placed inserter. Write the failing test first: in graphics.rs's tests, place the same
   inserter plain, tinted and as a ghost, and assert the tinted and ghost outputs hold the same
   number of arm sprites as the plain one (base piece and hand piece, the shadows dropped). Fix the cause
   (it is in the app, not the data). Say in the commit message what the cause was.
2. `assets/src/lib.rs`: read `indication_arrow` and `indication_line` like `buildability_collision`
   (`pub indication_arrow: Option<Layer>`, `pub indication_line: Option<Layer>`), with a test like
   `from_dump_reads_the_buildability_collision_mark`.
3. `graphics.rs`: `pub fn place_inserter_marks(&mut self, name: &str, x: i64, y: i64, dir16: u8, out:
   &mut Vec<(SortKey, SpriteInstance)>)`: for an entity with an inserter arm, the pickup and drop points
   turned by its direction exactly as the arm drawing turns `arm.pickup` (same match on `dir4`; turn
   `arm.drop` the same way). Travel = drop - pickup; rotation = `vx.atan2(-vy)` (the pictures point
   north, as the arm's do). Push `indication_line` at the pickup point and `indication_arrow` at the
   drop point, both with that rotation, size `layer.size_tiles()`, the layer's own tint, keyed like
   `collision_mark_at` (object pass, `AirObject`, `i64::MAX - 1`), subs 0 and 1. No-op without an arm
   or the pictures.
4. `game.rs`: after the preview is placed, when it is an inserter (`kind == "inserter"`) call
   `place_inserter_marks` with the preview's name, position and direction. Only the preview (not
   ghosts, not placed inserters).

Acceptance: the test from step 1 fails before the fix and passes after; a test for
`place_inserter_marks` on a north-facing inserter (pickup south, drop north): the arrow's centre is at
the drop point, the line's at the pickup point, rotation 0; for an east-facing one, rotation pi/2 (up to
the sign convention `segment` uses, checked against it). `cargo test --workspace`, clippy, fmt clean.

## SC1: Belt endings on splitters and undergrounds

Goal: a splitter's two belts get a start cap behind and an end cap ahead where nothing joins them, as a
transport belt does. An underground entrance gets a start cap behind it where nothing feeds it, and an exit
an end cap ahead where nothing takes it. This applies to placed entities, ghosts and the build preview.

Who: a Haiku `unleashed-coder`.

Context: `client/crates/app/src/belts.rs` (`Belts`, `Node`, `pieces`, `add`: splitters take two
tiles), `assets/src/graphics.rs` (`belt_row`: the `starting_*`/`ending_*` rows, `BeltUnder::resolve`),
`app/src/graphics.rs` (`place_inner`: the belt under a splitter or underground, drawn per tile of
`splitter_tiles` on `TransportBelt`; `shape_belt` in game.rs: where caps go, one tile behind or ahead,
on `TransportBeltEndings`), `app/src/game.rs` (the entity loop: `shape_belt` and caps for transport
belts; ghosts; the preview, which adds a transport belt to `ghost_belts`).

Interfaces:
```rust
// assets/src/graphics.rs
impl BeltUnder {
    /// The belt's cap piece (`shape` Start or End) for a belt moving `dir16`, at `frame`. False if the set
    /// has no such piece.
    pub fn resolve_cap(&self, shape: BeltShape, dir16: u8, frame: u32, out: &mut Vec<Layer>) -> bool;
}
// app/src/belts.rs
impl Belts {
    /// Which caps a belt-like lane on `tile` moving `dir` needs, whatever its shape: (start, end).
    /// Start: nothing feeds it from behind and it isn't back to back with a belt behind; end: what's
    /// ahead doesn't take it (the same rule as `pieces`' end cap).
    pub fn caps(&self, tile: (i64, i64), dir: u8) -> (bool, bool);
}
// app/src/graphics.rs
/// A cap on the belt under `name` (a splitter, underground or loader): `shape` Start or End, drawn on the
/// tile behind (Start) or ahead (End) of the lane at `lane` (1/256 tiles), as `shape_belt` places a
/// transport belt's caps, on `TransportBeltEndings`. With `tint`, it is tinted (and a ghost with `ghost`)
/// as `place` does.
pub fn place_under_cap(&mut self, name: &str, lane: (i64, i64), dir16: u8, shape: BeltShape, frame: u32,
    tint: Option<[f32; 4]>, ghost: bool, out: &mut Vec<(SortKey, SpriteInstance)>);
```

Steps:
1. `resolve_cap`: as `resolve` with `belt_row(Some(&self.set), shape, dir4(dir16))`. Test: a set with
   `ending_north_index` 14 resolves row 13 for End north.
2. `Belts::caps`: refactor `pieces` to use it (`pieces`' start cap = `caps().0 && shape == Straight`, end
   cap = `caps().1`); the existing belts tests keep passing. New tests: a lone splitter lane gets
   (true, true); a lane with a belt ahead going the same way gets (true, false).
3. `place_under_cap`: the tile is the lane's tile plus one step back (Start) or ahead (End), from the same
   step table `shape_belt` uses; the layers from `resolve_cap`; pushed like the under-belt layers but keyed
   `(0, TransportBeltEndings, ty, tx, i)`. Then `tint_placed` / `ghost_placed` as `place` does when `tint`
   is set.
4. `game.rs`: for each placed splitter, for each of its two lane tiles (`splitter_tiles`), ask
   `belts.caps(lane tile, dir4)` and place the caps needed, with the entity's belt frame. For a placed
   underground: entrance (`belt_output` false) only the start cap, exit only the end cap. The same for
   ghosts (from `ghost_belts`, ghost tint, `ghost: true`, frame 0) and for the build preview (add a
   splitter or underground preview to `ghost_belts` as the transport belt preview is, then its caps with
   the preview's tint and look). Caps are drawn before the entity, as `shape_belt`'s are.

Acceptance: the unit tests above; `cargo test --workspace`, clippy, fmt clean. The look: look.py.

## BD8: Belt drags: on a line, turned by rotate, under obstacles

Goal: building belts with the build key held follows the game's belt drag rules (see the section
intro): the drag stays on the line, rotate turns it, and obstacles are crossed with an underground pair
when one fits, or else skipped.

Who: a Sonnet `unleashed-coder`.

Context: `client/crates/app/src/main.rs` (`build_with_hand`, the rotate handling near
`game.rotate_hand(reverse)`), `app/src/control.rs` (`Controls::build`, `drag`, `stop_building`),
`app/src/hand.rs` (`Drag`, `Hand::rotate`, `build_dir`), `app/src/game.rs` (`work_out_preview`,
`build_command`, `build_json_of`, `self.belts`), `app/src/placement.rs` (`check`, `Verdict`),
`app/src/belts.rs`, `assets/src/building.rs` (`BuildProto`, `BuildDb::placed_by`, how prototypes are read).
The bridge already pairs undergrounds: an underground built facing the same way as an entrance behind it
within reach becomes its exit, and it removes the belts between (bridge `building.lua`
`underground_type`, `clear_between`). An underground built over a belt replaces it. So the client only
sends two `Build` commands with the underground item, both facing the drag's direction.

Interfaces:
```rust
// assets/src/building.rs, BuildProto
/// Transport belts: `related_underground_belt` (the underground a drag crosses obstacles with).
pub related_underground: Option<String>,
/// Underground belts: `max_distance` (the farthest exit from the entrance, in tiles); 0 otherwise.
pub max_distance: u32,

// app/src/belt_drag.rs (new)
/// What a tile is to a belt drag going `dir`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot { Free, Blocked, TooFar, Same }
/// The underground a drag may use: how far it reaches and how many there are (u32::MAX for ghosts).
#[derive(Debug, Clone, Copy)]
pub struct Under { pub max_distance: u32, pub have: u32 }
/// One build the drag asks for, facing `dir` (0 north .. 3 west).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step { Belt { tile: [i64; 2], dir: u8 }, Underground { tile: [i64; 2], dir: u8 } }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeltDrag { head: [i64; 2], dir: u8, used: u32 }
impl BeltDrag {
    pub fn start(tile: [i64; 2], dir: u8) -> Self;
    pub fn head(&self) -> [i64; 2];
    pub fn dir(&self) -> u8;
    /// The builds for the cursor now on `cursor` (a tile): see the steps.
    pub fn advance(&mut self, cursor: [i64; 2], spot: impl Fn([i64; 2]) -> Spot, under: Option<Under>) -> Vec<Step>;
    /// Turns the drag to `dir`: the head belt is rebuilt facing it.
    pub fn turn(&mut self, dir: u8) -> Step;
}
```

Steps:
1. `BuildProto`: read `related_underground_belt` (string) and `max_distance` (number, default 0) from the
   prototype; tests on a dump snippet (`transport-belt` -> `underground-belt`, `max_distance` 5).
2. `advance`, with `step = [(0,-1),(1,0),(0,1),(-1,0)][dir]`, `k = (cursor - head) . step` (the cursor
   projected on the line; off-line distance ignored). Nothing when `k <= 0`. Walk `j = 1..=k` from the
   head as it stood at the call, tile `t_j = head0 + j*step`, keeping `last` (index of the last tile
   built or kept, starting 0):
   - `Same` (a belt already there facing `dir`): `last = j`, nothing sent.
   - `Free`: `Step::Belt { t_j, dir }`, `last = j`.
   - `TooFar`: stop.
   - `Blocked` at `j`: find `e`, the first index after `j` whose spot is `Free`, looking no further than
     `last + max_distance` when there's an `under` with `have - used >= 2`. If found: if `e > k`, stop
     (wait for the cursor to pass the obstacle); else `Step::Underground { t_last, dir }` then
     `Step::Underground { t_e, dir }`, `used += 2`, `last = e`, go on from `e + 1`. If no underground fits
     (no `under`, too few, or no free tile in range): skip to the first `Free` index after `j` up to `k`
     and go on from there as for `Free` (a gap is left); none: stop.
   At the end `head = head0 + last*step`.
3. `turn(dir)`: sets `dir` and returns `Step::Belt { head, dir }`.
4. Tests for `advance`: straight run of 3 from k=3; the cursor off to the side still builds along the line;
   behind the head nothing; `TooFar` at 3 builds 1-2 and the head stays at 2; obstacle at 2-3, free at 4,
   cursor at 3 -> belt at 1 only (waits); cursor at 5 -> entrance at 1, exit at 4, belt at 5; the same with
   `max_distance` 2 -> belt 1, gap, belts 4-5; `have` 1 -> gap; a `Same` tile is skipped without a build;
   `turn` then advance goes along the new line from the head.
5. Wiring:
   - `Controls`: `belt_drag: Option<BeltDrag>`, cleared in `stop_building`.
   - `build_with_hand`: when the preview's entity kind is `transport-belt`: on the press, build as now
     and set `belt_drag = BeltDrag::start(preview tile, dir4(p.dir))` (tile = floor of `p.pos`). While held
     afterwards (not pressed): `advance` to the cursor's tile (floor of the preview position) and send
     each step as a `Build`: a belt with the hand's item; an underground with the item that places
     `related_underground` (`placed_by[..][0]`); `dir: dir4 * 4`; `ghost` and `super_forced` from the mode
     and the preview (a ghost drag stays ghosts); `mirror` false; `slot` the first slot holding that item
     unless a ghost. Other items keep `Drag` as now.
   - `spot(tile)` (a `Game` method): a belt-like node on that tile in `self.belts` facing `dir` -> `Same`;
     facing the opposite way -> `Free` (built over, it turns); facing across -> `Blocked` (crossing a belt
     is what undergrounds are for). Else `placement::check` for the belt entity at the tile's centre with the
     drag's direction: Buildable -> Free, Blocked -> Blocked, TooFar -> TooFar (no reach for a ghost
     drag). Add `pub fn node(&self, tile: (i64, i64)) -> Option<Node>` to `Belts` for this.
   - `under`: from the belt's `related_underground` and its `max_distance`; `have` = the inventory count of
     its item, `u32::MAX` for a ghost drag; None when the belt has no related underground.
   - Rotate (or reverse-rotate) while `belt_drag` is Some and the hand holds belts: the hand turns as now,
     then `turn(new dir4)` and send its step.

Out of scope: dragging undergrounds or splitters themselves; diagonal drags; the preview showing the
planned undergrounds before the cursor passes.

Acceptance: the tests above; `cargo test --workspace`, clippy, fmt clean. The behaviour: look.py
`play-build` (new steps written by the planner).

# Play-test fixes for building, round 3 (look.py play-build, 2026-12-07 17:32)

The user's verdict (fail): the bulk inserter still swings several times per load; rotate mid-drag
should turn towards the mouse.

Measured (live, capture instance, logistics scene with everything researched; TEMP logs in the
bridge): the bulk hand (cap 12) picks 2, then, 2 ticks later, has moved (-0.449, +0.121) tiles while
chasing the next item along its pickup belt; the collect's "moved more than MOVED (64/256)" rule ends
the collect then (set-off at the first pick), and the next pick 9 ticks later sends a second set-off.
The hand never left its pickup tile.

## IS3 (bridge): A collect ends when the hand leaves its pickup tile

Goal: a bulk or stack hand chasing items along its pickup belt is not taken as having left: the
collect's move test is "outside the pickup tile", not "moved 64/256 from the last pick".

Context: `/home/jim/repos/Unleashed-Bridge/mod/scripts/inserters.lua` (`MOVED` at line ~76,
`check_idle_leg`'s `collect` branch at line ~623, `collect_leave`, `describe` setting `st.ppx, st.ppy`
from `e.pickup_position` at line ~258), `tests/world/14_inserter_set_off.py` (the B inserter and
`MOVED_TO`), `tests/fake_factorio.lua` (how a test sets an inserter's `pickup_position`: it is
harness-writable, nil until set, line ~2411).

Files: `mod/scripts/inserters.lua`, `tests/world/14_inserter_set_off.py`.

Steps:
1. A constant `PICKUP_MARGIN = 32 / 256` (tiles) replacing `MOVED` in the collect test. Comment: a hand
   taking from a belt follows the items within its pickup tile; it has left once it is outside that
   tile by more than the margin.
2. In the `collect` branch, when `st.ppx` is set: the tile is `tx = math.floor(st.ppx)`,
   `ty = math.floor(st.ppy)`; the hand (`px, py`) has left when `px < tx - PICKUP_MARGIN or
   px > tx + 1 + PICKUP_MARGIN or py < ty - PICKUP_MARGIN or py > ty + 1 + PICKUP_MARGIN`. Then
   `collect_leave(st, now, st.collect_checked or st.collect_from)` as now. When `st.ppx` is nil (no
   pickup position known) keep the old test with `MOVED` unchanged, so `MOVED` stays for that case.
3. Nothing else changes: the timeout, `CODE_MORE`, and clients without `so` behave as before.
4. Test (in 14_inserter_set_off.py; two new inserters, so A to G keep their checks unchanged), both
   bulk-style (cap 4) with `pickup_position` set to (30.5, 30.5) (pickup tile x 30..31, y 30..31) and
   their hands at IN = (30.3, 30.4) to start:
   - H: holds 1 at IN on tick 10; on tick 12 its hand (still 1) moves to CHASE = (30.75, 30.4) (0.45 along
     x, inside the tile); holds 2 at CHASE on tick 14. Expected: no set-off before tick 14, and exactly one
     set-off (c 1) in the run, at tick 14 or later.
   - J: holds 1 at IN on tick 10, 2 at IN on tick 12; on tick 20 its hand (still 2) moves to OUT =
     (31.3, 30.4) (outside the tile by more than the margin). Expected: exactly one set-off, at tick 18 (the
     last check that found it inside, as B's), position IN.
   B keeps its check (no pickup position: the old `MOVED` rule).

Acceptance: `tools/run-tests.sh` passes (all suites), including the new checks. The live check (the
planner's): with the bridge from this branch, the bulk inserter in the logistics scene sends one set-off
to the drop per load.

## BD10: Rotate mid-drag turns the belt towards the cursor

Goal: while a belt drag is held, rotate and reverse-rotate both turn the head belt towards the side of
the line the cursor is on, and the drag goes on along the new direction towards the cursor (as it does
already on the next frame). A second press turns it again by the same rule. Ghost drags follow the same
rules (they already have no reach limit).

The user's rule (2026-12-07): "Pressing R or shift R while holding the build key while building a belt
causes the belt to turn at its currently built to location, and instantly build (or ghost if shift is
held) towards the cursor location in that direction up to the build distance limit if not ghost";
earlier: "pressing the rotate key should intuitively work in the direction of the mouse ... a second
press of the rotate key further rotates the belt in the direction of the cursor".

Context: `client/crates/app/src/belt_drag.rs` (`BeltDrag`, `turn`, `advance`, the tests, e.g.
`turning_then_advancing_goes_along_the_new_line`; directions 0 north, 1 east, 2 south, 3 west, +1 is
clockwise), `client/crates/app/src/game.rs` (`turn_belt_drag` at ~714, `rotate_hand` at ~773,
`drag_belts`), `client/crates/app/src/hand.rs` (`Hand::dir` in 16ths, `rotate`, `build_dir`),
`client/crates/app/src/main.rs` (the rotate loop at ~507: today `rotate_hand` first, then
`turn_belt_drag` from the hand's new direction; and ~795, where the held drag advances to the
preview's tile each frame).

Files: `belt_drag.rs`, `game.rs`, `main.rs`.

Interfaces:
```rust
// belt_drag.rs
/// The direction a rotate key turns the drag to: of the two directions across the line, the one
/// on the cursor's side of it (`cursor` a tile); with the cursor on the line, clockwise for rotate,
/// anticlockwise for `reverse`. None at an underground exit (it can't turn).
pub fn turn_towards(&self, cursor: [i64; 2], reverse: bool) -> Option<u8>;

// game.rs
/// Rotate or reverse-rotate mid-drag with belts in the hand: the drag and the hand turn towards the
/// cursor's tile (`turn_towards`); returns the build that turns the head belt. None when the hand
/// holds no transport belt or the head can't turn (then nothing changes, the hand included).
pub fn turn_belt_drag(&mut self, drag: &mut BeltDrag, cursor: [i64; 2], reverse: bool, super_forced: bool) -> Option<Command>;
```

Steps:
1. `turn_towards`: `right = STEP[(dir + 1) % 4]`; `side = (cursor - head) . right`; `side > 0` ->
   `(dir + 1) % 4`, `side < 0` -> `(dir + 3) % 4`, `side == 0` -> `(dir + 3) % 4` if `reverse` else
   `(dir + 1) % 4`. None when `head_exit`. (Use the same `STEP` table `advance` uses.)
2. `turn_belt_drag`: when the hand holds an item whose entity is a `transport-belt`: `d =
   drag.turn_towards(cursor, reverse)?`; `drag.turn(d)?`; set the hand's direction to `d * 4` (16ths;
   add a small `Hand::set_dir(&mut self, dir: u8)` if there's no setter); return the build of the head
   belt as now. The key's own rotation is not applied in this case.
3. `main.rs` rotate loop: when `controls.belt_drag` is Some, the hand holds belts, and there is a
   preview, call `turn_belt_drag(drag, preview tile, reverse, super_forced)` (preview tile = floor of the
   preview position, as at ~795) instead of `rotate_hand`; send its command if any. Otherwise (no drag,
   or the hand holds something else) as today: `rotate_hand`, or rotate the hovered entity with an empty
   hand. A turn that returns None (an underground exit) leaves the hand unchanged.
4. Tests (`belt_drag.rs`): east drag (dir 1) with head [5, 0]: cursor [7, -3] -> 0 (north) for both
   `reverse` false and true; cursor [7, 2] -> 2 (south) for both; cursor [9, 0] -> 2 for rotate, 0 for
   reverse; after turning north at [5, 0], cursor [8, -3] -> 1 (east) (the second press turns it again
   towards the cursor); head on an exit -> None. Then: east drag to [2, 0], `turn_towards([4, -3], false)`
   = 0, `turn(0)` gives `Belt { [2, 0], 0 }`, and `advance([4, -3], ...)` builds [2, -1], [2, -2],
   [2, -3] (the cursor projected on the new line).
   A game-level test of `turn_belt_drag` only if `Game` is already constructed in tests elsewhere;
   don't build new scaffolding for it.

Out of scope: drags of undergrounds or splitters; the preview drawing; anything about how the next
frame's `advance` works.

Acceptance: the tests above; `cargo test --workspace`, clippy, fmt clean. The behaviour: look.py
`play-build`, the drag-and-rotate step (the planner updates it).

# Play-test fixes for building, round 4 (look.py play-build, 2026-12-07 18:25)

The user's verdict (fail, look/20261207-182551): the bulk inserter still swings 3 times per load;
Shift+R mid-drag should build ghosts even within reach.

Measured (live dump, bridge db7cede): the bulk hand picks its 3rd item at tick 397. No pick follows
for 6 ticks, so the collect's timeout (`max(2, t_pd/2)`) ends it with a set-off back-dated to 397.
The hand is still at its pickup, so syncs follow at 409 (hand exactly at the pickup position
-66.5,-73.5) and 421 (-67.512,-73.617: chasing an item along the belt, 0.51 outside the pickup tile,
which IS3's tile rule also takes as a set-off). It drops at 430. Each sync snaps the client's hand
back, which shows as 3 quick swings. The hand picks at the pickup position and chases items along
the belt, at right angles to the pickup->drop line. The user's choice (2026-12-07): a hand has left
only once it has moved towards the drop.

Shift+R: `turn_belt_drag` (game.rs ~737) takes the ghost flag from the preview (the build key's mode
at its press) and ignores Shift at the turn. The user's rule (2026-12-07): "when holding the build key
down Shift does not affect rotation AT ALL, but only whether ghosts are placed". Of the choices, the
user picked this one: only the turn's own builds (the turned head belt and the belts laid at once
towards the cursor) are ghosts, and the rest of the drag goes on as the build key says.

## IS4 (bridge): A collect ends when the hand moves towards the drop

Goal: for a client that gets set-offs (`so`), a bulk or stack hand whose pickup position is known
counts as having left only once it has moved more than 1/4 tile from its pickup position towards its
drop. Its collect has no timeout. Hands without a known pickup position, and clients without `so`,
behave exactly as before.

Context: `/home/jim/repos/Unleashed-Bridge/mod/scripts/inserters.lua`: `PICKUP_MARGIN` and `MOVED`
(~line 74), `check_idle_leg`'s `collect` branch (~line 626), `collect_leave`, `describe` setting
`st.ppx, st.ppy, st.dpx, st.dpy` (~line 261). `tests/world/14_inserter_set_off.py`: `hand_inserter`
(with `pickup`, the drop is `(x - 3, y)`), the H, J and K inserters (~line 146).

Files: `mod/scripts/inserters.lua`, `tests/world/14_inserter_set_off.py`.

Steps:
1. Replace `PICKUP_MARGIN` with `TOWARDS_DROP = 64 / 256` (tiles). Comment: a hand taking from a belt
   picks at its pickup position and chases items along the belt, across the pickup->drop line; it has
   left once it is more than this far from its pickup position towards its drop.
2. In the `collect` branch, when `set_offs_wanted()` and `st.ppx` is set: `ux, uy = st.dpx - st.ppx,
   st.dpy - st.ppy`, `len = sqrt(ux^2 + uy^2)`; `along = ((px - st.ppx) * ux + (py - st.ppy) * uy) / len`
   (if `len == 0`, `along = 0`); left when `along > TOWARDS_DROP`. When left:
   `collect_leave(st, now, st.collect_checked or st.collect_from)` as now. Else `st.collect_checked = now`.
3. In that same case (`so` and `st.ppx` set) the collect has no timeout: skip the `now - st.collect_from
   >= max(2, t_pd/2)` branch and `schedule(st, now + O.chase)`. The `CODE_MORE` branch stays as it is.
4. When `st.ppx` is nil, or without `so`: unchanged (the `MOVED` rule and the timeout). B, C, G and S
   in the test keep their checks unchanged.
5. Tests: replace H, J and K (and `IN`, `CHASE`, `OUT`, `IN_K`, `OUT_K`, the comment above them) with
   the cases below. All use `pickup=PICK = (30.5, 30.5)` and `y=30.5`, so each drop is due west of the
   pickup (`(x - 3, 30.5)`). Use x = 27.5, 26.5 and 25.5 for H, J and K. Plan ticks are counted as in
   `run_plan`. Checks run every `O.chase` (2) ticks from a pick, so a hand moved on tick 20 is seen
   on tick 20, and its last check still collecting was tick 18.
   - H (chases along the belt, out of the tile): holds 1 at PICK on tick 10; on tick 12 still 1 at
     ALONG = (30.5, 31.3) (0.3 outside the tile, across the line); holds 2 at ALONG on tick 14; on tick
     20 its hand (still 2) moves to (30.0, 31.3) (0.5 towards the drop). Expected: exactly one set-off
     (kind 7) in the run, at tick 18, count 2, c 1, position ALONG (where it was at its last pick).
   - J (waits long, then leaves): holds 1 at PICK on tick 10, 2 at PICK on tick 12; on tick 60 its hand
     (still 2) moves to (30.1, 30.5) (0.4 towards the drop). Expected: exactly one set-off, at tick 58,
     count 2, position PICK (no timeout ended it earlier).
   - K (moves away from the drop, then a little towards it, then leaves): holds 1 at PICK on tick 10,
     2 at PICK on tick 12; tick 20 to (30.9, 30.5) (0.4 away from the drop); tick 30 to (30.35, 30.5)
     (0.15 towards it, under 1/4); tick 40 to (30.2, 30.5) (0.3 towards it). Expected: exactly one
     set-off, at tick 38, count 2, position PICK.
   Run 80 ticks. Each case's comment says in a line what it shows.

Acceptance: `tools/run-tests.sh` passes (all suites), including the new checks. The live check (the
planner's): with the bridge from this branch, the bulk inserter in the logistics scene sends one
set-off to the drop per load and no syncs while it collects.

## BD11: Shift at a mid-drag rotate makes the turn's builds ghosts

Goal: while a belt drag is held, rotate and reverse-rotate turn the head belt the same way (Shift
does not change the rotation), and the turn builds at once: the turned head belt and the belts
towards the cursor along the new line. Those builds are ghosts when Shift is held at the key press
(or the drag is a ghost drag already), whatever the reach. After the turn, the drag goes on as the
build key's mode says (real belts for a normal build).

Context: `client/crates/app/src/game.rs` (`turn_belt_drag` ~723, `drag_belts` ~685, `drag_spot`
~660: a ghost has no reach limit), `client/crates/app/src/belt_drag.rs` (`advance`, `turn`,
`turn_towards`, `belts_left` / `limit_belts`, the tests), `client/crates/app/src/main.rs` (the rotate
loop in `hand_keys` ~507 with its `mods`, the frame code ~587-605: `game.player_pose(ticks)`,
`build_with_hand`).

Files: `belt_drag.rs`, `game.rs`, `main.rs`.

Interfaces:
```rust
// belt_drag.rs
/// `advance` without the real-belt limit: for ghosts, which use up no belts (`belts_left` is
/// neither checked nor counted down).
pub fn advance_ghosts(&mut self, cursor: [i64; 2], spot: impl Fn([i64; 2]) -> Spot, under: Option<Under>) -> Vec<Step>;

// game.rs
/// Rotate or reverse-rotate mid-drag with belts in the hand: the drag and the hand turn towards the
/// cursor's tile, and the turn builds at once: the head belt turned, then the belts along the new
/// line towards the cursor (`drag_belts`). `ghost`: the turn's builds are ghosts. Empty when the hand
/// holds no transport belt or the head can't turn (then nothing changes, the hand included).
pub fn turn_belt_drag(&mut self, drag: &mut BeltDrag, cursor: [i64; 2], me: Option<[f64; 2]>, ghost: bool, super_forced: bool) -> Vec<Command>;
```

Steps:
1. `advance_ghosts`: take `belts_left` out (`let kept = self.belts_left.take()`), run `advance`, put it
   back. Test: a drag with `limit_belts(1)` lays 3 belts with `advance_ghosts`, then a following
   `advance` further on lays exactly 1.
2. `drag_belts`: when `p.ghost`, use `advance_ghosts` instead of `advance` (a ghost drag has no limit
   set anyway, so nothing changes for it).
3. `turn_belt_drag`: `dir = drag.turn_towards(cursor, false)` (Shift does not change the rotation, so
   `reverse` is not used mid-drag; `turn_towards` keeps its parameter and its tests); `drag.turn(dir)`;
   either None -> empty. `hand.set_dir(dir * 4)`; the first command is the head belt's build with
   `ghost`. Then, with a preview (`self.preview`), clone it, set the clone's `ghost = ghost`, and append
   `self.drag_belts(drag, &clone, cursor, me, super_forced)`. No preview: only the head build.
4. `main.rs`: `ghost = mods.shift || preview is a ghost`. `me` is the character's position, as
   `build_with_hand` gets it (`game.player_pose(ticks)`, ~587). If `ticks`/the pose isn't available in
   `hand_keys`, record the turn there (a small `Option<bool>` "turn pending, ghost" in `Controls`,
   only when the drag and belt conditions hold) and apply it in the frame code just before
   `build_with_hand`, with the same preview and pose. Send every command returned. Rotating with no
   drag is unchanged.
5. The next frame's `build_with_hand` needs no change: the drag's head is already at the cursor's
   projection, so it builds nothing more until the cursor moves on, then builds as the mode says.
6. Tests: `belt_drag.rs` as in step 1. A game-level test only if `Game` is already constructed in
   tests elsewhere; don't build new scaffolding for it.

Out of scope: drags of undergrounds or splitters; the preview drawing; what Shift does outside a drag.

Acceptance: the test above; `cargo test --workspace`, clippy, fmt clean. The behaviour: look.py
`play-build`, the drag-and-rotate step (the planner updates it).

## IS5 (bridge): A collect ends when the hand passes its pickup tile's drop-side edge

Measured (live, bridge 2efe739, play-build scene, about 4500 ticks): with IS4's rule the bulk
inserter at -67,-73 swings once per load (82 of 82). Three other bulk inserters still send two
set-offs to the drop: -53,-71 on 53 of 54 loads, -49,-87 on 19 of 79, -49,-86 on 17 of 81. The hand
picks anywhere in its pickup tile. Measured from the tile's centre towards the drop, picks reach 0.50
(the tile's edge) and once 0.54, often as the hand comes back in from the drop. Example, -49,-86:
picks at +0.25, then +0.5, then +0.29 before it swings. IS4's 1/4 tile ends the collect at the second
pick, and a pick that comes after that is a second set-off. The user's choice (2026-12-07): the hand
has left once it is past the pickup tile's drop-side edge by more than 1/8 tile.

Goal: in `check_idle_leg`'s collect branch (with `so` and a known pickup position), `along` is
measured from the pickup tile's centre, and the hand has left when `along > 0.5 + PAST_EDGE`, with
`PAST_EDGE = 32 / 256`. Everything else in IS4 stays: the direction is pickup->drop, there is no
timeout, and the back-dating is unchanged.

Files: `/home/jim/repos/Unleashed-Bridge/mod/scripts/inserters.lua`,
`tests/world/14_inserter_set_off.py`.

Steps:
1. Replace `TOWARDS_DROP` with `PAST_EDGE = 32 / 256`. Comment: a hand taking from a belt picks
   anywhere in its pickup tile, up to the tile's edge on the drop side (measured live: at most 0.54
   from the centre), and chases items along the belt. It has left once it is past that edge by more
   than this.
2. The tile's centre is `cx, cy = math.floor(st.ppx) + 0.5, math.floor(st.ppy) + 0.5`. The direction
   is unchanged, `ux, uy = st.dpx - st.ppx, st.dpy - st.ppy` (len 0 -> along 0). Then
   `along = ((px - cx) * ux + (py - cy) * uy) / len`, and the hand has left when `along > 0.5 + PAST_EDGE`.
   Update the comment at the check.
3. Tests: in the H, J and K cases (PICK = (30.5, 30.5) is the tile's centre, and the drop is due
   west), only change these positions:
   - H's leave on tick 20 becomes (29.7, 31.3) (0.8 towards the drop). Expected as before: one
     set-off at 18, count 2, position ALONG.
   - J's leave on tick 60 becomes (29.8, 30.5) (0.7). Expected as before: one at 58, count 2, PICK.
   - K: tick 20 at (30.9, 30.5) as before. Tick 30 changes from a move to a third pick at the tile's
     drop-side edge: `hold(K, 3, EDGE)` with EDGE = (30.0, 30.5) (0.5 towards the drop). Tick 40 moves
     the hand (still 3) to (29.75, 30.5) (0.75). Expected: exactly one set-off, at tick 38, count 3,
     position EDGE. This is the case IS4 got wrong.
   Update each case's comment. A to G and S stay unchanged.

Acceptance: `tools/run-tests.sh` passes (all suites). With the old IS4 rule, the new K case fails.
The live check (the planner's): every bulk inserter in the play-build scene sends one set-off to the
drop per load.
