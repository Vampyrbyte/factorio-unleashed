# Factorio Unleashed — Plan

Re-render Factorio's world in a separate native client, decoupled from the 60 UPS
simulation, so it can run at the display's refresh rate (target: 240 Hz @ 2560×1440)
while looking like the stock 2D renderer.

License: **GPL-3.0** for the whole project (both repos).

## Constraints (verified against Factorio 2.1.25, API v6)

- Mods can't touch the renderer, and FPS is capped at UPS (60). The world has to be
  re-rendered outside the game.
- **Transport:** `--enable-lua-udp <port>` + `helpers.send_udp` / `helpers.recv_udp` /
  `on_udp_packet_received`.
  - It is **localhost only**, so the client must run on the same machine as a
    Factorio instance, or behind a relay.
- **Graphics definitions:**
  - The runtime API exposes no sprite or file paths.
  - They're only available in the data stage, or offline via `factorio --dump-data`
    (the complete `data.raw` as JSON for the active mod set).
- **Reference screenshots:** `game.take_screenshot` does nothing when headless, so
  they need a graphical instance.
- **What the API exposes for visual state:**
  - Not exposed: animation frame/phase. Per-entity counters can't be read.
  - Not exposed: the game's RNG state for visual effects.
  - Exposed: `status`, `crafting_progress`, `orientation`, `graphics_variation`,
    `tree_stage_index`/`tree_color_index`/`tree_gray_stage_index`,
    `cliff_orientation`, `draw_data`.
- **Bridge cost:** the bridge's Lua runs inside the deterministic sim, so its cost
  directly reduces UPS.
- **Wube assets:** read from the user's install at runtime and never redistributed.
  GPL covers our code, not their art.

## Repositories

Both repos are owned by the user's personal GitHub account and public, which the
GPL requires for anything distributed.

| Repo | Contents | Local path |
|---|---|---|
| `factorio-unleashed` | Rust client, scenes mod, reference/diff tooling, tester agent, this plan | `~/repos/Factorio-Unleashed` |
| `unleashed-bridge` | Our fork of Zenith's bridge mod + its tests/protocol docs | `~/repos/Unleashed-Bridge` |

The repos are linked through the **protocol version**:
- **Bridge repo:** owns `docs/PROTOCOL.md`, our extensions included, and tags its
  releases.
- **Client repo:** its `protocol` crate states the bridge version range it supports,
  and the handshake rejects anything outside it.
- **Dev setup:** the bridge repo is symlinked into `~/factorio/mods/`
  (Factorio loads unpacked mod folders).
- **CI:** fetches a tagged bridge release.

## The bridge fork

**Basis:** `Zenith-3D-Team/Zenith`, `mod/factorio-3d-bridge` (v0.3.0 @ `e91eec2`,
2026-11-25). It has 84 Lua scripts, ~43k lines, and covers:
- **Transport:** reliable UDP with multiple clients.
- **World:** chunk/entity streaming.
- **Moving things:** belt streaming + belt sim hints, inserters, movers, robots,
  trains, spiders.
- **Cost control:** per-tick budget/LOD/rate governor.
- **Play and UI:** puppet character + input commands, UI/state services, Space Age
  surfaces.

### Respecting upstream

- Zenith accepts no PRs or feature requests, so we send none.
- **Bug reports** go to Zenith's tracker, but only for bugs that also reproduce in
  unmodified upstream.
- **Compliance:**
  - Stay GPL-3.0 and keep the `LICENSE` and copyright notices
    ("Copyright (c) 2026 Zenith contributors").
  - Add our own notice.
  - Keep a `NOTICE`/changelog that states the fork's origin and that we modified it,
    with dates (GPL §5a).
- **Branding:**
  - Don't ship Zenith branding: replace `graphics/zenith-gear.png` and the thumbnail
    with our own art.
  - Don't present the fork as Zenith; say "based on Zenith".

### How the fork is built (keeps upstream merges cheap)

1. **Filtered history, not a whole-repo fork.** *(Done 2026-11-26.)*
   - `git filter-repo` keeps only the bridge-relevant paths and maps them onto our own
     layout. The mapping is `tools/upstream-paths.txt`:

     ```
     mod/                 ← mod/factorio-3d-bridge/   (the mod; the only part that ships)
     tests/               ← tools/mod_tests/          (bridge_world/ → world/, bridge_harness.py → harness.py)
     tools/protocol.py    ← tools/protocol.py
     tools/mock_server/   ← tools/mock_*.py, tools/test_mock_*.py
     tools/live/          ← tools/live/, live_check.py, rcon.py, factorio_install.py
     docs/PROTOCOL.md     ← docs/PROTOCOL.md
     docs/zenith-changelog.txt ← the mod's changelog.txt (ours is a new mod/changelog.txt)
     LICENSE
     ```
   - A second pass (`tools/upstream-exclude.txt`) removes Zenith's gear icon and
     thumbnail from **all history**. They're the third-party artist's work and not GPL.
   - This leaves out the Godot client, the non-GPL branding/model packs, and Zenith's
     project-wide LICENSING/CREDITS. Our `NOTICE.md` carries the attribution.
   - Filtering is deterministic, so re-filtering a newer upstream produces the same
     commit IDs for shared history. Upstream changes then come in with a normal
     `git merge`.
   - Scripted as `tools/sync-upstream.sh`. Verified: a second run reports "Already up
     to date".
   - Zenith's tags are kept as `upstream/vX.Y.Z`. Our releases use our own semver,
     starting at 0.1.0 (`vX.Y.Z`).
   - **Adopting upstream is always opt-in.**
     - `sync-upstream.sh` only refreshes a read-only `upstream` branch. It never
       touches `main`, and nothing runs automatically (no CI or bot sync).
     - Every adoption is a deliberate, reviewed change on a branch. We read the
       upstream diff, then either merge a chosen upstream commit (taking everything
       up to it) or cherry-pick individual commits.
     - If we skip a change, it stays skipped. After a merge, unwanted parts are
       reverted in the same change, with the reason noted.
     - `UPSTREAM.md` records the upstream revision we're based on, what we adopted,
       and what we declined and why.
     - We may never adopt upstream changes again. The fork must stand on its own.
2. **Identity changes kept to a minimum.** *(Done.)*
   - `info.json` `name` → `unleashed-bridge`, plus title, description, author, and
     placeholder thumbnail/icon.
   - Player-visible text (locale) says Unleashed, not Zenith.
   - Leave internal identifiers (`storage.f3d`, `f3d-*` settings, the `zenith` remote
     interface, prototype names) alone, to avoid merge conflicts everywhere.
   - **Later decision:** what the in-game "Show in Unleashed" button and launcher dialog
     actually do. Zenith's flow launches Zenith.exe and edits Steam launch options; ours
     doesn't exist yet. The text is neutral for now.
   - Since those names collide, declare `"! factorio-3d-bridge"` in `dependencies`.
     The two mods can't be enabled together.
3. **Our code in our own files.**
   - New modules go in `scripts/u2d_*.lua`.
   - Hook lines in upstream files are kept to a minimum, each tagged `-- unleashed:`.
   - The protocol additions go in a reserved range: binary frame kinds ≥ 0xC0, and
     JSON types prefixed `u.`. They're documented in their own section of
     PROTOCOL.md.
4. **Keep upstream's tests green** (`tools/run-tests.sh`: 8 offline suites, ~255k
   checks, via lupa) and add tests for ours. Run `tools/live/live_check.py` against
   `~/factorio`.
   - Some live checks still call Zenith's Godot client (pipeline prediction, rail
     extension tables). They need porting or dropping when we first run live checks.
   - `tests/fixtures/wire_frames.json` holds reference datagrams. The Rust protocol
     crate must decode them identically.
5. **Pruning (later, only if it pays off):** turn off features a 2D client never uses
   with settings, not deletions, so merges stay clean.

### First additions for 2D

- **Exact variants:** `graphics_variation` and tree stage/colour/gray indices in
  entity records.
