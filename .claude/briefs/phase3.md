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