- **Working state:** start/stop transitions sent when they happen, not sampled every
  30 ticks.
- **Mod drawings:** mirror `LuaRendering` objects (create/change/destroy).
- **Viewport-shaped focus:** stream the 2D view's rectangle, with a zoom-aware
  radius, instead of a 3D camera radius.
- **Retuning:** revisit LOD/distance thresholds for a top-down 2D camera.

## Architecture

```
Factorio (headless or graphical, 60 UPS, unmodified)
 └─ unleashed-bridge (fork)  ──UDP: world, movers, belts, UI, 2D extras──►┐
                                                                         ▼
                                      Unleashed client (Rust + wgpu)
                                       • protocol client
                                       • world model + predictors
                                       • asset compiler: data-raw dump → graphics IR → atlases
                                       • 2D renderer (Factorio's layers/passes)
                                       • effects sim (particles/smoke, game-matched distributions)
                                       • camera / input / GUI / audio
```

### Presentation first: tick-exact world, display-rate camera

The first goal is to get presentation right. Motion prediction comes later (Phase 2).

- **The world is drawn exactly as of the latest complete tick.**
  - Entities, belts, inserters and animations show the state Factorio had at tick N.
    Nothing is extrapolated.
  - Factorio's own animations only advance per tick, so frame = f(tick) is already
    exact for them.
- **Tick-consistent snapshots.** Updates for tick N can arrive in several
  datagrams/parts. They're buffered and applied all at once at the tick boundary, so a
  frame never shows half of one tick and half of another.
- **The camera is ours and runs at display rate.**
  - **Free camera:** pan with keyboard, mouse drag or edge scroll, and zoom at the
    display's refresh rate.
  - **Smoothness:** most of the screen is static (terrain, buildings), and it pans
    perfectly smoothly at 240 Hz. Moving things (belt items, the player) still step
    at 60 Hz relative to it. That's expected until Phase 2.
  - **Follow mode:** tracks a chosen player by smoothing only the camera *target*
    (critically damped spring). Entities themselves aren't predicted.
  - **Pixel snapping:** the camera position is snapped to whole physical pixels at the
    current zoom. Sprites stay crisp and stable as in Factorio, without sub-pixel
    shimmer on edges and shadows. At 240 Hz the rounding is invisible during a pan.
  - **Zoom:** Factorio's zoom steps and limits, with the transition animated at
    display rate.
- **Streaming ahead of the camera.**
  - The bridge focus is the viewport plus a margin that grows with pan speed and zoom,
    so fast pans don't reveal unloaded chunks.
  - Unloaded areas show the map's black "uncharted" fill, as Factorio does, never
    garbage.
- **Render cost:**
  - Static layers (tiles, decoratives, static entity sprites) are batched per chunk
    and only rebuilt when that chunk changes. A pan is then mostly a camera-matrix
    change.
  - Caching never changes the output. The cached path must match the uncached path in
    tier-1 diffs.
- **Panning tests (tester agent):**
  - Scripted pans at constant speed, timed against `wp_presentation` timestamps.
  - Check that on-screen displacement per presented frame is constant (no judder).
  - Check that frame times are consistent at 60/144/240 Hz.
  - Check that there are no dropped frames.

### Later (Phase 2): motion prediction

Once presentation is right, the client renders "now" by extrapolating from the
latest tick and blending corrections in. No fixed one-tick buffer.

| Thing | Bridge sends | Client does |
|---|---|---|
| Camera / player | position, walk dir | local prediction + reconciliation |
| Belts | lane contents / sim hints | local belt sim |
| Inserters | hands | known rotation speed |
| Trains / cars / robots / spiders | movers, schedules | extrapolate + blend |
| Machine animations | working transitions | frame = f(time, speed) while working |
| Static world | chunks + events + variations | nothing to predict |

## Fidelity

**Goal:** what the game *would plausibly produce*. Where the game's output is fully
determined by data we can read, match it exactly. Where it depends on internal
counters or RNG we can't read, generate our own using the same rules.

1. **Pixel-exact** (diffed against `take_screenshot`): static entity sprites and
   variants, layering/draw order, shadows, lighting/daytime, wires, rails, alt-mode
   overlays. Scenes are frozen with idle machines.
2. **Behaviour-exact:**
   - Animations use the correct frames, rate, start/stop timing, and
     `animation_speed`.
   - Per-entity phase offsets are generated the way the game does when that's known,
     otherwise randomised the same way.
   - Mover positions are within a tolerance.
3. **Same random rules:** smoke, particles, fire, explosions, sparks, and the
   flicker of lights and fire.
   - **Same inputs:** they use the prototype's own parameters (counts, speeds,
     lifetimes, spread, fade, variation weights) from the dump and the same trigger
     points.
   - **Same distributions:** ranges and probability shapes match the game's, so a
     side-by-side looks like two runs of the same game.
   - **Tested statistically:** compare colour/coverage histograms and temporal stats
     over many frames against captures of the real game, not single pixels.

**To research early:**
- **Tile variants:** chosen in-engine by position and probability weights. If we can
  reproduce the selection exactly (checked against screenshots), tiles move to tier 1.
  Otherwise they're tier 3, with the same weights.
  - **Result (2026-11-27): tier 3.** The game's choice can be recovered from
    screenshots (`tools/capture/variants.py`), but it comes from the engine's own
    randomness, which screenshots can't reveal. See "Phase 1 progress".
  - **Decision (2026-11-28):** the aim is plausible, not the game's exact layout. A
    simple rule that looks right is enough; no further tuning against screenshots.
- **Decorative variants:** same question. The positions are readable, but the picture
  index may not be. Same stance: plausible first.

## Designing for Space Age and arbitrary mods (base game first)

Rule: **nothing is keyed on prototype name. Everything is keyed on prototype type
and driven by the dumped data.**

1. **Mod-set-aware asset pipeline:**
   - Run `--dump-data` with the user's exact mod list and settings.
   - Cache the result, keyed on a hash of the game version, mods and settings.
   - Resolve `__modname__/path` against `data/` and `mods/` (zipped or unpacked).
2. **Graphics IR:**
   - A compiler converts every Factorio graphics shape into one internal form:
     Sprite/SpriteVariations/Animation/RotatedAnimation/4Way/layers/stripes/
     WorkingVisualisations, tint, shadow/glow/light, blend modes, runtime tint.
   - Effect prototypes (particles, smoke, explosions, trivial-smoke) are compiled
     the same way, with their random parameters.
3. **One renderer module per prototype type.**
   - Every type falls back to drawing the prototype's icon at its collision box.
   - Type coverage is a tracked metric.
4. **Surfaces from day one:** per-surface lighting/daytime, platforms, planet
   effects, quality overlays, elevated rails.
5. **Mod-drawn visuals:** `LuaRendering` mirroring (bridge addition). Mod GUIs come
   through the bridge's `mod_gui` streaming and are drawn from the dumped GUI styles.

## Display and presentation

These are first-class requirements from Phase 0, not polish. The whole point of the
project is presenting at the display's real refresh rate.

**Linux: Wayland only.** No X11 or XWayland path on our side.
- Build winit with only its `wayland` feature.
- The Factorio host window may itself run under XWayland, but that's the game's
  business and doesn't affect us.
- The dev machine runs KDE Plasma (KWin) on Wayland and offers `wp_presentation`,
  `wp_tearing_control_manager_v1`, `wp_fractional_scale_manager_v1`,
  `wp_fifo_manager_v1` and `wp_viewporter`.

- **Window modes:**
  - windowed (resizable)
  - fullscreen (`xdg_toplevel.set_fullscreen` on a chosen output)
  - Wayland has no exclusive fullscreen, and clients can't change an output's video
    mode. That's done in the compositor's display settings. The compositor scans out a
    fullscreen surface directly when it can, so latency matches exclusive fullscreen.
  - Switching modes at runtime must not reload assets.
- **Resolutions and refresh rates:**
  - The output's mode (resolution + refresh) is whatever the compositor has set. We
    read it, show it, and adapt live when it changes.
  - Refresh rate is detected per output from the reported mode, and confirmed from
    `wp_presentation` feedback (the actual refresh interval).
  - **Render resolution** is our setting: native or scaled (e.g. 50–100%). It's
    upscaled to the surface via `wp_viewporter` or our own pass. Window size and render
    resolution are independent.
  - On other OSes later, real video-mode selection and exclusive fullscreen can be
    added behind the same settings model.
- **Multiple monitors:**
  - Choose the target monitor.
  - Remember it per configuration.
  - Handle moving between monitors with different DPI or refresh rate (e.g. this
    machine's 2560×1440@240 + 3072×1728@60).
- **HiDPI:**
  - Fractional scaling via `wp_fractional_scale_v1`, rendering at physical pixels.
  - UI scale and world zoom are separate. Zoom matches Factorio's zoom steps and
    pixel-snapping so sprites stay crisp.
- **Frame pacing:**
  - Present mode is selectable: vsync (Fifo), low-latency (Mailbox), and uncapped
    (Immediate). Immediate means tearing, which needs `wp_tearing_control_v1` and
    the compositor's permission.
  - Optional FPS cap.
  - VRR (FreeSync/G-Sync, "Adaptive Sync" in KWin) is the compositor's job. We stay
    inside its range and don't fight it.
  - **Timing:**
    - The predictor uses `wp_presentation` feedback (when frames actually reach the
      screen) to aim each frame at its real display time, not a frame count. Motion
      stays correct at any refresh rate or with variable frame times.
    - If wgpu/winit don't expose presentation feedback directly, a small Wayland side
      channel (wayland-client) on the same surface provides it.
- **Tests:**
  - The tester agent checks mode switching and frame pacing at 60/144/240 Hz,
    windowed vs fullscreen.
  - It checks that offscreen renders are resolution-independent, apart from intended
    scale differences.

## Client stack: Rust + wgpu (portable later)

- **Platforms:** Rust plus wgpu (DX12/Vulkan/Metal/GL), winit and cpal/kira cover
  Windows, macOS and Linux on x86_64 and ARM64.
- **Linux backend:** Wayland + Vulkan only. No X11 code to write, test or support.
- **Keep abstract now:**
  - texture compression (BC7 / ASTC)
  - GPU limits (queried, never hard-coded)
  - present mode
  - per-OS paths and Factorio launch
- **Limiting factor:** where Factorio itself runs, because UDP is localhost only.

## Testing: dedicated tester agent

The tester is a Claude Code subagent at `.claude/agents/factorio-tester.md` (Sonnet:
the runs are repetitive, so they go to a cheaper model). It drives `tools/capture/`:

- **`capture.py`:** one view. A separate Factorio instance with the bridge and the
  `unleashed-capture` mod paints test scenes (`--scene`) and takes `take_screenshot` of the
  view; the client's `--offscreen` render of the same view is compared with it.
- **`harness.py`:** every case in `cases.json` in one session, scored against a baseline, with a
  `report.html`. `baseline.json` is for a client on a GPU, `baseline-software.json` for one on software
  Vulkan; the harness picks by the renderer the client logs.
- **Same tick, at noon:** both tools freeze the surface at noon (or `--daytime`) and take the client's
  frame and the game's screenshot of one agreed tick. The client's `--sync` says when its view is ready and
  is then told the tick. A game shot in the `on_tick` of tick S goes with the client's frame at S + 1.
- **`diff.py`:** MAE, the share of pixels off by >8 and >32, PSNR, a heatmap and a side by side.
- **`look.py`:** the human check: the game and the client live side by side, case by case
  (the player is moved to each case), with a pass/fail and note per case. For what stills
  can't show: motion, animation, camera smoothness.
- Still to come: frame-sequence checks (tier 2/3) and performance (240 Hz frame-time
  histogram, UPS with the bridge, tick→present latency).

The agent builds, runs the scenes, diffs, triages and reports with images. It
doesn't change renderer code unless asked.

## Working with agents

The work is split between a planner and seven subagents in `.claude/agents/`:

| Agent | Model | Job |
|---|---|---|
| main session (planner) | Opus | Plans, writes task briefs, makes design choices with the user, merges |
| `unleashed-coder` | Haiku | Implements one brief in its own worktree and commits there |
| `unleashed-reviewer` | Sonnet | Reviews the branch against its brief: bugs, rules, tests, quality. Read-only |
| `factorio-tester` | Sonnet | Captures and harness runs against the game. Read-only |
| `look-case-writer` | Haiku | Writes the look.py cases in `tools/capture/cases.json` from the planner's list of checks; returns the look.py command. Doesn't commit |
| `prototype-lookup` | Haiku | Answers prototype data questions (frame counts, speeds, sprite shifts…) from the cached data dump, with sources. Values only, never game code. Read-only |
| `code-scout` | Sonnet | Answers "where is X, how does it work now, what exists" for the planner: `file:line`, verbatim signatures, call paths, helpers to reuse. Read-only |
| `brief-checker` | Sonnet | Checks briefs before they go out: names and signatures exist, tests can pass under the brief's own formulas, no open choices, no file overlap between parallel briefs, project rules. Read-only |

The three read-only helpers keep the planner's context small: they do the reading and hand
back short answers, so the planner spends its turns on hypotheses, design and briefs.

**The loop for each task:** investigation (code-scout, prototype-lookup, tester captures) →
brief → brief-checker → coder (worktree) → reviewer → fixes, as a follow-up brief to the
coder → tester, when the change is visible → planner merges into `main` and updates "Phase 1
progress".

### Task briefs

Features are broken down into briefs small enough for Haiku. That means all the design
is done in the brief, and the coder only has to implement it:

- **Size:** one concern, about 1 to 3 files and a few hundred lines at most. Split
  anything bigger: data model, loader, render pass and capture scene are separate briefs.
- **No open choices:** the brief names the types, functions, signatures, file locations and
  the algorithm, including the rule to use when the game's behaviour is unknown. If the
  coder would have to pick, the planner picks.
- **Self-checking:** every brief ends with checks the coder can run itself, such as unit tests
  with expected values or a command and its expected output. Checks that need Factorio go
  to the tester afterwards.
- **Ordered:** briefs that depend on each other run one after another, with each based on
  the merged result of the one before. Independent briefs can run in parallel worktrees,
  as long as they don't touch the same files.

A brief has these parts:

```
Goal:        one sentence: what exists after this brief that didn't before.
Context:     the files to read first, and the existing helpers to reuse.
Files:       each file to create or change.
Interfaces:  exact signatures and types (Rust code), and where they're called from.
Steps:       numbered and concrete, including the algorithm and the constants.
Out of scope: what not to touch.
Acceptance:  the unit tests to add (inputs → expected results), and any command plus
             its expected output.
```

## Phase 0 results (2026-11-27)

Measured on the dev machine (RTX 3080, DP-1 2560×1440 @ 240 Hz) with vanilla 2.1.25 and the
unleashed-bridge 0.1.0 test save. Re-run with `tools/measure-bridge.sh` (headless server).

- **Presentation:** steady 240 fps under Fifo (frame interval p50 4.17 ms, p99 ≈ 4.3–4.6 ms, no
  skipped frames), with the live world, sprites and a 60 UPS game.
  - `--frame-latency 1` halves it to 120 fps on KWin; the default is 2.
- **Bridge cost:** ≈ 0.9 ms per tick with one client at zoom 1 (`/f3d-status`). `bridge`
  0.35 ms, `transport` (UDP sends) 0.30 ms; every other module is under 0.08 ms. That's about 6%
  of the 16.7 ms tick budget.
- **Latency:** datagram arrival → frame submission is 1.8–4.6 ms, i.e. under one 240 Hz frame.
  - This is after acquiring the swapchain image *before* taking in network messages. The other
    order measured 5–8 ms.
  - Display scan-out time isn't measured yet (needs `wp_presentation`).
- **Graphics:** 343/386 vanilla entity prototypes resolve to pictures (89%). The client makes its
  own data dump in 0.7 s while the game runs.

**Known issues found:**
- **Single-player modal dialog:** in a new freeplay game, the "Welcome to Factorio Freeplay" tip
  after the intro cutscene is a modal dialog. It pauses the game, and so the bridge, until the
  player presses Tab.
  - Test saves must be past it.
  - The scenes harness should build its own scenario so no dialog appears.
- **UPS stalls with a bridge client connected (resolved):** periodic multi-second stalls came from
  the dev machine's local system configuration, not from the bridge or the client. With that
  fixed, the bridge and client held 60.00 UPS for 240 s (`tools/measure-bridge.sh`).

## Phase 1 progress (2026-11-27)

**Done:**
- **Diff tool v0** (`tools/capture/`): `capture.py` runs a separate Factorio instance
  on DP-2 with the bridge and the `unleashed-capture` mod, takes the game's
  `take_screenshot` of a view and the client's `--offscreen` render of the same view,
  and `diff.py` scores them (MAE, pixels off by >8 and >32, PSNR, heatmap).
  `--game-only` and `--seed` support research shots.
- **Terrain v1:** tile `main` pictures (sizes, weights, probabilities) and
  `material_background` floors from the data dump, in per-chunk GPU instance lists.
  - At 0,0, zoom 1: MAE 39.1 → 14.6, pixels off by >32 91.9% → 13.3%. Where our
    variant matches the game's, the images match pixel for pixel.
  - The remaining error is variant choice and decoratives (not drawn yet).
- **Tile variant research** (`tools/capture/variants.py`, zoom-2 shots, seed
  20261127, tiles 0..63):
  - Recovers the game's picture at each tile by matching every one-tile cell of every
    main picture. The game's textures are DXT-compressed, so the right cell is off by
    ~3 levels on average and wrong ones by ~14. That's 61% of tiles matched; the rest
    are water (animated, not matched yet), sand-type edges and spots under decoratives.
  - **Big pictures aren't aligned to their size** and cross chunk edges (46 of 323),
    so the layout is world-wide, not per chunk. Our current aligned-block rule is
    structurally wrong.
  - Area share by size, game vs simple rules (sizes 1/2/4[/8]):
    - `sand-3`: game 0.31/0.39/0.31; row scan, smallest size first 0.27/0.34/0.40;
      aligned blocks 0.37/0.24/0.39; row scan, largest first 0.17/0.22/0.62.
    - `sand-2`: game 0.31/0.31/0.19/0.19 (small sample: 319 tiles); smallest first
      0.29/0.43/0.24/0.03.

- **Tile placement v2 (2026-11-28):** big pictures are placed by an unaligned row scan
  over each chunk (sizes smallest first, by position hash and probability), so the
  aligned-block grid is gone. Pictures stay inside their chunk: crossing chunk edges
  would make chunks depend on their neighbours' tiles, for a difference nobody would
  notice. Unit-tested on the CPU; the capture check against the game is still to do.

- **Ground transitions v1 (2026-11-28):** a higher tile spreads
  onto each lower neighbour as its own picture through a mask piece, plus an overlay
  piece for concrete and stone path (`variants.transition`).
  - Sheet layout, read from the mask sheets: white is where the higher tile shows; one
    row per direction, sides N, E, S, W; inner and outer corners NE, SE, SW, NW; U by its
    middle side; O has one row. Pieces: 4 sides O, 3 U, 2 adjacent inner corner, 2
    opposite double side (or two sides), 1 side, plus an outer corner for each corner
    touched only diagonally.
  - Skipped: same tile or merged tiles (`transition_merges_with_tile`), equal or lower
    layer, and tiles in the higher tile's `transitions[].to_tiles` (shorelines,
    out-of-map: later).
  - Sprites take an optional mask (`SPRITE_MASKED`, a second atlas region). Chunks
    rebuild when a neighbouring chunk's tiles change, since transitions reach across
    the edge.
  - `asset-report` checks every piece lies inside its sheet (39/52 vanilla tiles have
    one; none out of bounds). Unit tests cover the piece choice and chunk edges.
  - **Checked against the game** with `capture.py --scene transitions` (shapes of every
    piece; the capture mod paints them, with `correct_tiles` on, or the game draws no
    transitions for them): concrete, refined concrete, stone path and hazard concrete
    match closely; MAE 12.6 → 9.1. Known difference: across a one-tile gap between two
    grass tiles the game fills the gap, we leave a slight pinch (two side masks).
  - Tile placement v2 also checked: natural sand looks like the game's, no grid.
- **Shorelines v1 (2026-11-28):** a tile's `transitions[]` entry for a neighbour in its
  `to_tiles` (water, out-of-map) replaces its ground transition there, drawn the same
  way (mask, then the overlay, two tiles tall, hanging a tile down). 73 special
  transitions in vanilla, all pieces inside their sheets. In the scene's water row the
  shore shapes match the game's; the water itself is still the static picture (the game
  draws it lighter, with highlights, through its water shader). Not read yet:
  background layers, effect maps, `transitions_between_transitions`.

- **Game shaders (2026-11-28):** the game's own shaders are read from the user's install
  and converted at launch for wgpu (`assets::shaders`): GLSL 330 to Vulkan-style GLSL
  (version, bindings, locations, combined samplers split, texel buffers to storage
  buffers, loose uniforms gathered), then naga. Generic conversion only: nothing of the
  game's is in this repo, and its output lives in the local cache, each file with a hash of its original; a changed original is converted again.
  Each shader's interface (bindings, inputs, outputs, block members) comes out by name
  for binding. `asset-report`: 108/110 compile; the two fog shaders pass a type between
  stages that wgpu can't. Keeping up with game updates is ours to do.

- **Water v1 (2026-11-28):** water tiles are drawn by the game's own water shader pair
  (`tiles-water-effect`), loaded at launch and run by a generic runner
  (`render::game_shader`: pipeline from the reflected interface, uniforms by member name,
  vertices by attribute name). Its inputs were worked out by experiment against the
  game's screenshots (`game-shader-probe`, `capture.py --scene water --water-tick N`),
  never from the shader's code:
  - `uv` = world position / 16 tiles (matches at zoom 1 and 2; the noise needs mipmaps
    to stay smooth at zoom 0.5, as the game's does);
  - `color` = the tile's `effect_color`; the other uniforms from the `tile-effect`
    prototype by name (camelCase; colours 0-1; pairs give their first value);
  - `time` = game tick x `tick_scale` (60 ticks change the image as much as the game's);
  - the masks select a full-coverage entry; the water mask, zoom, resolution and the
    daylight values make no difference to open water.
  - Drawn in its own pass through a non-sRGB view (the shader writes display values),
    after the map colours and before the terrain, so shores and edges cover it. Time runs
    at display rate from a clock eased towards the received ticks.
  - Open water against the game: mean colour within 1 level, MAE 5.1.
- **Shorelines on the water shader (2026-11-28):**
  - The shader's `waterMaskTexture` is read per screen pixel. By experiment: green makes
    the water see-through (towards land), blue a foam band. The land tiles' shore
    `effect_map` pieces (green at the land edge fading out, blue in a band offshore) are
    drawn into a frame-sized water mask (sRGB target, max blending; read back through a
    non-sRGB view), placed like the shore overlays.
  - So the water is drawn over the terrain: near shores the land's edge pieces show
    through it, as in the game (drawn first, our shores showed the dark map colour).
  - Foam is white when `foamColor` is the colour's RGB times `foam_color_multiplier`
    (a `<name>_multiplier` field is applied to its colour generically).
  - The land's transition masks onto water also go into the water mask, as green (the
    water is see-through wherever land covers: without it, corners showed water).
  - Under each shore water cell the land's own picture is drawn; it shows where the
    effect map makes the water see-through (the game's shallows fade to sand; ours
    faded to dark water). The water tile's own picture stays under the effect too.
  - Against the game at zoom 2: a one-tile water ring MAE 14.9 → 7.0 (pixels off by
    >32: 3.5%); a straight shore fades to sand like the game's. Ours is a little greyer
    than the game's teal in very narrow water.
- **Camera v1 (2026-11-28):** every motion eases at display rate and then settles exactly,
  so a still camera is bit-for-bit still and the pixel snapping never flicks.
  - **Follow:** a critically damped spring (solved exactly per frame, so the path is the
    same at any frame rate) towards the player extrapolated from its last two tick samples
    by the animation clock, with its velocity fed forward. A running player stays centred
    (~0.08 tiles behind) and the world pans evenly between the 60 Hz samples: in a 240 Hz
    unit test with arrival jitter, the per-frame step's sd is 0.14% of the step.
  - **Zoom:** 1.1 per wheel notch, animated in log space (~100 ms), counted in notches so it
    returns exactly to where it started. Limits 0.25 to 4 (roughly the game view's; the map
    view isn't ours yet). About the cursor in free camera, about the player when following.
  - **Pan:** keys and fullscreen edge scroll at 1600 px/s with a ~100 ms ramp and glide;
    mouse drag 1:1.
  - **Frame pacing:** under vsync the camera advances by whole refresh intervals rather than
    the measured frame time, whose scheduling wobble would otherwise show as judder.
  - **Measured:** the per-second stats line gives the camera's step per frame, mean and sd,
    before and after snapping (`--auto-pan 1600` at 60 Hz: 26.67 px, sd 0.000; snapped
    sd 0.47, the 26/27 alternation).
  - Not yet: streaming margin growing with pan speed; timing against `wp_presentation`.

- **Entities v2 (2026-11-28)**, checked with `capture.py --scene entities` (a grid of
  common base entities and belt runs; full view MAE 9.35 → 8.6):
  - Belts: pieces from neighbours (turns, start and end caps, side-loading), rows from
    the animation set's `*_index` fields; south belts no longer look past the sheet
    (an animation without `line_length` has a line per direction).
  - Inserters: arm and hand drawn from the platform to the hand, resting over the
    pickup position (sprites can now be rotated). The bridge doesn't send hand
    positions yet.
  - Always-drawn parts: animation-element lists (beacons), always-drawn working
    visualisations by direction (the electric drill's body; status lights left out),
    multi-part pictures (roboport door, turrets raised on their base).
  - Runtime-tinted masks take Factorio's default player colour.
  - Known differences: the game's inserter arms bend upward where ours are straight;
    its belt starts are rounded and sit a little further back; splitters and
    underground belts lack the belt beneath them; turret masks a little olive.

- **Wires v1 (2026-11-28)**, checked with `harness.py --only wires small-wires` (the
  capture mod's `wires` scene: pole pairs at several lengths and angles; MAE 7.07 and 7.19,
  >32: 1.6% and 1.3%, mostly terrain):
  - The world keeps each entity's copper wires (`extra.w`). A wire is drawn once when either
    pole lists the other, between poles collected one chunk beyond the view.
  - Each pole's picture turns so its cross-arm lies across its wires, from its
    `connection_points`. Matches the game for level, upright, diagonal and steep pairs.
  - Wires hang down on screen by the sag measured from the game's wire picture, less when
    short, and are drawn as stretched strips of it. Their shadows hang west, in the shadow
    buffer.
  - Known differences: upright copper wires are 1 px against the game's 3 px, and level wire
    shadows 1 px against 3 px. A 1x-3x thickening by angle was tried (2026-11-29) and scored
    worse (it overshot shadows and shifted upright wires 3 px), so it was dropped. Wires
    under 8 tiles are lifted 1.5 px, which fixed small-pole wires (small-wires MAE 7.19 -> 7.05).
  - Built from task briefs (`.claude/briefs/wires.md`) by the Haiku coder, reviewed by
    the Sonnet reviewer.

- **Lighting v1 (2026-11-29)**: day and night, and lamps (`.claude/briefs/lighting.md`),
  checked with `capture.py --scene lamps --daytime D`:
  - The bridge's `sky`, `planet` and `st` are decoded; `--daytime D` (client and capture) draws a
    fixed time of day (the capture mod freezes the game's).
  - At night the frame is drawn into a night scene texture; a final pass looks each pixel up in
    the game's night colour table (`daytime_color_lookup`, `lut-night.png`, read from the install
    at runtime; the lookup shader is ours), blended in by the table's weight at that time, and
    gives way to the scene's own colour where light falls. Without a table: grey `1 - darkness`.
    By day none of it runs and frames are bit-identical.
  - Lights are added into a frame-sized buffer in display values: a lit lamp's `light` (the
    `light_medium` picture, `size` tiles across, its colour and the lamp's times `intensity`),
    its `picture_on`, and every `draw_as_light` / `draw_as_glow` layer.
  - A lamp is lit when powered (live `st`, else the `ents` hint `extra.lp`) and Always on or
    darker than the middle of its two thresholds; its colour from `st` `lc` or `extra.lc`.
  - Against the game at zoom 1: midnight MAE 7.40 (unlit ground within 1 level, blue included),
    dusk (0.35) 7.97, noon unchanged at 8.89; lamp pools within ~10 px of the game's at their
    edges. A first per-channel tint was 16.15 at midnight: the table mixes channels.
  - Cost at 2560x1440 (`--auto-pan 1600`, immediate present): ~2510 fps by day, ~2260 at night
    (~0.04 ms a frame).
  - Known differences: the game's light pools have a stepped, lighter patch at their top edge
    (the character's light: at night the game lights the player's surroundings and a cone the way they face, and the
    client doesn't yet; seen 2026-12-24); lit lamp cores ~13% larger than the game's.

- **Machines and belts v1 (2026-11-29)** (`.claude/briefs/machines.md`), checked with the capture
  mod's new `machines` scene (`harness.py`: `machines` 10.33, `steam-engine` 8.79, no baselines yet;
  no other case moved by more than 0.04 except belts, 15.20 -> 14.90):
  - Animated layers carry their frames in play order (`frame_sequence`, `run_mode`); a frame is
    `floor(progress * animation_speed)`.
  - An entity with an `energy_source` animates while its `st` state is non-zero, from its first frame
    (a stable per-machine one when first seen working, a random one for
    `animation_random_start_frame`), and is back at its first frame once it stops. Speed: the
    machine's live crafting speed from the bridge's new `u.sp` (modules and beacons included), else
    the prototype's `crafting_speed`.
  - Working visualisations by state: fire and glow (fading over 30 ticks where `fadeout`), status
    lights (working/idle colours), lights, the boiler's fire, beacons' working elements; pictures
    replaced by state (a lab's `on_animation`, accumulators charging/discharging). Recipe- and
    resource-tinted visualisations are left out.
  - Belts scroll at `speed x animation_speed_coefficient` frames per tick from the game tick, all in
    step; switched off (`st` 5) they stand at frame 0. Against the game, the phase is within a tick.
  - Known differences: no smoke or steam (effects not drawn yet); beacons' module visuals missing;
    additive layers (the boiler's fire glow) only drawn at night; the live check of machine animation
    (`look.py`) is still to do: offscreen captures draw one frame.
  - The sprite atlas grows to 4 pages of 4096x4096 for the machines scene.

- **Phase 1, the rest (2026-12-03)** (`.claude/briefs/phase1-rest.md`, branch `phase1`; plan below),
  checked with `harness.py` (no case moved by more than 0.5; new: `logistics` 10.6, `machines` 10.6,
  `steam-engine` 8.0-8.2, no baselines yet):
  - **Protocol:** the client decodes `iprotos`, `dprotos`, `dec`, `ie`, `bs`, `u.ss`, `u.md`; its hello
    asks for decoratives (`dc`, `dd` 96), the belt simulation (`bs`) and inserter events (`ie`); it sends
    `bre` re-reads. The bridge gained `u.ss` (machine statuses, 9 codes) and `u.md` (modules by slot).
  - **Belts:** the client simulates lanes itself (`app/src/belt_sim.rs`): items move by the belt rules,
    hand on by `next` or by geometry (side-loading too), hold at walls of lanes leading out, cross
    splitters (input/output priority, filter, alternating, hints), and are re-read when a drift check
    disagrees (about 5 re-reads per 40 s in the `logistics` scene). Items are drawn from it (icons 0.5
    tile, `pictures` at half scale: sizes match the game), on the ground pass under shadows; none on an
    underground's hidden lines.
  - **Inserters:** hands replayed from `ie` events round the base at the prototype's speeds, with the
    closed hand and the held item.
  - **Decoratives** at their tiles with a stable variation and jitter; **radar** dishes turn while
    working; **module visualisations** in beacon and machine slots; **status lights** take the bridge's
    status colour; **additive layers** are drawn by day (premultiplied blending, alpha 0).
  - **Machine smoke:** burner and generator smoke sources emit `trivial-smoke` puffs (`app/src/smoke.rs`),
    rising straight up (smoke colours are premultiplied; a colour stronger than its alpha, as the steam
    engine's, lightens more than it covers: 2026-12-24).
  - **Checks:** `tools/capture/pan.py` (frame intervals and camera steps while auto-panning; passes
    offline at 60 Hz); the capture mod's `logistics` scene. The offscreen view settles with a 2% sprite
    wobble (moving items).
  - **Fixes after the user's live check (wave 4):** underground belts (exit pictures, a belt under them,
    hoods over items), splitters (top patch, belts under both halves, structure over items), each item
    on one lane only (re-reads move it), inserters' picks take items off belts and their drops (`ho`)
    put them on, inserter arms bend at an elbow (two fixed-length segments), smoke drifts with the
    bridge's wind (`u.wd`) slowing by `movement_slow_down_factor` and `frequency` puffs per 106 ticks
    (measured on furnaces and boilers; a generator's own `smoke` puffs per tick: 2026-12-24), trees and rocks take the game's variation and colour index (`extra.tv`,
    `extra.tc`). `harness.py` after it: `belts` 15.20 -> 7.88, `natural` 16.67 -> 14.01, `inserters`
    15.33 -> 15.72 (arms in a different phase), the rest unchanged.
  - Known differences: tree leaves are tinted by plain multiplying (the game's tree shader blends its
    light tints differently: ours come out bluer and less red); ore under the machines scene's drills is
    sparser; the steam-engine case was once drawn at night late in a long harness session (the surface
    ran into dusk: fixed 2026-12-24 by freezing it at noon); additive glow may be brighter at night; belts and the radar flicker while their frames
    load (left as is).

## Phase 1: the rest (planned 2026-12-03)

Briefs: `.claude/briefs/phase1-rest.md`, on branch `phase1`. Everything below is in scope (chosen with
the user): decoratives, items on belts, live inserter hands, machine smoke, additive layers by day,
module visuals and status lights, radar rotation, and a pan-smoothness check.

**Decisions:**
- **Belt items from the client's own simulation** (`bs`): lanes and items as the bridge reads them,
  moved on tick by tick by the belt rules, re-read when a drift check disagrees (`bre`). Not `bi`
  positions.
- **Inserter hands replayed from events** (`ie`): each swing from its pick or drop tick at the
  prototype's rotation and extension speeds, round the base. Not `ih` samples.
- **Smoke v1 is machine smoke:** burner energy sources' and generators' `smoke`, with each
  `trivial-smoke` prototype's parameters. No event particles (mining debris etc.).
- **Machine statuses and modules** come from new bridge messages `u.ss` and `u.md`.
- Decoratives at their tile, with a stable per-position variation and jitter (plausible, not the
  game's own layout).

**Tracks and waves:**

| Track | Wave 1 (parallel) | Wave 2 | Wave 3 (drawing) |
|---|---|---|---|
| Protocol | P1: decode `iprotos`, `dprotos`, `dec`, `ie`, `bs`, `u.ss`, `u.md`; hello flags; `bre` | W1: the game takes them in | |
| Belts | BS1: simulation core (lanes, joins, side-loading, walls, reads, drift checks) | BS2: splitters, holds, hints, stacks | BI1: items on belts |
| Inserters | A2: swing data; IE1: hands from events | (W1) | IH1: hands and held items |
| Items | A1: item pictures and icons, module looks | | (BI1, IH1) |
| Decoratives | (scaffold: render layer) | (W1) | D1 |
| Smoke | SM1: smoke data | SM2: simulation | SM3: drawing |
| Machines | R1: additive layers by day; A3: module visuals, status colours; BR1 (bridge): `u.ss`, `u.md` | (W1) | MV1: modules, status lights; RD1: radar |
| Checks | PS1: pan-smoothness tool; CS1: `logistics` capture scene | | tester runs |

Wave 2 and 3 briefs are written once wave 1 is merged, against the merged code.

## Phase 2: motion prediction (planned 2026-12-05)

Briefs: `.claude/briefs/phase2.md`, on branch `phase2`. Belt items and inserter hands already run
from the client's own simulations at the display-rate animation clock (Phase 1). What still steps:
movers (`mv`, every 2+ ticks) and the player (`me`, every 2 ticks), drawn as still sprites.

**Decisions (with the user):**
- **Movers interpolated, the player extrapolated.** Other movers are drawn `p` ticks (`mv`'s period)
  behind the clock, gliding between samples: exact paths, no overshoot on turns. The player is drawn
  at the clock, extrapolated from its last samples while walking (at most 6 ticks), and a sample that
  disagrees is blended in over ~4 ticks rather than jumped to (snapping past 2 tiles).
- **Animations in the same push:** characters (idle, running, gun, mining), units (run, attack) and
  cars (body, turret), with walk cycles following the distance travelled (`distance_per_frame`).
- Not in Phase 2: spiders, trains, cargo pods, robots' looks, armour sets.

**Waves:** 1: MP1 (protocol/world fields), MO1 (motion tracks, `world::motion`), MA1 (mover poses in
the assets), CS2 (capture `movers` scene), in parallel. 2: MW1 (the game draws movers and the player
from the tracks; camera follows the predicted player), MW2 (poses and frames). 3: tester, look.py.

**Done (2026-12-05):** all waves merged into main; tester and look.py pass, `movers` baseline set.

**To do later (noted by the user):**
- Flicker for a while after loading in (start-up; also seen in Phase 1 as items switching belt sides).
- The car looks more orange than the game's, which is greyer: the colouring of its body panels (the
  mask's tint) may be too strong. The game also draws a pale dust cloud under a moving car; we draw none.

## Phase 3: playable (planned 2026-12-06)

Briefs: `.claude/briefs/phase3.md`, on branch `phase3`. The bridge already takes every input
command needed (`walk`, `mine`, `pickup`, `rotate`, `build`...), so this phase is the client's.

**Decisions (with the user):**
- **Scope:** wave by wave: walking, mining (with the cursor box), picking up and rotating first;
  then building with a minimal hand (the quickbar's slots pick the item, a ghost at the cursor).
  Other GUI waits for Phase 4.
- **Own character predicted from own input, with local collision:** it moves at once, at the
  prototype's `running_speed` times `cinfo`'s multipliers times the tile's modifier, and stops at
  or slides along what blocks it (collision boxes and masks from the data dump; cliffs later). The
  bridge's `me` is replayed forward with the inputs the game hasn't acted on yet; the difference
  is blended in, as Phase 2's corrections are.
- **Keybinds from the config the running game loaded** (`[controls]`: the user's lines, else the
  commented defaults Factorio writes there); a built-in copy of the defaults only for controls
  the file doesn't mention. Which `config.ini` is found at run time, never assumed (standalone,
  portable and Steam differ): the Factorio process holding the bridge's UDP port keeps
  `factorio-current.log` open, whose `Config path:` line names it (`Read data path:` the install).
- **The map view (`toggle-map`) is the free camera:** movement keys pan, the character stands.
- **The character played is whatever `welcome` names.**

**Waves:** 1: KB1 (keybinds), KB2 (the running game's config), PC1 (commands, `cinfo`), CO1 (collision data), WK1 (walk step and
predictor), in parallel. 2: the game's ground for the predictor, entity under the cursor, input
wiring, camera on the predicted character, cursor box. 3: building. Then tester, look.py.

**Progress (2026-12-06):** waves 1 and 2 merged into `phase3` and reviewed (KB1, KB2, PC1, CO1,
WK1; CB1, GR1, GW1, IW1). Gates don't block (they open for the character); cliffs don't yet.
New options: `--spectate` (no input, free camera; `--auto-pan` implies it), `--factorio-config`.
The client's install defaults to the running game's (its log's read-data path). Next: a live play
test (look.py: `play-walk`, `play-water`, `play-hands`: play cases print numbered steps and the
keys the client read), then wave 3 (building).

**Play test (look.py, 2026-12-06):** `play-water` passed; `play-walk` and `play-hands` failed.
Fixed (EC1, RS1, SH1-SH3, merged into `phase3`; to play again): before wave 3:
- The client ignores `add`, `upd`, `del` and `mnd`, so mined, rotated and picked-up things change
  only when their chunk is sent again. Read them.
- Walking into something that blocks: the character runs on the spot (running legs) while a move
  key is held, as the game's does.
- Secondary highlights round the selected entity, as the game draws them: an inserter's pickup and
  drop targets get a white box and its direction arrow; the poles powering the selected entity get
  a blue square. (Added to Phase 3 by the user.)

**Second play test (2026-12-06):** `play-walk` passed. Fixed on `pt2-fixes` (bridge `mining-tool`):
the controlled character came in `mv` and was drawn from that track, not its prediction (the
world drops it now); the tool swings only for ore, trees and rocks (`me` `tl`, the bridge's
`TOOL_MINED` table, to grow as tests find more); the bridge's `msg` lines go to the client's log.
Hand mining of ore, trees and rocks checked working. Mining's UI (the progress bar and such) comes
later. Then fixed on `belt-ends` (captures `belt-ends`, `belt-seams`; to look at again):
- Belts in line meeting head-on or back to back drew both caps over each other; the game draws none
  there.
- Zoomed in, a ~1 px line between belt pieces when the camera sat between pixels: a belt frame is two
  tiles wide, so pieces overlap and their rail art meets mid-frame with a hard alpha edge, which two
  half-covered pixels let the ground through. Sprites now take one texel per pixel when magnified
  (crisp, as the game's zoomed-in view), and samples stay inside their frame.
- `logistics` and `splitters` were already over their baselines on `phase3` (about 0.5 MAE; their
  scores drift that much between runs): not looked into.

**Play test passed (look.py, 2026-12-06):** `play-walk`, `play-water`, `play-hands`, `belt-ends` and
`belt-seams` all pass (the related entities' boxes are the game's white cursor box, `white-boxes`).
Next: wave 3 (building).

**Wave 3, building (briefs BD0-BD7, 2026-12-06).** Decided with the user: the hand takes a
quickbar slot's item (the bridge's `qb`; the same key again or Q empties it; Q with an empty hand
is the pipette); rotate turns the hand's entity while it holds one; flip-horizontal / -vertical flip
it (`build`'s `m`). The preview at the cursor is snapped as the bridge snaps, and **the client
checks whether it can go there** from the dump's collision boxes and masks (entities, tiles and
their buildability rules, the character, the reach from `cinfo.build`): the game's
`not_buildable` / `buildable_too_far` tints, else none; a ghost (Shift, or none left) in the ghost
tint. Plain drag building (no smart belts). Ghosts the bridge sends (`gh`) are drawn in the ghost
tint and dropped when their entity is added on their spot. Not yet: rails and rolling stock, an
underground's exit preview, mirrored previews, planet conditions and cliffs in the check.
Merged into `phase3` (ecf060f, 643 tests): BD0-BD7, each reviewed (fixes: splitter and underground
ghosts keep their belt flags; a held build key stops on a pause; a drag's ghosting is fixed at the
press). The harness shows no regression (logistics and splitters within their usual drift). Next: the
user's look.py `play-build`.

**To do later (from the user's look.py, 2026-12-06):** the shadow along the shore is too dark
(`shore` failed). The map key should open a real map view (the map picture, radar coverage,
zooming back in to the detailed view) instead of a free camera over the detailed view.

**Play-test backlog (round 11, 2026-12-12).** 38 old play cases still needed in-game confirmation. Held-item
previews were checked first with window-grab captures (`capture.py --nested --window-grab --hand ITEM --cursor
X,Y`; the game's preview is only in window.png). These match the game: belts and splitters over belts and
ghosts, inserter marks, pole areas and wires, and pump spots. Fixed and merged (briefs
`.claude/briefs/phase3-r11.md`): FA1, a held machine whose fluid boxes are off without a recipe draws no flow
arrows. OP1, a held offshore pump turns to face the water when the hand's facing doesn't fit; the order is
clockwise from the hand's (the planner's choice, since the probes had one fitting facing each). LP3, a play
case's `place` can build ghosts. The old cases are being rewritten in the current style (titles, pre-built
playgrounds, 1–2 steps), all marked "needs play test". Note: `capture.py` runs the debug client unless
`--client` is given.

### The rest of Phase 3 (planned 2026-12-24)

**Goal:** a normal vanilla session played in our window, switching to Factorio's only for what needs a menu.
The bridge already takes the commands for steps 3 and 4 (docs/PROTOCOL.md), so this is nearly all client work.

1. **Close what's open:** the look.py failures of 2026-12-24 (held pipes and heat pipes don't look as in the game, a
   rotated storage tank ghost's pipe covers are wrong), and the old surface's smoke and wind carrying over to a new one.
2. **Show what changes around you:** cliffs (drawn, and blocking walking and building: the bridge sends their
   orientation, `co`), tiles as they are laid (`tiles`), items on the ground (`gi`).
3. **Finish what the hand can do:** fast transfer first (`fast`: a factory can then be run without menus), drop
   (`drop`), laying and removing tiles (`tile`, `tile_mine`), undo and redo, copying and pasting machine settings,
   repair, planet conditions in the build check.
4. **Survive:** shooting and choosing the weapon (`shoot`, `gun`), throwing capsules and eating fish (`throw`), dying and
   respawning (`respawn`), and simple shots and hits so it can be followed.
5. **Finish:** an automatic test (`auto.py`) for every new action; the user plays about 30 minutes in our window only, and
   what gets in the way is fixed; then a PR from `phase3` into `main`.

**Decisions (with the user):**
- The steps go in this order.
- Driving waits for Phase 5: smooth driving needs its own prediction, as walking did.
- Of the known visual differences only the ghosts' brightness and shimmer are done in this phase (seen all the
  time while building). Loaders, fluid in pipe and tank windows, heat glow, shadows on open gates and the shore's
  shadow come later.
- Phase 4 has the drawn quickbar and inventory, crafting, machine windows, blueprints and planners, and the real map view.
  Phase 5 has trains, rails and full combat effects; clouds are Phase 6.

## Phase 4: the interface (planned 2026-12-25)

Goal: play without Factorio's own window for the everyday things: the quickbar and inventory, crafting, machine
windows, blueprints and planners, the map. Work goes on the `phase4` branch, which starts from everything of phase 3
that waits for the user's play test; fixes from that test go to `phase3` and are merged into `phase4`.

**What is there already (checked 2026-12-25):**
- The bridge streams nearly all of it: every inventory slot (`slots`), the quickbar (`qb`), recipes, what can be
  crafted and the queue (`recipes`, `craftable`, `cq`), technologies (`techs`), the open machine (`gui`), blueprints
  (`bp`, `bpl`, `clip`), the map (`chart`, `tags`), and takes the commands for them (`move`, `xfer`, `sort`, `craft`,
  `open`, `set_recipe`, `blueprint`, `decon`, `upgrade`, `copy`, `paste`, `map`...). The client reads only
  the quickbar and the main inventory so far.
- The look is data: the prototype dump has the game's 591 interface styles, its fonts and `utility-sprites`; the
  pictures and fonts are in the install. Measured in the game at scale 1: slots are 40 pixels, ten to a row, for the
  quickbar, the inventory and the recipes alike.
- Names and descriptions: `factorio --dump-prototype-locale` writes them for the mods in use, in the game's language.

**Rules for the whole phase:**
- Styles, pictures, fonts and words are read from the install and the dumps at run time, never copied into the repo.
- Windows show what the bridge says, never a guess. A click may show its effect at once only where the hand already
  works that way (the item count in the hand); everything else follows the game's answer.
- Plausible, not pixel-perfect: the right styles, sizes and order of things; our own simple layout code.
- What a click does is measured in the game (left, right, Shift, Ctrl) before it is built.
- Clicks and keys go to the window under the mouse first, to the world only when no window takes them.
- Every new action gets an automatic case, and every window a picture beside the game's for the user.

**Steps, one PR or a few each:**
1. **The base:** panels, slots, buttons, text and item icons drawn on the graphics card from the game's styles (stretched
   nine-part pictures, a sheet of letters and one of icons), interface scale, tooltips, clicks and hover. First used for
   the **quickbar**: its rows, counts, greyed items you have none of, the page buttons, picking with the mouse, and setting and
   clearing slots. The death screen moves onto it.
2. **Inventory and crafting:** the character window (E): slots with every click the game has, sorting, filters, the
   guns, ammo and armour, trash; the item in the hand beside the mouse; the recipe list with its groups, counts and
   tooltips, crafting 1, 5 or all, the queue and cancelling; search.
3. **Chests and machines:** open what is under the mouse; chest, furnace, assembling machine (with the recipe chooser),
   lab, drill, boiler, inserter filters, splitter priorities, turret and car; modules; progress, status and power.
   Train, circuit and logistic windows come after these, by how often they are met.
4. **Blueprints and planners:** copy, cut and paste; deconstruct and upgrade areas; making, placing, turning and flipping
   blueprints; books, the library (read only first) and exchange strings; the shortcut bar that starts them.
5. **The map:** the real map view on M with zoom from the world into the map, the minimap, tags, and
   building ghosts and marking from it. Then the research screen and alerts.
6. **Factorio hidden, and its own undo (added 2026-12-27; Linux only):** our client starts Factorio without a window to
   see, then undo and redo become the game's own: what the bridge builds and mines is on the player's undo list, and our undo and
   redo keys are passed to the hidden game. Tested in a hidden game: it undid and redid building, floors, ghosts, mining, rotating,
   marks, upgrades and pasted settings from that list. To solve: a drag must count as one undo (the bridge's builds are one item
   each), and floors taken up aren't recorded. To test: rails, wires, modules, blueprints. The bridge's own history stays
   for a character without a player (a server nobody is connected to, a second client).
7. **Finish:** the gaps in the automatic tests; the user plays an hour without Factorio's window; a PR into `main`.

**Not in this phase:** driving and trains' schedules beyond opening them (phase 5), Space Age's screens, mods' own
windows (`mgui`), settings and menus, chat, statistics windows (candidates for after step 7).

## Phases

0. **Fork + spike:**
   - Create `unleashed-bridge` via filtered history and do the identity changes. The
     upstream tests must pass.
   - Rust client handshakes and decodes `welcome`/`protos`/`chunk`/`ents`/`mv`.
   - Draw entities with real sprites from the dump, as of the latest tick, with a free
     camera panning at 240 FPS.
   - Window/fullscreen modes, output selection, render resolution and present mode
     from the start.
   - Measure latency and UPS cost.
1. **Spectator viewer: presentation** (first milestone):
   - Base game, tick-exact: terrain + transitions, static entities, belts, inserters,
     machine animations, shadows, lighting, wires, decoratives, basic
     smoke/particles.
   - Smooth camera: free pan/zoom and follow mode, pixel-snapped, at display rate.
   - Bridge 2D additions v1.
   - Tester agent + scene harness: tier-1 diffs and pan-smoothness checks.
2. **Motion prediction:** inter-tick prediction for the player, belts, inserters,
   movers and animations (see "Later (Phase 2)").
3. **Playable:** input through the bridge's puppet commands, with local
   player prediction.
4. **GUI:** draw from the bridge's UI streams + dumped GUI styles.
5. **Breadth:** trains, combat + effects, `LuaRendering`, Space Age surfaces,
   mod compatibility pass.
6. **Polish:** audio, multiplayer, settings, relay, other OS builds.

## Client repo layout

```
client/                   Rust workspace
  crates/protocol/        bridge wire protocol (incl. u.* extensions)
  crates/assets/          dump → graphics IR → atlases (+ cache)
  crates/world/           world model + predictors
  crates/effects/         particle/smoke sim with game-matched distributions
  crates/render/          wgpu renderer
  crates/app/             winit app, camera, input; --offscreen
tools/                    scenes mod, reference capture, diff, launch scripts
.claude/agents/           factorio-tester, unleashed-coder, unleashed-reviewer
LICENSE                   GPL-3.0
PLAN.md
```

## Decisions

- **Repos:** `factorio-unleashed` + `unleashed-bridge`, both under the user's
  GitHub account, GPL-3.0.
- **Bridge layout:** mod in `mod/`, tests in `tests/`, tools in `tools/`. It's our own
  structure; Zenith's paths are mapped onto it by the filter.
- **Bridge versioning:** own semver from 0.1.0; Zenith's tags kept as `upstream/v*`.
- **Bridge identifiers:** player-visible text renamed; internal `f3d`/`zenith`
  identifiers kept for merge-friendliness.
- **Git/GitHub:** commit locally at checkpoints; both repos public on GitHub
  (Vampyrbyte), pushed at checkpoints.
- **Bridge art:** generated placeholders for now; real art later.
- **Development mod set (for now):** vanilla only. The test install runs `base` +
  `unleashed-bridge`, with Space Age, Quality, Elevated Rails and Recycler disabled.
  This only keeps early work simple; the goal is unchanged, and the client must support
  any and all mods. The data-driven design ("Designing for Space Age and arbitrary
  mods") applies from the first line of code: nothing may assume the vanilla
  prototype set.
- **Bridge history:** filtered upstream history. Adopting upstream is opt-in and
  selective (see "Adopting upstream is always opt-in").
- **Linux display:** Wayland only; no X11/XWayland support in the client.
- **Order of work:** presentation first. Phase 1 renders the world tick-exact with
  a display-rate camera. Inter-tick motion prediction waits until Phase 2.
- **Phase 1 host:** a windowed graphical Factorio hosts the game, and our client runs
  as a separate window. Our own window still supports every display mode from
  "Display and presentation".
- **Phase 1 order:** terrain first (tile variants, material backgrounds, transitions),
  alongside a minimal diff tool, then the rest of Phase 1.
- **Terrain on the GPU:** per-chunk instance lists of tile and transition sprites, drawn
  from the atlas every frame and rebuilt only when a chunk changes. No baked chunk
  textures: they'd need re-baking per zoom to stay pixel-exact.
- **Reference captures (`tools/capture`):** a separate Factorio instance (own config and
  write directory) with the bridge and the `unleashed-capture` mod, windowed on DP-2,
  takes `take_screenshot` of a view; the client draws the same view with
  `--offscreen`; `diff.py` scores them. The test Factorio runs on X11 (XWayland),
  where its display index is honoured. The client itself stays Wayland-only, and
  offscreen it uses no display at all.
