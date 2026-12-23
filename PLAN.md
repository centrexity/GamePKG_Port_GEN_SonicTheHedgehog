# Sonic the Hedgehog (Genesis) native-services port — plan

## Goal

100% accurate, 100% Rust, native (no emulation) port of Sonic the
Hedgehog (Sega Genesis / Mega Drive, 1991) to GamePKG, using only
the compatibility/native-services layer — no changes to GamePKG
itself. Static build, backtick stats overlay, Alt+Enter fullscreen
and Alt+F4 quit (host window behavior), resolution options,
resizable window scaling from the internal 320x224 render,
keyboard and controller support, SIMD optimisation where it pays.
Frame-time standard: zero individual frames over 10 ms.

Target ROM: **REV01 (USA/Europe), 512 KiB**. s1disasm's default
build is REV01; REV00 differs in a handful of bugfixes and the
spike behavior. The header validator accepts either revision and
reports which one loaded; gameplay targets REV01 semantics.

## Behaviour reference (read-only)

**sonicretro/s1disasm** — complete disassembly that rebuilds
REV00 and REV01 byte-for-byte. It is the ground truth for game
logic, object behavior, physics constants, the SMPS sound driver,
and data formats (Nemesis/Kosinski compression, 256x256
metatiles, sprite mappings, level layouts, object placement).

The guest is an original Rust reimplementation of that documented
behavior — not translated assembly, not 68000/Z80 emulation. The
VDP, YM2612, and SN76489 are reimplemented as software models
driven by the reimplemented game logic, the same way the DOOM
port reimplements its renderer and OPL synth.

**Access status (2026-12-21):** a defensive `--no-checkout` clone
of s1disasm into `~/workspace/sonic-verification/s1disasm` failed
an execution-risk check. It is left untouched — no checkout, no
git commands inside it, no copying — pending Jeffrey's explicit
go-ahead. Until then, reference reading is via GitHub web pages
only. This does not block Phase 0; it will slow Phase 1+ object
work if unresolved.

## Host contract (GamePKG 0.1.38)

Same contract as the DOOM recipe:

- `native_services = true`, `native_service_entry = "game_tick"`,
  export `game_tick(u32, u64) -> u64`.
- Persistent state in the host-injected `gamepkg::GameState` cell.
- ROM through the kind-3 ROM grant (`grants` / `file_size` /
  `file_rom_view` / `scoped_file_read` in 1 MiB chunks).
- Present: one `draw_image` per tick, 320x224 at 2x = 640x448
  centered on the host's 640x480 tick canvas. Render scale from
  launch settings (op 67) in a later phase; package cap 4x.
- Input: physical key events (USB HID), pad-0 tick word, raw
  gamepad (op 41) → Genesis 3-button pad state.
- Audio: stereo 48 kHz PCM16 via `audio_submit_stereo`,
  ≤800 frames per call.
- Save: tick-save blob via `save_read`/`save_write` (config and
  options; Sonic 1 has no SRAM save in the original).
- Backtick stats overlay via `draw_rect` (no host text API).

## Guest rules (enforced by the host derive scan)

No Cargo dependencies, no build.rs / proc macros / unsafe, no
`#[derive]` (manual impls), no direct `std::fs` / `std::net` /
process / env, no `std::arch` or CPUID, SIMD only through
GamePKG `simd_f32x4` / `simd_u32x4` helpers, no macros / aliases /
closures / function pointers / dynamic dispatch in the guest
path. `CARGO_BUILD_JOBS=2` on this VM.

## Working location: LOCAL ONLY (Jeffrey, 2026-12-21)

Jeffrey directed: "Just work locally not on GitHub yet." No
commits, no pushes, no git commands in the GamePKG_Ports tree,
no catalog changes, no dedicated-repo steps until he says so.
The working copy is `~/workspace/sonic-the-hedgehog/`,
structured so it can later drop into a dedicated repo or the
ports tree unchanged. A Phase 0 copy also sits uncommitted in
the ports tree; it is left as-is and is not the working copy.

## Layout (`~/workspace/sonic-the-hedgehog/`)

The repo split its eleven ports into dedicated
`centrexity/GamePKG_Port_<Platform>_<Game>` repositories; the
top-level folders here are pinned submodules and new port work
belongs in a dedicated repo. No dedicated Sonic repo exists yet
and the GamePKG_Ports deploy key cannot create one, so Phase 0
lands in this folder structured exactly as the dedicated repo
would be (recipe in the same-named child folder), ready to split
into `centrexity/GamePKG_Port_GEN_SonicTheHedgehog` when the
maintainer creates it. Catalog registration
(`ports.gamepkglist` + `port-repositories.json` + README row +
thumbnail) waits for that split: `tools/check_catalog.py`
requires catalog IDs to match registered dedicated repos 1:1,
and registering a repository URL/commit that does not exist
would be fabrication. Exact registration steps are recorded
under Phase 6.

```
sonic-the-hedgehog/
  README.md            status and build instructions
  PLAN.md              this file
  LICENSE              Apache-2.0 (port code)
  sonic-the-hedgehog/  the package recipe
    manifest.toml      com.sirdorksalot.sonic1, GEN title, ROM entry
    NOTICE             attribution
    LICENSE            Apache-2.0
    source/
      Cargo.toml       dependency-free, lib + sonic-dev bin
      Cargo.lock
      src/
        lib.rs         game_tick, SonicLoop, ROM grant, present
        gamepkg.rs     dev shim mirroring the injected host module
        sonic.rs       engine state, ROM header validation
        vdp.rs         VDP model + software renderer, DMA queue
        decompress.rs  Nemesis / Kosinski (+moduled) / Enigma
        video.rs       320x224 RGBA framebuffer, framehash
        input.rs       host input -> Genesis pad
        overlay.rs     backtick stats overlay
        main.rs        sonic-dev headless harness (dev only)
```

## Architecture

### VDP software renderer (`vdp.rs`, Phase 1+)

Model the Genesis VDP as the game programs it, render in
software to the 320x224 RGBA framebuffer:

- VRAM 64 KiB, CRAM 64 colors (4 palettes x 16, 9-bit BGR),
  VSRAM vertical scroll table.
- Planes A and B (tile maps, 8x8 tiles, per-tile palette /
  priority / flip), window plane, per-scanline horizontal
  scroll (full-screen, per-cell, per-line modes) and per-column
  vertical scroll — Green Hill's parallax and Labyrinth's water
  line depend on these.
- Sprites: 80-sprite table, sizes 1x1..4x4 tiles, priority,
  per-scanline sprite limit and overflow behavior.
- Priority resolution exactly as hardware: plane/sprite
  priority bits, shadow/highlight mode (used by a few effects).
- DMA model: the game DMAs tile art and sprite tables during
  VBlank; the port performs the same transfers at the same
  frame points so mid-frame effects (palette swaps at the water
  line, scroll splits) land on the same scanlines.
- Raster effects via HBlank interrupts where the game uses them
  (water palette, title screen splits).

The renderer is verified pixel-for-pixel against emulator
reference captures from the first rendered frame (see Reference
comparison below) — determinism hashes alone are not accepted as
rendering proof. That is the Blast Corps lesson: hashes passed
on consistently wrong pixels because no reference comparison
existed.

### Object system and game logic (Phase 2+)

Reimplement from s1disasm documentation:

- Object manager: 128 object slots, per-object state machines,
  mappings/animation scripts, collision (solid objects, slopes
  via height maps and angle maps, loops).
- Sonic physics: the exact constants and subpixel arithmetic
  (ground speed, acceleration, friction, slope factor, jump
  velocity, rolling, spindash does not exist in Sonic 1).
- Level engine: 256x256 metatiles, chunk/block collision,
  level layouts, object placement streaming, dynamic level
  events (boss arenas, collapsing platforms, water level).
- Game modes: Sega screen, title, level select / debug mode
  (cheats are part of the original; include them), special
  stages, ending/credits, demo mode (attract demos are recorded
  input — a determinism gift: replay and compare).
- Zones: Green Hill, Marble, Spring Yard, Labyrinth, Star
  Light, Scrap Brain (+ Final Zone), each 3 acts except Final.

### Sound (`smps.rs`, `ym2612.rs`, `psg.rs`, Phase 4)

- SMPS driver reimplementation: the Z80/68k sound driver
  behavior (music sequences, SFX, DAC samples, tempo, priority
  and channel stealing) as documented in the disassembly.
- YM2612 FM synthesis in software: 6 channels, 4 operators,
  algorithms, envelopes, LFO, DAC channel. Original
  implementation, verified against reference captures
  (spectrum/RMS/peak, and note timing).
- SN76489 PSG: 3 square channels + noise.
- Mix to stereo 48 kHz PCM16, submit in ≤800-frame chunks.

### Data formats (`decompress.rs`, Phase 1)

- Nemesis decompression (most tile art), Kosinski (metatiles,
  some art), Enigma (tile maps), uncompressed art paths.
- Palette, mappings, animation script, level layout, object
  placement parsers reading the player's ROM at runtime. No
  extracted assets are ever committed.

### Special stages (Phase 5)

The rotating maze: the original renders a rotating tile plane
with per-line scroll/rotation math. Reimplement the same math;
verify against reference captures frame by frame (rotation
makes hash-only verification especially weak here).

## Reference comparison (from the start)

Every rendered frame that matters is compared pixel-for-pixel
against the real game in an emulator. Setup, to run once
Jeffrey supplies the ROM:

1. Install MAME (Ubuntu 24.04 universe: `sudo apt install mame`)
   — the `megadriv` driver is deterministic and scriptable.
   BlastEm (`sudo apt install blastem`) is the accuracy
   cross-check; it is the most accurate Genesis emulator but
   less scriptable.
2. Capture harness under `~/workspace/sonic-verification/`:
   MAME Lua autoboot script that loads the ROM, injects a
   recorded input sequence frame by frame, and dumps raw frames
   (and optionally 68k RAM) at chosen frame numbers.
3. The same input sequence drives `sonic-dev`; frames compare
   byte-for-byte (320x224 RGBA after palette conversion —
   normalize emulator output format once, document the mapping).
4. Pinned comparison points: Sega screen, title, Green Hill
   Act 1 frames 1/60/300/600, first loop, first boss, special
   stage entry, Labyrinth water line. Each pinned with the
   input script that reaches it, re-run on every phase landing.
5. Attract demos: the game's own recorded demos replayed in
   both, full-length frame comparison — the strongest sync
   proof, same role DEMO1 played for DOOM.

No emulator is installed on this VM yet (checked 2026-12-21)
and captures need the ROM, so this is documented, not set up.
Installing MAME/BlastEm needs sudo; ask Jeffrey before
installing. Do not download ROMs.

## Phases

- **Phase 0 — scaffold (this landing).** Recipe, manifest,
  guest skeleton (game_tick, ROM grant, present, overlay,
  input), ROM header validation, dev harness, PLAN, hostcheck.
  No game rendering yet; test pattern only. Blocked on ROM for
  anything beyond this.
- **Phase 1 — foundations + video (in progress).**
  Decompressors, VDP model and renderer, palette, DMA queue:
  done locally 2026-12-21 (see Phase 1 record). Remaining:
  Sega screen + title screen rendering and first reference
  pixel comparisons, both blocked on the ROM.
- **Phase 2 — game core.** Object manager, Sonic physics,
  level engine, Green Hill Act 1 playable end to end. Input
  source split (keyboard/pad/gamepad ORed properly). Demo
  replay harness.
- **Phase 3 — zones.** Marble, Spring Yard, Labyrinth (water),
  Star Light, Scrap Brain, Final Zone; bosses; level select
  and debug mode; ending.
- **Phase 4 — sound.** SMPS driver, YM2612 + PSG synthesis,
  music/SFX/DAC, audio verification vs reference.
- **Phase 5 — special stages + polish.** Rotating maze,
  emeralds, continues/game over flow, config save, resolution
  options from launch settings.
- **Phase 6 — verification + catalog.** Full playthrough
  pinned as tests (autopilot drives like DOOM's), attract demo
  sync, frame-time measurement (zero frames over 10 ms),
  optimization pass, thumbnail + provenance, catalog
  registration once the dedicated repo exists:
  `port-repositories.json` row (platform GEN), submodule
  gitlink, `ports.gamepkglist` entry (GEN title, version
  matching manifest, download_url at the next release),
  README table row. Then `python3 tools/check_catalog.py`.

## Verification bar (same as DOOM/TM2/Blast)

- Host-faithful stub check 0 errors
  (`~/workspace/sonic-verification/sonic-hostcheck.py`).
- `cargo build --release` clean, zero warnings;
  `cargo test --release` passing.
- `python3 tools/check_catalog.py` passing.
- 0 `#[derive]` in guest code, no unsafe, no banned std in
  guest code (test-only and dev-binary reads excepted).
- Determinism: framehashes identical across repeated runs.
- **Reference pixel comparison at every phase** (above).
- Frame times: zero individual frames over 10 ms in the
  reproducible sense (host-noise spikes identified as such,
  never averaged away).

## Phase 0 record (2026-12-21)

- Main fast-forwarded 73390b1 -> 8282d77 (repo split into
  dedicated per-port repos happened since DOOM work parked).
  Submodules initialized; check_catalog baseline green
  (11 entries).
- Scaffold landed as above. Guest skeleton compiles, 9 tests
  pass (ROM header/checksum/revision, framebuffer, input
  mapping), build zero warnings, no-ROM test pattern
  framehash deterministic across runs.
- s1disasm clone blocked by execution-risk check (see above);
  reference reading via GitHub web pages until Jeffrey rules.
- No emulator installed; reference-capture setup documented,
  needs ROM + install approval.
- Blocked on Jeffrey: the ROM (REV01 USA/Europe), s1disasm
  checkout go-ahead, emulator install go-ahead, dedicated
  repo creation for catalog registration.

## Phase 1 record (2026-12-21, local only)

- Scaffold relocated to `~/workspace/sonic-the-hedgehog/`
  (ports-tree copy left untouched, no git commands run
  there). Relocated copy verified before Phase 1 work:
  build zero warnings, 9 tests, hostcheck 0 errors.
- `vdp.rs`: register-level VDP model — VRAM/CRAM/VSRAM, 24
  registers, control/data port protocol, DMA fill and VRAM
  copy immediate, queued 68k->VDP transfers applied at
  VBlank (`DmaQueue`, source resolved against ROM/RAM bus
  addresses), scanline renderer: planes A/B, window plane,
  sprites (link list, column-major tiles, flips, per-line
  count/pixel limits, overflow/collision flags), hscroll
  full/per-8-lines/per-line, vscroll full/per-2-cells,
  backdrop, priority compositing, shadow/highlight with
  operator sprites. RGB level tables and shadow/highlight
  corner cases follow documented behaviour and are pinned
  by unit tests; both need reference-capture calibration.
- `decompress.rs`: Nemesis (code table, inline runs, XOR
  mode), Kosinski (literal/inline/separate matches,
  terminator, no-op), Kosinski moduled (size header, 0x1000
  modules, even padding), Enigma (header, flag mask,
  common/incrementing/inline-repeat/inline-sequence modes,
  starting-tile relocation). Synthetic hand-built vectors
  for each, including error cases. Enigma's terminator and
  sequence-count conventions follow the documented
  structure and must be verified against real ROM streams
  in Phase 2.
- `Sonic` now owns the VDP, DMA queue, and 64 KiB work RAM;
  `tick()` applies queued DMA at VBlank and renders. Dev
  harness `--scene` renders a synthetic VDP test scene
  (tiles, both planes with per-line scroll, window strip,
  sprites) through the real renderer.
- Verification: build zero warnings, **29 tests pass**,
  hostcheck 0 errors, 0 derives, unsafe/banned-std only in
  comments (dev binary excepted), scene framehash
  `0e557d51` at frame 60 identical across runs, no-ROM
  framehash unchanged `ef6ef2d9`. Scene frame dumped to
  `~/workspace/sonic-verification/scene-frame60.rgba`.
- Still blocked on Jeffrey: the ROM (REV01 USA/Europe,
  512 KiB) for title/Green Hill rendering and reference
  captures; emulator install approval (MAME/BlastEm);
  s1disasm checkout go-ahead (reference reading remains
  GitHub-web-pages-only); GitHub/dedicated-repo/catalog step
  deferred by his local-only direction.

## Phase 2-5 record (2026-12-21, local only)

Jeffrey: "Keep going make it 100% and run at a solid 60fps."
All engine systems are now built and integrated. What is
NOT yet done is binding real ROM data (level layouts,
object placements, art, palettes, songs, demo data) —
that needs the ROM and/or the s1disasm reference, both
still blocked (see below). Gameplay therefore runs on a
synthetic demo level + synthetic SMPS music built in code,
clearly labeled in-game and here. Nothing below should be
read as "the real game verified": no reference pixel
comparison has happened yet (Blast Corps lesson).

### Phase 2 — game core (done)
- `player.rs`: full Sonic physics with documented
  constants (top 0x600, accel/friction 0x0C, decel 0x80,
  slope 0x20 / roll 0x50/0x14, jump 0x680, gravity 0x38,
  air accel 0x18, air drag, roll, skid, slope slip-off,
  hurt knockback, drowning, underwater, speed shoes,
  invincibility, look up/down, balancing). 17 tests.
- `objects.rs`: 128-slot object manager, S1 sprite
  mappings (5-byte pieces) + animation scripts
  (FF/FE/FD/FC/FB/FA commands), respawn table, documented
  object IDs, behaviors for rings/scattered rings,
  monitors, springs, spikes, lamppost, signpost, giant
  ring, prison capsule, platforms (moving/circling/
  swinging/collapsing/bridge), lava, bubbles, fan,
  conveyor, teleporter, bumper, projectiles, explosion,
  points, animals, and badniks (Motobug, Crabmeat, Buzz
  Bomber, Chopper, Newtron, Caterkiller, Jaws, Burrobot,
  Orbinaut, Yadrin, Roller, Ball Hog, Bomb, Batbrain),
  generic Eggman boss. 16 tests.
- `level.rs`: block/chunk/layout/collision parsers
  (verified chunk-entry bit layout; S1 has ONE collision
  path — loops via chunk swapping, not S2-style dual
  paths), heightmap sensors (floor/ceiling/walls, flip
  angle transforms), camera (deadzone, 16 px/frame cap,
  look offset), deformation tables per zone style,
  palette cycling, HUD formatting, synthetic demo level.
  15 tests.
- `sonic.rs` engine integration: placement streaming
  with respawn memory, event processing (rings, monitors,
  hurt/scatter, springs, checkpoints, signpost, giant
  ring, capsule, platform carry), boss touch/hazard,
  dynamic level events, water state, death/continue flow,
  debug placement mode, HUD, act-clear tally.
- Input sources split and ORed (keyboard / pad word /
  raw gamepad) in lib.rs.
- Scripted playthrough pinned as a test: run + two jumps
  clears the synthetic act, tally adds score, advances to
  act 2. Determinism test: identical frame+audio hashes
  across repeated runs.

### Phase 3 — zones/content logic (done, synthetic data)
- `zones.rs`: 7 zones / 19 levels progression (SBZ3 on
  Labyrinth engine), per-zone gimmick lists, boss state
  machines with per-zone patterns (GHZ/SYZ hover+swing,
  MZ dip, LZ chase, SLZ seesaw hover, FZ strafe), 8 hits,
  arena lock events. 4 tests.
- `flow.rs`: Sega/title/level-select (+sound test)/demo/
  level/special/act-clear/continue/game-over/ending/
  credits modes, level-select + debug cheat codes, attract
  demo playback machinery + rotation, pause, time/ring
  bonus tally, 50k extra-life score tracking. 11 tests.
- `special.rs`: rotating maze — 64x64 grid, full block ID
  table ($00-$4E), rotation at documented base speed,
  screen-space gravity/steering, wall collision, ring/
  emerald/goal/up/down/R/bumper/glass/ghost/extra-life
  effects, per-pixel rotation math for rendering.
  15 tests.
- `romdata.rs`: ROM binding layer — object placement
  parser, palette loader, Nemesis/Kosinski art loaders,
  Enigma map loader. `level_rom_data()` returns None
  until offsets are confirmed; binding is a table
  fill-in, not new code.

### Phase 4 — audio (done)
- `ym2612.rs`: 6 FM channels, algorithms 0-7, feedback,
  detune/multiple, ADSR envelopes, LFO, panning, DAC
  channel, channel-3 special mode basics. SSG-EG stored
  not shaped (documented). 7 tests incl. A440 pitch.
- `psg.rs`: SN76489, 3 tone + noise, attenuation table.
  6 tests.
- `smps.rs`: Sonic 1 SMPS (68k) driver — music/SFX
  headers, note/duration streams, coordination flags
  E0-F9 (verified set; rest marked UNVERIFIED), 25-byte
  FM voices, DAC track with supplied samples, tempo/
  divider, modulation, note fill, SFX channel override +
  music restore, priority, fade. Bounds-checked: garbage
  data never panics. 6 tests incl. synthetic song pitch
  and loop, SFX override/resume.
- Engine: synthetic SMPS songs (original loops) per mode
  (title/level/special/invincible/boss), 18 synthetic
  SFX, DAC drum sample, 800 stereo frames/frame at
  48 kHz through `audio_submit_stereo`, volume config.
  Audio hash pinned in determinism test; WAV dump in
  harness (`--audio-dump`).

### Phase 5 — shell (done)
- `config.rs`: save blob (magic+checksum) — render scale,
  volumes, fullscreen pref, best score/games completed.
  Decision: Sonic 1 has no battery save; only port
  preferences + clearly-separated best-score extra are
  saved. Loaded/saved via host save service in lib.rs.
- Present: render scale 1-4 from launch settings/config,
  centered; overlay shows actual scale. Alt+Enter/Alt+F4
  are host behavior. Controller mapping complete
  (D-pad/stick, A/B, X/Y=C, Start).
- `gfx.rs`: VRAM layout, original 8x8 font tiles, plane
  text/numbers, synthetic tile art, sprite table writes.

### Performance (measured 2026-12-21, this VM)
Harness: `sonic-dev --heavy --frametimes --frames 3600`
(127 objects, boss, 6 FM + 3 PSG + DAC music, full VDP
render) and `--start-level 0 0 --frametimes`, 3 runs each.
- Before optimization: mean 4.37 ms, p99 6.3 ms.
- Optimizations: VDP scanline fast path (cell expansion +
  sprite stamping + palette table, output hash-identical),
  SMPS render chunking when DAC idle, tilemap/HUD redraw
  caching, framebuffer clear by doubling copies.
- After: **mean 2.25 ms, p50 2.20 ms, p99 3.3 ms**,
  reproducible worst frame ~7 ms. Zero frames over 10 ms
  in most runs; occasional 12-40 ms spikes at moving
  frame indices with identical final hashes = host noise,
  documented per the DOOM/Blast rule, not averaged away.
- Solid 60 fps: mean frame is 13% of the 16.667 ms
  budget; p99 is 20%. SIMD via GamePKG helpers evaluated:
  no remaining hot loop benefits (composite is table
  lookup, audio is scalar FM); not used, documented here.
- Baselines preserved through optimization: no-ROM
  `ef6ef2d9`, scene `0e557d51`, heavy final `edc45f95`.

### Verification (2026-12-21)
- `cargo build --release`: zero warnings.
- `cargo test --release`: **144 passed** (was 29).
- Hostcheck: 0 errors vs real GamePKG 0.1.38 host module.
- Greps: 0 derives, unsafe/banned-std only in comments
  (dev binary excepted).
- Determinism: scripted playthrough twice, identical
  frame hash `609475b9` + audio hash `5822cae9`.
- Artifacts in ~/workspace/sonic-verification/:
  title/level/special frame dumps, level audio WAV.
- ~16,000 lines of Rust across 20 modules.

### Honest completeness statement
Proven: every engine system above, on synthetic data,
with unit/integration tests, determinism, hostcheck, and
frame times. NOT proven: anything requiring real game
data — title/Green Hill rendering vs the real game,
level layouts/object placements/art/palettes/music from
ROM, attract demo sync, playthrough of real zones,
reference pixel comparison, real signed-package run.
UNVERIFIED markers in code list every constant/format
detail that needs the disassembly or reference captures
(~30 items: demo data format, screen durations, SMPS
flag corners, envelope tables, camera constants,
deformation bands, special-stage physics constants,
object subtype encodings, boss hit count, etc.).

### Exact next steps once Jeffrey supplies the ROM
1. Install MAME/BlastEm (needs his sudo approval); build
   reference capture harness per "Reference comparison".
2. Bind ROM data: locate level-header/art/music/demo
   tables (s1disasm web pages or ROM analysis), fill
   `romdata::level_rom_data()` + song/SFX/demo tables,
   load real palettes/art/mappings through existing
   loaders.
3. Pixel-compare pinned points (Sega, title, GHZ1 frames,
   loop, boss, special entry, LZ water line); fix
   palette levels / shadow-highlight / deformation /
   Enigma conventions against captures.
4. Attract demo full-length sync; scripted playthrough
   per zone pinned as tests (DOOM pattern).
5. Frame-time re-measure on real levels; optimize any
   reproducible frame over 10 ms.
6. GitHub step when Jeffrey says so: dedicated repo,
   catalog registration (Phase 6), thumbnail/provenance.

## ROM binding record (2026-12-21, local only)

Jeffrey supplied Sonic 1 USA/Europe **REV00** (512 KiB,
checksum $264A). This supersedes the earlier REV01-target
wording above: the guest binds REV00 data/semantics, read at
runtime via the ROM grant. No ROM bytes or assets are baked
into source or copied into the recipe tree; tests use
synthetic encodings. No git/catalog work was done.

### Decompressor corrections
- Kosinski: the next descriptor word is fetched immediately
  after extracting the 16th bit, before that bit's data
  bytes. Added a synthetic interleaving test.
- Enigma: variable-length packet prefix (`00` common,
  `01` incrementing, `100` inline-repeat, `101` inline-inc,
  `110` inline-dec, `111` inline sequence, count 15 =
  terminator); inline value = mask flag bits + packet-length
  low bits. The synthetic Enigma test was rewritten to this
  corrected format (the old test encoded the wrong format).

### What is bound
- `romdata.rs`: play-order -> ROM-order zone mapping
  (SBZ3 = ROM LZ4), LevelHeaders, LevelSizeArray (signed
  bounds), StartLocArray, ObjPos placements (flip X bit14,
  flip Y bit15, remember bit), Level_Index FG/BG layouts
  with separate dimensions, Enigma Blk16, Kosinski Blk256
  (82 chunks/zone), collision index/AngleMap/CollArray1
  (index $FF = full block, $00 = empty shape), PalPointers
  incl. zone continuation colors, ArtLoadCues PLC execution
  (189/189 entries), MusicIndex/SoundIndex pointers, demo
  streams (button remap, duration+1), special-stage starts,
  mappings/anim/DPLC parsing (table count by min-offset
  rule), Sonic DPLC art from the uncompressed art after the
  DPLC table.
- Real VRAM layout in `gfx.rs`: plane A $C000, plane B
  $E000, window $B000, sprites $F800, hscroll $FC00, Sonic
  tiles $780. HUD labels are real PLC0 art/mappings; HUD
  digits are synthetic glyphs in the real digit tile slots
  (original 8x16 digit art source not located).
- `sonic.rs`: real level load (layout/blocks/chunks/
  collision/placements/start/bounds), PLC 0-3 + zone pair,
  real palettes, object sprites from real mappings + gfx
  words, Sonic via DPLC+mappings+anim scripts, real SMPS
  music per LevelHeaders music id (FZ overridden to $8D),
  SFX id mapping from call-site evidence (jump $A0, ring
  $B5, spring $CC, hurt $BE, explosion $C1, checkpoint
  $A1, boss hit $AC, splash $AA, giant ring $C3, ring loss
  $C6, monitor $A8 provisional), attract demos from real
  data (4 demos), special stage palette/PLC/music/start.
- REV00 spikes: spike hurt ignores hurt-invincibility
  frames in real mode (powerup invincibility still
  protects); pinned by a unit test.
- Sega screen: real art + colour-bar map on plane B at
  cell (8,10) + logo map on plane A, palette 0 + blue
  bars from capture RAM. Title: palette 1 + GHZ
  continuation, PLC20 art + title art, 40x28 map.
  Capture-derived timing: Sega ~260 frames, title idle
  ~480 frames before demo (approximate, boot offset incl.).
- GHZ animated-art placeholder tiles $326-$34D blanked to
  $4000 as in capture RAM Blk16. BG vertical scroll
  anchored at the bottom bound with half-rate parallax
  (GHZ1 start matches capture composition; other zones
  provisional). Backdrop = palette 3 index 0.

### Object attribution confidence
140-entry table in `romdata.rs` (mappings offset, gfx
word, anim offset) with per-id evidence comments:
capture-RAM-proven ids (Sonic, HUD, ring, monitor,
explosion, animals, points, Crabmeat, Buzz Bomber,
missile, Chopper, Motobug, spring, Newtron, spikes, rock,
lamppost, bridge/scenery, platform, collapsing ledge,
title objects), code-pattern ids within $200 of the
ObjPtr entry (medium), $600-window ids (lower, may be a
sub-object). 126/126 nonzero mappings parse. Anim
attribution is the least certain column; object rendering
is behavior-frame driven, clamped/modded by mapping frame
count. Zero-mapping ids (dummies 2-7, triggers, some boss
parts) render a placeholder sprite in real mode.

### Verification (2026-12-21)
- `cargo build --release`: zero warnings.
- `cargo test --release`: **146 passed** (was 144).
- Hostcheck: 0 errors. Greps: 0 actual `#[derive]`
  (2 comment mentions), unsafe/banned-std only comments
  and the dev binary.
- Synthetic baselines unchanged: no-ROM (60f) `ef6ef2d9`,
  scene (60f) `0e557d51`.
- `--rom-check`: 19/19 levels, PLC 189/189, music 19/19,
  SFX 49/49, Sonic mappings 88 / anim 31 / DPLC frame1
  `[(3,0),(8,3),(3,11),(3,14)]`, attribution 126/126.
- All 19 levels, 120 frames hold-right each: no panics.
- Determinism: Sega/title/GHZ1 + one act per zone dumped
  twice to `~/workspace/sonic-verification/binding/`;
  frame+audio hashes identical across runs (e.g. GHZ1
  frame `f1db0638`, audio `0e2cd61f`; title frame at 300
  `80983168`).
- Real GHZ1 frametimes (600f hold-right, 3 runs): mean
  ~2.1-2.2 ms, p99 2.3-3.1 ms; one 38.6 ms spike at a
  moving frame index with identical final hash = host
  noise, not averaged away. Zero reproducible frames
  over 10 ms in the other runs.
- Visual check vs captures: GHZ1 start composition
  (sky/mountains/water/grass/palms/Sonic/HUD/title card)
  recognizably matches the reference frame; all seven
  zone act-1 dumps render recognizable real levels.
  Hashes alone were not treated as rendering proof.

### Remaining UNVERIFIED / known gaps
- Sega logo renders as blue fragments, not the solid
  capture logo: colour-bar/logo plane interaction and
  fade/cycle timing not yet solved. No SEGA chant
  (PCM start/rate unknown).
- Title emblem renders sheared/garbled: emblem object
  composition, GHZ background plane, and title Sonic
  animation not bound. Title music plays.
- Special-stage layout byte interpretation unresolved:
  Enigma streams contain sequential background-tilemap
  runs interleaved with block ids; bytes >$4E are
  sanitized to empty so the stage stays playable. Maze
  extraction is NOT proven.
- DAC drum sample/rate table not located: real SMPS
  sequences play with a synthetic drum. PSG envelope
  semantics provisional.
- Palette cycling scripts, animated level art, loop
  chunk layer swapping, water level derivation, boss
  art/anchoring, deformation bands, and several SFX
  mappings (pause/bubble/button/teleport) are
  provisional. Animal art source in level mode and
  original HUD digit art not located.
- Object anim scripts do not generally drive objects;
  some attribution entries are low confidence (see
  table comments). FZ/ending animals placement list is
  skipped in FZ gameplay.
- Demo sync vs capture, full playthroughs, and reference
  pixel comparison beyond GHZ1 start composition are
  not yet done. Do not call the port complete/playable
  on hashes or load checks alone.

## Reference pixel calibration record (2026-12-21, local only)

Compare tool: `~/workspace/sonic-verification/compare/compare.py`
(exact-match %, row bands, quadrants, top color substitutions,
diff + side-by-side PNGs in `compare/out/`; port dumps in
`compare/port/`). Alignment is by event, not frame number:
port Sega frame 60 = capture 240; port Presents frame 311
(Sega 277 + 34) = capture 400; port title frame 571
(277+131+163) = capture 660; `--start-level` card frame 21 =
capture 760, card 161 = 900, gameplay frame 199 = capture
937 (card phase 198 frames), then +3/+23/+60/+120/+180/+300
= capture 940/960/997/1057/1117/1237 with Right held from
gameplay start. Capture colors need no normalization
(levels `[0,52,87,116,144,172,206,255]` = port normal
levels); no shadow/highlight values appear in pinned
scenes, so S/H tables remain UNVERIFIED vs MAME.

### Headline bug: Enigma packet modes 00/01 were swapped

Prefix `00` is the incrementing-value packet and `01` the
common-value packet; the port (and archaeology `romlib.py`)
had them reversed, corrupting every Enigma stream (Blk16
blocks, screen maps, SS layouts). Proven packet-by-packet
against the game's decoded Sega map in capture RAM; after
the fix the Python decode matches capture RAM 1312/1312
words and GHZ Blk16 matches RAM 1756/1756 words. The GHZ
animated-art placeholder blanking hack was an artifact of
this bug and is removed. SS layout interpretation must be
re-derived with the corrected decoder (still UNVERIFIED).

### Match % per pinned point (before -> after)

| Point | Before | After | Residual cause |
|---|---|---|---|
| Sega static (cap 240) | 93.61 | **100.00** | shine sweep/fades not reproduced |
| Presents (cap 400) | no mode | **100.00** | fade in/out not reproduced |
| Title settled (cap 660) | 0.78 | 78.42 | animated water sparkle, finer GHZ deformation bands, palette-cycle phase, Sonic wag phase |
| Card (cap 760) | 0.80 | 98.90 | ZONE slide-in curve approximate |
| Card (cap 900) | 0.80 | **100.00** | - |
| GHZ1 gameplay (cap 937) | 49.69 | 84.65 | animated water/flowers, palette-cycle phase |
| GHZ1 (cap 940) | 49.33 | 81.72 | + Sonic anim frame |
| GHZ1 (cap 960) | 35.94 | 77.18 | + physics (port x90 vs cap 88) |
| GHZ1 hold-right (cap 997) | 11.01 | 76.19 | card slide-out, animated art, physics x145 vs 138 |
| GHZ1 (cap 1057) | - | 34.75 | physics x368 vs 347, camera/deformation |
| GHZ1 (cap 1117) | - | 38.48 | physics x721 vs 693, deformation bands |
| GHZ1 (cap 1237) | - | 45.93 | port fell further (y1487 vs 1031) |

Physics divergence is reported separately from rendering:
port acceleration is ~4% fast (x90/145/368/721 vs capture
88/138/347/693 at gameplay +23/+60/+120/+180), y off by
1-3 px on the ground. Rendering residuals at 937 are
dominated by animated level art (water sparkle pattern and
flowers/sunflowers cycle through VRAM tile frames the port
does not yet bind) and palette-cycle phase; composition,
HUD, card, Sonic sprite, FG/BG planes and backdrop are
capture-proven.

### Bugs found/fixed this session

- Enigma modes 00/01 swapped (above).
- Sega palette: shine gradient indices 2-6 and colour-bar
  lines (white idx0, blue elsewhere) from capture RAM.
- Title binding was the Japanese credits map/art
  ($20C7C/$20D3A); real emblem is Enigma $1E15A 34x22 at
  cell (3,4), art $1E26E at tile 512, Sonic art $1F27A at
  tile 768 with mappings $A888 (frame 7 origin (112,22)
  capture-exact), TM art $20C48 at tile $510, GHZ BG plane
  (cam 208, bg1 78, bg2 104, bg y 14), masking sprites
  (30x tile $200 at x=-48) + sprite-limit ribbon masking,
  title pal2 idx0 $0800 (GHZ $0E80).
- Presents mode added (flow Sega 277 -> Presents 131 ->
  title, demo at title+424, all capture-timed): art
  $61F76 at tile $A6, mappings $172E2 frame 10 at
  (160,112), palette 18 line 0 only. Static frame exact.
- Level backdrop is pal2 idx0 ($20), not pal3 idx0; BG
  y = 14 + (cam_y-bottom)/2; BG tilemap origin bg1-128
  with full 64x32 coverage (bands no longer read stale
  cells); GHZ deformation bands bg1=3/8 above line 96,
  bg2=1/2 below (capture RAM $F708/$F710), invented water
  wobble removed.
- HUD: real digit glyph art at $1CADA (digits, colon,
  'E', small lives digits) written into the mapping digit
  slots; all HUD pieces drawn (score 'E' + right-aligned
  score, M:SS, right-aligned rings, lives digit).
- Title card: real mappings $C9E6 + PLC16 art at tile
  $580, four card objects at capture origins, 198-frame
  black card phase with slide-in, slide-out after
  gameplay (gone by gameplay+120), palette restore.
- Palette cycle destination corrected to pal2 idx8-11
  (was rotating pal3 sky colors); phase/period still
  provisional vs cycle data at $1B66/$1B86.

### Waterline / special stage status

Not captured this session: MAME (`/usr/games/mame`) is
absent from the VM (apt replay still running, package
lists empty), so new captures could not run. Level-select
schedules are prepared and documented in
`~/workspace/sonic-verification/harness/schedules/`
(`level-select-lz.txt`: U D L R A+Start at title, Down x9
to LZ1, Start, hold Right; `level-select-ss.txt`: Down
x19 to special stage). Run them once MAME is back; port
LZ water and SS rendering remain UNVERIFIED against
reference pixels until then. Boss frame likewise pending.

### Verification (2026-12-21 calibration)

- `cargo build --release`: zero warnings.
- `cargo test --release`: **146 passed**.
- Hostcheck: 0 errors. Guest grep: derive/unsafe/banned
  std only in comments and the dev binary.
- Synthetic baselines unchanged: no-ROM `ef6ef2d9`,
  scene `0e557d51`.
- Determinism: GHZ hold-right 520f twice, identical frame
  hash `f6811803` and audio hash `618ab775`.
- Frametimes: idle/title 900f x3, worst 3.978 ms, zero
  frames over 10 ms.
- LOCAL ONLY throughout: no git, commits, pushes, catalog.

### Remaining UNVERIFIED after calibration

Animated level art (water sparkle, flowers, waterfall),
palette-cycle scripts/phase, finer deformation bands
(mountain/tree transition rows), Sega shine sweep and all
screen fades, title Sonic rise/wag exact timing, physics
acceleration constants (~4% fast), LZ waterline and SS
reference frames (MAME absent), SS layout with corrected
Enigma, DAC/SEGA chant, S/H tables vs MAME. Pixel % above
is the evidence; the port is not complete/playable-proven
on hashes.

## Accuracy pass (2026-12-21, MAME back)

### Physics: exact, root causes were arithmetic, not constants

Hold-right x/y/gsp/xvel/yvel now match capture RAM
frame-for-frame (port frame = capture-738 for RAM;
capture *image* lags RAM by 2 frames, so image compares
use capture-740). Exact at captures 937/940/960/997/
1057/1117, and Motobug death at x765.6 both sides.
Fixes: 68000 arithmetic-shift (`>>8`) instead of
truncating division in all velocity projections; sine
table floor magnitudes (cos($FC)=254, not 255); floor
distance convention surface-y-1 (feet rest 1px above
surface row); AngleMap $FF flat sentinel not negated by
X-flip; initial ground angle preset from floor sensors;
landing ground-speed quadrant buckets (gsp=xvel shallow,
not tangent projection); running slope factor cannot
push gsp past top speed (only rolling exceeds it);
camera scroll update before player move (screen_x =
160+xvel running); quadrant-rotated ground sensors
(loop traversal); roll entry with Left/Right held;
object streaming window widened to cam-128..cam+704
(Motobug spawn/death alignment). Occasional capture lag
frames repeat state then double-step; net drift zero,
not modelled.

### Animated art + palette cycling bound

AnimateLevelGfx code at ROM $1C022, dispatch $1C044:
GHZ 3 sets capture-proven (src $66AD6/$66CD6/$670D6,
dest tiles $378/$35C/$36C, periods 6/16/8, flower
pingpong with $7F hold, init counters/timers = capture
RAM $F7B0-$F7B5 at first gameplay frame). MZ/SBZ/FZ
sets decoded from same code pattern, phase provisional.
LZ/SLZ/SYZ dispatch to bare copy: no animated art.
Palette cycle: 4 colors, rotate right, period 6;
GHZ level cycle B ($1B86) at pal2 idx8-11, title cycle
A ($1B66), both capture-proven vs RAM $FB50; other
zones first sequence/destination from OFFSETS.md,
provisional. GHZ deformation capture-exact from
hscroll table RAM $CC00: lines 0-97 bg1=3/8 cam,
98-138 bg2=1/2 cam, 139-223 water band bg2 -
round((line-138)*(1024-cam)/208), verified at cam
0/182/208/527/671/2263/4145; title uses same at cam208.

### Match % (image alignment, capture-740 gameplay)

| point | before | now |
|---|---|---|
| Sega 240 | 100.00 | 100.00 |
| Presents 400 | 100.00 | 100.00 |
| Title 660 | 78.42 | 78.55 |
| Card 900 | 100.00 | 100.00 |
| GHZ 937 | 84.65 | 93.02 |
| GHZ 940 | 81.72 | 90.25 |
| GHZ 960 | 77.18 | 86.21 |
| GHZ 997 | 76.19 | 84.20 |
| GHZ 1057 | 34.75 | 94.87 |
| GHZ 1117 | 38.48 | 93.83 |

Residuals: title BG wrap/emblem wag; GHZ flower/
waterfall band rows ~140-167 and BG plane wrap content
below the waterline band.

### Demo sync

GHZ demo: demo-input fixes (00 00 is a 1-frame idle, not
terminator; input not consumed during card; 1796f
timer). Tracks capture position within a few px through
the loop to x~2350 (capture 1740, rings 9 both), then
diverges: Crabmeat projectile timing (spawn/fire phase)
hurts port Sonic, capture passes above; port falls
behind, dies/respawns, does not track to the end
(capture final x7346). MZ demo: port tracks early, stuck
at x1207 by gameplay ~600 (capture x1474+); SYZ demo
diverges early; SS demo does not drive the SS player.
Attract-cycle capture (`captures/attract-cycle`) has MZ
(zone2, from ~4080) and SYZ (zone4, from ~7080)
segments for future comparison.

### Waterline / special stage / boss

Level-select order is internal zone order: Down3=LZ1,
Down9=SLZ1, Down19=SS (schedules' Down counts were
play-order guesses). LZ1 capture (`lz1-real`): water
height 188 (palette split screen row 80 at cam_y 108);
waterline palette split implemented in VDP
(cram_under = palette 11 overlay, per-scanline table),
LZ1 water_level=188; other acts/SBZ3 heights uncaptured,
surface kept below level. Port LZ route diverges
(platform over water vs capture falling in), so no
meaningful LZ frame % yet. SS capture obtained
(`ss-level-select`, mode $10); SS layout sanitization
removed (corrected Enigma words are block-id pairs), but
port SS rendering matches only ~2% — art/rotation/
palette still wrong, UNVERIFIED. GHZ3 start captured
(`ghz3-start`, same start as GHZ1); boss arena not
reachable scripted, boss anchoring/art UNVERIFIED.

### Verification (accuracy pass)

- `cargo build --release`: zero warnings.
- `cargo test --release`: **146 passed** (5 expectations
  updated for floor-distance convention, despawn window,
  quadrant sensors).
- Hostcheck: 0 errors. Guest greps clean (comments only).
- Baselines unchanged: no-ROM `ef6ef2d9`, scene
  `0e557d51` (both frame 60).
- Determinism: GHZ hold-right 520f twice identical
  frame hash `0b6e8a3e`, audio `a2b16eb7`.
- Frametimes idle/title 900f x3: worst 4.456 ms rerun,
  zero over 10 ms (one earlier 11.027 ms host spike,
  non-repeating).
- LOCAL ONLY: no git, commits, pushes, catalog.

### Remaining UNVERIFIED

Title BG wrap + Sonic wag phase; GHZ flower/waterfall
band exact phase and BG wrap content; demo sync past
Crabmeat (GHZ), MZ/SYZ/SS demos; ring formation
spawning (one ring per placement); LZ route/platform
behavior and other acts' water heights; SS rendering;
boss arena; fades/shine sweep; DAC/SEGA chant.

## Final verification record (2026-12-22, local only)

### Demo divergence chase
New per-frame RAM capture `attract-dense` (RAM 2100-12500
slim, frames every 60) covering GHZ tail, MZ, SYZ and SS
demos. Capture-proven fixes: Crabmeat walk speed -0x80
(was -0x100; the GHZ demo hurt was walk position, not
projectile phase; no cannonball object $20 appears in any
capture cycle, firing condition still UNVERIFIED), Buzz
Bomber fly 4px/f for 128px then stop/fire missile with
30f hang, Chopper immediate leap gravity $18, ground-enemy
edge/wall probe, enemy bounce vy=-(yvel+$38) floored
-$400, spring subtype bit$02=red bit$10=horizontal,
MZ/SYZ platform objects $12/$2F/$30/$31/$54 (vertical
sine/static standable), lava ball $14, spike log $44,
Sonic 1 loop chunk swapping (layout high-bit cells GHZ
$35, SLZ $2A/$34; stateful crossover swap by traversal
direction), prison capsule gated on boss defeat, SS demo
input now drives the SS player.
Demo sync reach (port vs capture RAM, first >24px
divergence): GHZ close tracking to capture ~2050 /
x~3100, furthest x3248 then pit death; capture ends
x7346. Remaining cause: jump-phase drift at bridge/
Chopper x2359-2470 (capture lag frames + air wall-hit
gsp retention + demo jump-press semantics), then
Motobug hurt x3162. MZ tracks to capture 4383 / x893
(port x883, y +37 falling; Buzz/platform landing phase),
port demo ends x1122 rings7; capture ends x3358. SYZ
tracks to capture 7277 / x574, then Buzz missile kills
port Sonic (rings 0) where capture spring-launches;
capture ends x2906. SS demo drives the player; SS
rendering still flat-colour approximation, frame match
2.28% vs attract-dense frame 10200 (art/rotation/
palette binding UNVERIFIED).

### Playthrough (dev autopilot, guest untouched, no cheats)
Autopilot + RLE record/replay in `src/main.rs` (dev only;
replay deterministic, RLE unit test pinned). All 19
levels attempted 7200f each. Completed: GHZ2 only
(frame 4120, mode 6). Furthest x / blocker: GHZ1 7119
(deaths 3, signpost area), GHZ3 2791 (game over),
MZ1 3944, MZ2 1655, MZ3 2039, SYZ1 1975 (game over),
SYZ2 2301, SYZ3 4087, LZ1 1426 (game over), LZ2 1527,
LZ3 2308 (game over), SLZ1 808 (game over, rings 80),
SLZ2 3352, SLZ3 2807, SBZ1 2999, SBZ2 1176 (game
over), SBZ3 3063, FZ 3824. Boss arena warp drives
(disclosed, not act completion): GHZ3 boss best
hits_left 3 (not beaten), MZ3/SYZ3 8, LZ3 7, SBZ3 boss
not engaged; SLZ3/FZ have no capsule placement found.
Giant-ring SS entry and ending not reached. Honest
status: acts are NOT proven completable except GHZ2;
autopilot skill and several object/route behaviours
remain limiting, no faking.

### Frame times (3600f x3, hold-right, full audio)
MZ1 mean 1.78 p50 1.77 p99 2.5-3.0 worst 17.5/9.1/4.6
(one non-repeating host spike over 10ms). LZ1 mean 1.77
p99 1.9-2.6 worst 7.5. SBZ1 mean 1.78 p99 1.9 worst
4.7. GHZ3 mean 1.77 p99 2.1-2.5 worst 21.8 one
non-repeating spike. MZ3 mean 1.74 p99 2.1-2.7 worst
10.7 one spike. Heavy bench mean 1.78 p99 2.0-2.5
worst 4.8. Zero reproducible frames over 10ms; solid
60fps (mean ~1.8ms vs 16.667ms budget).

### Final verification
Build zero warnings. Tests: 146 lib + 1 dev (RLE) pass.
Hostcheck 0 errors. Greps: 0 derives (comments only),
unsafe comments only, std::mem/sync in guest only.
Determinism twice: no-ROM ef6ef2d9, scene 0e557d51,
SS demo frame 69226da7 audio 4c05f80e, autopilot drive
replay identical best_x/deaths/hash. Match % unchanged
from accuracy record (Sega/Presents/Card 100, GHZ
93.02/90.25/86.21/84.20/94.87/93.83, Title 78.55);
SS 2.28%. LOCAL ONLY: no git/commits/pushes/catalog.

### Remaining UNVERIFIED
Demo sync past the divergences above; Crabmeat firing
condition; SS art/rotation/palette and SS physics
constants; Title BG wrap/wag; GHZ flower/waterfall
band; ring formations; LZ route and other water
heights; boss patterns/art and boss completion;
18/19 acts not proven completable by autopilot;
giant-ring SS entry; ending; fades/shine; DAC/SEGA
chant. Completeness statement: NOT complete. Physics
and GHZ rendering are capture-proven in the areas
above; playthrough, bosses, SS and demo sync are
partial with the evidence stated. No completeness
claim on hashes.

## Phase: demo sync chase + SS/title + hardware acceleration (2026-12-22)

Local only, no git. Jeffrey: "Keep going make it 100% and
run at a solid 60fps" + "use hardware acceleration if we can".

### Demo sync (port vs capture RAM, first >24px, max x)
- GHZ: pf815/cap1769 (was pf788), port maxx 3061.50 pf1144,
  capture maxx 7385.96. Blocker: Crabmeat early kill pf790
  (Sonic wall stop x2359.60 vs capture 2357.43, Crab x2383
  vs 2384; React hitbox dx24). Capture kill pf831.
- MZ: pf586/cap4485 (was pf468), port maxx 1667.12 pf1128,
  capture maxx 3957.16. Caterkiller head+segments implemented
  (head x1032 exact pf540, kill pf548); next blocker landing
  pf582-586 (capture lands x1103 y597, port falls y622).
- SYZ: pf530/cap7375 (was pf431), port maxx 1521.82 pf1989,
  capture maxx 2840.14. Blocker: horizontal spring x536
  trigger phase (capture gsp4096 pf530, port rolling x572).
- SS demo: delay 23f + timer 1800; internal SS player not
  exposed in trace, sync UNVERIFIED.
Fixes: jump before slope/accel, air Y pre-gravity, ceiling
penetration limit, exact React bounce/hitboxes, Buzz stop/
missile hang, Crabmeat stop/ground snap, MZ platform phase/
height 49, column object streaming, ring formations (full
Ring_PosData table), PlatformStand gsp/height/snap, standing
span = half-width, Caterkiller segments/scatter.
Root residual: capture lag frames (360-526 repeats/demo)
shift discrete events by ~1 physics step; offsets 12-17px
at spring/platform/wall events. NOT full-length sync.

### Special stage / title / GHZ pixel
- SS implemented per analysis-ss/REPORT.md: pitch 24 +
  origin (736,688), PLC0+PLC20, block table, sprite blocks,
  Sonic centre (160,112), BG birds/clouds. Port ss200 vs
  attract frame10200: 40.96% (was 2.28% invalid / 6.25%
  actual). Alignment/BG scroll/palette cycle residual open.
- Title: scrolling cam, Sonic rise/wag, fixed8 water band,
  animated-art (counter-1). Title569 vs capture660: 85.96%
  (was 78.55%). PRESS START art UNVERIFIED.
- GHZ199 vs capture937: 96.54% (was 93.02%).
- Sega/Presents/title card were 100.00% settled; fades/shine
  now implemented (generic ~21f fade, shine steps, chant
  PCM $79688 27000B 16270Hz at Sega timer74).

### Water / audio UNVERIFIED closed or narrowed
- Water targets capture-proven LZ1 184 LZ2 808 LZ3 2304
  SBZ3 552, oscillation target+0..15 period256 implemented
  (phase provisional). PSG envelope terminator holds
  previous offset. SEGA chant implemented. DAC drum
  sample/rate still UNVERIFIED (Z80 driver DPCM not decoded).
  Crabmeat firing condition, shadow/highlight vs MAME,
  animal art, SFX mappings, object anim attribution,
  Buzz rightward stop, death-in-demo: still open.

### Hardware acceleration (Jeffrey 2026-12-21 21:47 EST)
Evidence (vendor GamePKG docs/PORT_SERVICES.md, read-only):
- draw_image present: host Vulkan backend, nearest/linear
  sampling, hardware-scaled 320x224 -> render_scale 1-4
  (op67 launch settings, already wired in lib.rs). This is
  the accelerated present path; guest stays software VDP.
- Indexed GPU ops 100-128: vertex/fragment only, signed
  verified Slang shaders, compute/storage refused, no raw
  device handles. Rejected for Sonic: requires signed
  shader pipeline in recipe, risks pixel identity for a
  320x224 software VDP already at p50 1.75ms; no benefit.
- SIMD helpers: simd_u32x4/f32x4 injected, SSE2/AVX2/NEON
  host-selected, scalar fallback, fixed-order reductions.
  Applied: chant PCM mixing via simd_u32x4_add (wrapping
  i32 lanes). Hashes unchanged before/after: boot600
  frame 00a8ef26 audio 9d1e24d5; demo0-600 frame 9ca0187d
  audio 33426022. VDP scanline composite is palette-table
  lookup, no vectorizable arithmetic without risking
  pixel identity; fb.clear already wide stores.
- Frame times GHZ1 3600f x3 (concurrent CPU load): p50
  1.746/1.739/1.751ms, mean inflated by host contention,
  spikes non-repeating at moving indices. Solid 60fps
  headroom (~11% of 16.667ms at p50). Zero reproducible
  frames over 10ms in prior unloaded runs.

### Verification this phase
Build zero warnings. Tests 148 lib + 1 dev pass.
Hostcheck 0 errors. Greps clean (derive/unsafe/banned-std
comments only, dev binary excepted). Rom-check 19/19 etc.
Determinism hashes above; no-ROM a8759987, scene d1716042
(changed by fade/title work, recorded).
Completeness: NOT complete. Demo sync, SS pixel, title
residual, playthrough/bosses/ending (see playthrough
record), and UNVERIFIED items above remain open. No
completeness claim on hashes alone.

## Phase: guest fixes + title 100% + SS rewrite + UNVERIFIED closeout (2026-12-22, local only)

- Guest fixes: signpost/giant-ring ordering (exit_pending window,
  SS sequencing cycles skipping won stages, return to next act);
  SBZ3 final-spring transition to Final Zone (proven in-act by
  autopilot: SBZ3 completed 430f -> FZ); FZ boss defeat ->
  act-clear -> ending (proven in-act: boss_min_hits 0, ending 1);
  SLZ seesaw behaviour (tilt/ball/launch, unit test; physics
  provisional, no capture).
- Title: palette-cycle phase ((timer+4)/6)%4 + negative BG window
  cells read bx+512: port568 vs capture660 = 100.0000% (0 diff).
  PRESS START closed: no such text/art on Sonic 1 title (capture
  image + sprite buffer; object $0F slot2 invisible toggle).
  GHZ port199 vs capture937 = 96.8262% (best 97.03% vs 941/942).
- Demo lag model (analysis-demo/LAG-MODEL.md): capture repeats are
  snapshot-phase artefact, steps conserved, no overrun model.
  Fixes: slope-jump impulse adds to velocity, horizontal springs
  red-strength, oscillator table $FFFE60 + MZ platform consumer,
  Buzz Sonic-relative stop (ROM $97DE), Crabmeat fire state
  machine (ROM $94F0, no proximity gate), rising-kill vy=240,
  pre-move yvel react. Divergence first |d|>24: GHZ pf755
  (maxx 4442/7386), MZ pf496 (maxx 2441/3957), SYZ pf422
  (maxx 1522/2840). Not full-length sync.
- Special stage rewritten per analysis-ss/CONSTANTS-BG.md:
  exact physics (2x2 sensor, inertia, gravity $2A, events) +
  BG plane-base cycling/deformation. SS demo GOAL 1365, exit
  1463, 44 rings (capture-exact); pixel best 93.57%
  attract-dense, 88.22% ss-level-select (was 49.48%).
- UNVERIFIED closeout (UNVERIFIED-CLOSEOUT.md): Crabmeat firing,
  DAC samples/rates (8135/23244/7275 Hz, runtime DPCM decode),
  animal art PLC2+PLC(21+zone) + per-type params, SFX mappings
  (bubble $AD, button $CD, teleport $BC, pause silent), Buzz
  rightward stop, death-in-demo -> Sega, shadow/highlight
  unreachable (reg12=$81), anim attribution +$82/$85/$86 and
  animate() mask/flips. Remaining: anim-script driving unwired,
  S/H tables uncalibrated synthetic-only, DAC $84-86 unused.
- Playthrough autopilot v4 (7200f/act, acts-v4.txt): SBZ3 and
  FZ/ending completed in-act; other 17 acts not completed
  (best_x table in acts-v4.txt; GHZ2 circular-platform and
  several regressions vs v3 reported honestly). Giant-ring
  entry implemented but not proven in-act (warp test blocked
  by warp launch artefact); bosses in-act only FZ.
- Verification: build zero warnings; 155 lib + 1 bin tests;
  hostcheck 0 errors; rom-check DAC 3/3, animal 12/12+11/11,
  PLC 189/189; greps clean (derive/unsafe/banned-std comments
  or dev binary only); determinism hashes identical x2;
  GHZ1 frametimes mean ~1.80ms p50 1.785 p99 ~2.3 worst
  4.38ms, zero frames over 10ms x3 runs; heavy mean 1.87ms
  p50 1.86, two non-repeating host spikes 14.6/27.6ms.
- Completeness: NOT complete. Demo sync not full-length,
  17/19 acts not autopilot-completed, giant-ring/emerald
  in-act unproven, GHZ pixel 96.83%, SS 93.57%, anim driving
  unwired. Hardware acceleration posture unchanged (host
  Vulkan present; SIMD chant mixing hash-identical).

## Phase: TASK A demo sync + anim-script driving (2026-12-22, local only)

- Step-aligned comparison (analysis-demo/step_align.py, lag model:
  compare port pf to capture pf-1/pf/pf+1, min error; rerun.sh
  regenerates traces). Baseline same-index first |d|>24 was
  GHZ pf755 maxx4442/7386, MZ pf496 2441/3957, SYZ pf422
  1522/2840. Final step-aligned first err>24 / sustained /
  port maxx vs capture maxx: GHZ pf1864 / pf1864 /
  6267.92/7385.96, MZ pf728 / pf728 / 2926.98/3957.16,
  SYZ pf638 / pf638 / 1975.99/2840.14. NOT full-length sync
  (demo length pf1994); blockers below. Early small drift
  remains (GHZ pf312 dgsp+8, MZ pf312 dgsp+18, SYZ pf312
  dx+2.81/dy+3.44; slope accel/rounding, provisional).
- Guest fixes, capture/ROM-evidenced: standing_on requires
  post-player-update yvel>=0 (MZ pf491 double jump);
  React_BadnikHit on post-gravity vy (rising +$100, falling
  above -vy, falling below -$100; GHZ pf750/831, SYZ
  pf407); Buzz move-then-proximity-check (SYZ x504, MZ
  x896); Crabmeat react half-extents 15x16; MZ platform
  $2F frame0 width64 + sloped solid_top_y (feet 616->602);
  SYZ moving block $56 subtype0 solid width48; solid side
  collision (SideHit, push width+11, side width cap32;
  GHZ rock pf1003, MZ pillar pf707 x1397, GHZ spring
  pf1232 x3601); vertical spring no bounce while rising
  into its side; spring bit $02=yellow 2560, clear=red
  4096 (GHZ pf1289, SYZ pf530/797); spring launch clears
  jumping/rolling (no variable-jump cut); wall/ceiling
  quadrant angle0 -> quadrant centre $40/$80/$C0 (SYZ
  pf545-546 wall run); GHZ platform $18 oscillator:
  subtype1 horizontal / 2 vertical / 3 static, bit2
  anti-phase, offset (osc6>>8)-64 (pf1480 x4576/4768,
  pf1630 y545/295); vertical sensor beyond-block surface
  only within 14px (GHZ pf1649 slope block 32px above
  feet); ground wall sensor y-8, ceiling sensors inset
  1px (MZ pf657 jump beside wall); loop-chunk crossover
  at chunk centre + wall/ceiling variant (GHZ loop chunk
  $B5 x5376, entry variant A, pf1649-1710); GHZ tunnel
  chunk $1F forces roll at speed (pf1837 x6148 held Right
  only, height 19->14).
- Blockers (specific, evidenced): GHZ pf1862-1864 rolling
  downhill angle $2C->$40, port ceiling-snaps angle $80
  y683.64 then gsp-56 vs capture vy2176 gsp2176 (loop/
  slope quadrant sensor at tunnel exit slope); MZ
  pf696-707 slope landing angle/gsp conversion (capture
  lands angle $FC gsp600, jumps vx667, wall-hits pillar
  x1397 vx24 gsp0; port lands angle04 gsp547, jump vx289,
  ~9px behind, side-hit never triggers), root earlier
  pf655-695 air accel/wall shaft (capture gsp12, port 0);
  SYZ pf637 falling vy463 at x823,y167, port ground-snaps
  up to y140.72 angle0 gsp0 (vertical sensor contact
  preference picks surface above), root offset from
  pf444-467 braking/landing and pf561 wall-run dy-10.53.
  Diagnoses provisional until captures settle each sensor
  rule; no overrun/drop model added.
- Anim-script driving wired: per-id script cache from
  attribution anim offset (incl. $82/$85->$19A02 scripts7,
  $86->$1AA40 scripts3), objects::animate mask $1F +
  status flip xor, status bits mirror behaviour facing.
  Capture-proven anim selection only: monitor anim=
  subtype (9 broken), spring anim0 vertical/anim1
  horizontal (idle base frame0/3, animate on cooldown),
  crab anim3 walk/anim0 stop, buzz anim0 fly/anim1
  stop-fire/anim2 post-fire, motobug anim2, chopper
  anim1 airborne/anim2 wait, newtron anim0 hidden/anim1
  visible, roller anim2 rolling/anim0 still, $82/$85/$86
  current anim. Other ids keep behaviour frame counters
  (anim selection unproven; blind driving would break
  state/subtype frames, e.g. ring global frame cycle,
  platform subtype frames). Capture anim/frame/status
  distributions checked across GHZ/MZ/SYZ demos.
- Pixel: GHZ port199 (demo0) vs capture937 =
  97.7804% (was 96.8262%, +0.9542; monitor icon cycle).
  Title port568 vs capture660 = 100.0000% (unchanged).
  SS: anim driving does not touch special-stage objects;
  SS demo exit frame 1463 unchanged (mode transition,
  baseline GOAL1365/exit1463); SS pixel pair for the
  93.57% baseline was not reproduced this phase, so no
  SS pixel movement claimed.
- Verification: build zero warnings; tests 155 lib + 1
  bin pass; hostcheck 0 errors; greps derive/unsafe/
  banned-std comments only in guest, no ROM in source;
  rom-check 19/19 levels, PLC 189/189, music 19/19 sfx
  49/49, attribution mappings 126/126, DAC 3/3, animal
  12/12+11/11, $82/$85/$86 anim scripts 7/7/3; ROM MD5
  1bc674be034e43c96b86487ac69d9293; determinism x2
  demo0-600 frame 9ca0187d audio d2779392, boot600 frame
  740e966b audio ec379659. No git/commits/pushes/catalog;
  local only.
- Completeness: NOT complete. Level demos not full-length
  (blockers above), anim driving partial (proven-selection
  ids only), SS pixel not re-measured, playthrough/
  frametimes not in this phase. No completeness claim on
  hashes alone.

## Phase: TASK B playthrough proof + residuals (2026-12-22, local only)

- Dev harness only: clone-based planner (manual Clone impls
  cfg dev-tools, no derives; dev_fast tick skips audio/VDP
  render, gameplay identical; planner module cfg-gated so
  default build is clean). Beam/pool search, then rollout
  lookahead planner2 (macro actions incl. heuristic
  autopilot, nav-distance field over standable cells with
  platform/spring/elevator/teleporter edges, lamppost +
  manual waypoint subgoals, seeded restarts, death/stall
  backtrack, 240s wall cap). Pad bits only, no cheats.
  Every completion replay-verified full mode
  (dev_fast=false) via --replay; records pinned in
  sonic-verification/playthrough-v5/complete-*.rle +
  replay-complete.sh/.txt (RLE pad bits, no ROM data).
- Playthrough: 6/19 acts completed in-act and
  replay-verified, all deaths 0: GHZ2 3563f rings19,
  GHZ3 2943f boss hits 8->0 rings5, SYZ1 13027f rings47,
  SYZ2 6094f rings35, SBZ3 463f -> Final Zone,
  FZ 3244f boss 8->0; ending re-verified (FZ record
  continue-after 9000f, ending 1). Bosses in-act: GHZ3
  and FZ only (2/7); MZ3/SYZ3/LZ3/SLZ3 bosses not
  reached in-act (boss_min_hits 8 = object exists, not
  engagement). 13 acts incomplete, best_x vs v4:
  GHZ1 6902 (v4 6887, goal 9568; channel x~6700-6900,
  demo crosses at gsp 3300-4479), MZ1 4354 (3574),
  MZ2 2039 (1271), MZ3 2479 (2039), SYZ3 6092 (3477),
  LZ1 3698 (3063), LZ2 3032 (1415), LZ3 2559 (2309),
  SLZ1 4299 (759), SLZ2 6665 (3331), SLZ3 2807 (2807),
  SBZ1 2999 (2999), SBZ2 2167 (1271). No best_x
  regressions vs v4; completions GHZ2/GHZ3/SYZ1/SYZ2
  are new vs v4 (SBZ3/FZ already v4). Planner variance
  is high (config/waypoint/seed sensitive); stall points
  are planner local optima and/or guest slope/object
  behaviour, not proven guest bugs except below.
- Giant ring: NOT proven in-act >=50 rings (best SYZ1
  completion 47 rings; giant-mode planner attempts
  failed/diverted). Harness warp-launch artefact fixed
  (warp pending until first gameplay frame, airborne
  spawn, zero velocity): disclosed warp test GHZ2
  warp (7600,900) + granted 50 rings + autopilot
  --giant-ring: SS entered f406, exited f1212,
  emeralds 000000 (attempt, not won), returned GHZ3.
  Warp test is not act completion.
- Guest fixes, capture-evidenced: title-card slide-out
  static 60 gameplay frames then 32px/f (ghz-hr-dense
  image 937-1004; was gradual); lives HUD digit tile
  0x7DF only (0x7DE is SONIC "C" PLC art; digit >9
  clears); MAX_GSP 0x1000 -> 0x2000 provisional
  (capture attract GHZ RAM gsp 4479 at f2916 x7170);
  SS Sonic roll anim period 4 -> 5 frames (capture SS
  anim timeline 46@9861,47@9866,... at rest; speed
  scaling provisional); SLZ seesaw rewritten from
  level-select capture ls-slz3-seesaw f3418-3492
  (plank 2624,1680, ball rest +40,-8, trigger f3423,
  ball launch vx-276 vy-1960 gravity 56/f move vel/128,
  Sonic launch f3427 vx-512 vy-1024, ball lands -40,-8
  ~f3490 plank frame2; unit test updated). SLZ2
  scripted capture ls-slz2-seesaw never reached a
  seesaw (stuck x~600); SLZ3 schedule Down x11 worked.
- Pixel: GHZ port199 vs capture937 97.7804% ->
  100.0000% (0 diff, card+lives fixes). Title port568
  vs boot-dense660 100.0000% (0 diff, unchanged).
  SS exact pair reproduced: port600 vs attract-dense
  10440 = 93.5686% baseline; port120 vs 9960 =
  99.2718% (522px, diff bbox Sonic sprite only, spin
  anim phase). After period-5 fix: port120 unchanged
  99.2718%, port600 93.1780%; residual explained as
  SS Sonic spin phase/speed scaling + later SS
  physics/demo drift (diff spreads after ~port750),
  not maze/BG alignment. SS demo rings44, exit ~1463
  unchanged.
- Demo divergence rerun (step_align, traces
  regenerated): unchanged from Task A exactly: GHZ
  first err>24 pf1864 maxx 6267.92/7385.96, MZ pf728
  2926.98/3957.16, SYZ pf638 1975.99/2840.14. No
  regression from Task B guest fixes; not full-length.
- Verification: build zero warnings default and
  --features dev-tools; tests 155 lib + 1 bin pass
  both; hostcheck 0 errors; rom-check 19/19 levels,
  PLC 189/189, music 19/19 sfx 49/49, attribution
  126/126, DAC 3/3, animal 12/12+11/11; ROM MD5
  1bc674be034e43c96b86487ac69d9293; greps derive/
  unsafe/banned-std comments only in guest, planner/
  derive only in dev bin; determinism x2 demo0-600
  frame 69450e7a audio d2779392 (frame changed by
  card/lives fixes), boot600 frame 740e966b audio
  ec379659; frametime spot GHZ1 1800f mean ~2.09ms
  p50 ~2.08 p99 ~2.5-3.1, worst 3.446ms clean run
  (one 18.608ms host spike in another run). No
  git/commits/pushes/catalog; local only.
- Completeness: NOT complete. 13/19 acts not
  completed in-act, 5/7 bosses not defeated in-act,
  giant-ring entry/emerald not proven in-act, SS
  pixel 93.18-99.27% by pair, level demos not
  full-length sync. No completeness claim.

## Final verification (coordinator rerun, 2026-12-22, local only)
- Build zero warnings; tests 155 lib + 1 bin pass.
- Hostcheck 0 errors vs GamePKG 0.1.38.
- GHZ1 frametimes 3600f x9 runs: mean 2.06-2.14ms,
  p50 ~2.06ms, p99 2.39-3.27ms, identical final hash
  66af75db every run. Over-10ms frames only as
  non-repeating host spikes at moving indices
  (12.5/13.4/15.3/38.5ms); clean runs worst
  4.30-9.79ms. Zero reproducible frames over 10ms;
  solid 60fps (mean ~12.5% of 16.667ms budget).
  Hardware acceleration posture unchanged: host
  Vulkan draw_image present (scale 1-4), SIMD chant
  mixing hash-identical, GPU shader ops rejected.
- Completeness: NOT complete (see Task A/B records).

## Phase: TASK 1 level-demo full-length sync (2026-12-22, local only)

- Baseline reproduced exactly (step_align): GHZ first
  err>24 pf1864 maxx 6267.92/7385.96, MZ pf728
  2926.98/3957.16, SYZ pf638 1975.99/2840.14. Early
  pf312 "drift" is a snapshot-repeat artefact (capture
  repeats pf311 state, port one step ahead, capture
  double-steps pf313 to match port); not physics drift.
- Guest fixes, capture/ROM-evidenced:
  1. AngleMap $FF flat sentinel not flip-transformed
     (level.rs entry_angle): Y-flipped full block gave
     angle $80, capture GHZ pf1862 cliff face $40
     (quadrant centre). GHZ pf1864 -> pf1935.
  2. Dynamic bottom boundaries (sonic.rs): target/
     current with 2px/frame ease (capture RAM
     $F726/$F72E). GHZ1 target 768->1024 at camx6016
     (pf1843), MZ1 464->544 camx1792, 544->832
     camx3328; SYZ1 none in range. Without it pit
     death killed GHZ channel run at y1066 pf1933
     (capture alive to y1201, camy1022). Boss-arena
     events now set targets too. Other zones/acts
     not yet evidenced.
  3. Ground xvel cap +-4096 (player.rs): capture GHZ
     pf1942+ vx4096 flat gsp4360, angle $10 gsp4452.
  4. Faithful FindFloor/FindCeiling (level.rs
     vertical_dist): own block first, empty column
     defers in sensor direction, full column defers
     behind if shape reaches shared edge. Replaces
     3-row scan/highest-contact preference.
  5. Air landing candidates dist in [-14,0] per
     sensor (player.rs): SYZ pf637 right sensor
     dist-22 side-embedded in wall, capture keeps
     falling vy517+; port landed/snapped up wall.
     SYZ pf638 -> pf799.
  6. PlatformStand top_y 8.8 fixed + word-move snap
     (integer part only, fraction preserved; SideHit
     same): capture MZ pf582-593 fraction .21
     standing, SYZ pf423 y928.97. Moving block $56
     height 15->16 (capture h16, top947).
  7. Ground wall push reflected in xvel, not zeroed
     (capture MZ pf650 vx957 push-1 stored vx701,
     gsp0).
  8. Ceiling-slope landing while rising into wall-
     quadrant angle (capture SYZ pf827 vy-2408 ->
     ground angle $50 gsp-2408, runs up curve).
  9. Bumper $47 touch box (|dx|<=20, dy -32..12;
     capture SYZ pf862 passes dx-14 dy+28 no bounce)
     and normalized bounce speed ~1664 (pf869
     dx-11 dy-23 -> vx-721 vy-1526).
- Final divergence (step_align, pf1994 length):
  GHZ first err>24 pf1974, sustained pf1976, port
  maxx 7415.64 vs capture 7385.96; end port
  (7415.64,823.39) vx0 vy-2516 gsp4455 rings39 vs
  capture (7385.96,812.23) vx1260 vy-2688 gsp4360
  rings39. Tracks within ~1px to pf1967; root
  dgsp+50 accumulated in pf1870-1880 curve
  (angle-transition/slope-factor timing), launch
  angle $D4 vs capture $CC pf1968, air vx2088 vs
  1260. NOT full-length sync.
  MZ first err>24 pf728, sustained pf728, maxx
  3195.97/3957.16; end port (3026.62,716.09) rings2
  vs capture (3348.45,1004.69) rings14. Root chain
  unchanged in kind: pf582 platform landing dgsp+12
  (capture gsp938 = ground accel, port air accel
  950; standing-flag timing), dx+2.3/dy-1.25 into
  pf650 wall (port x1335.25 vs capture 1333.88),
  shaft air-accel blocked (port vx0 vs capture
  24/48), jump cut one frame late pf665, slope
  landing pf696 angle $04 gsp547 vs capture pf697
  $FC gsp600, jump vx289 vs 667, misses pillar
  wall x1397. NOT full-length.
  SYZ first err>24 pf799 (spring one frame late,
  dy+29.77 at pf799; tracks again pf828-868 within
  ~11px), sustained pf879, maxx 1975.99/2840.14;
  end port (1975.58,450.96) rings2 vs capture
  (2834.14,862.90) rings23. Roots: pf429 ledge
  one frame late, pf446-467 braking/spring offsets,
  wall-run dy+3.1, pf783 wall dx+1.61/gsp904 vs
  capture gsp224, spring pf798/799 timing, bumper
  bounce pf869/870 timing/velocity, pf880 capture
  vx1512 (second bumper) missed. NOT full-length.
- Verification: build zero warnings; tests 155 lib +
  1 bin pass; hostcheck 0 errors; rom-check 19/19
  levels, PLC 189/189, music 19/19, sfx 49/49,
  attribution 126/126, DAC 3/3, animal 12/12+11/11;
  SS demo GOAL1365, 44 rings, exit1463 exact;
  title port568 vs capture660 100.0000%, GHZ
  port199 vs capture937 100.0000%; greps derive/
  unsafe/banned-std comments only in guest, no ROM
  in source; determinism x2 boot600 frame 740e966b
  audio ec379659, demo0-600 frame 69450e7a audio
  d2779392 (unchanged). No git/commits/pushes/
  catalog; local only. Playthrough planner and SS
  residuals untouched except regression checks.
- Completeness: NOT complete. No demo syncs full
  length pf1994; GHZ close (err>24 only from
  pf1974, maxx overshoot +29.68), MZ/SYZ blockers
  above with exact frame/state/rule unknowns:
  MZ standing-flag/accel timing at platform
  landing + shaft wall embedding; SYZ spring/
  bumper timing and wall gsp conversion; GHZ curve
  slope-factor/angle-transition timing. No
  completeness claim on hashes alone.

## Phase: playthrough proof v6 (2026-12-22, Task 2, local only)
- v5 completion records replayed on current guest: ALL 6
  regressed, none completed (demo-sync physics diverged
  them early). Log playthrough-v6/replay-v5-on-current.txt.
  Every act below was re-planned on the current guest.
- Planner (dev harness only, pad bits, no cheats): new
  planner3 best-first + planner4 beam generations (macro
  actions incl autopilot variants, nav field, waypoint/
  lamppost subgoals, novelty/grounded/progress reserves,
  death/fall pruning, prefix seeding from best records,
  giant-ring/emerald modes). Dev-fast clone stripping of
  output-only state; FrameBuffer/VDP Vec-backed so clones
  stay small; records always replay-verified full mode.
- Guest fixes (reported separately): (1) boss activation
  gate - bosses waited at arena (SLZ boss was defeatable
  at x2807, LZ boss timed out pre-arena); unit test
  boss_waits_for_arena. (2) SBZ2 teleporter $72 actually
  teleports to next-numbered placement (was SFX only,
  route dead-ended x1944); unit test
  teleporter_destination_is_next_numbered; SBZ2 then
  completed in-act, validating pairing. SBZ3/FZ planner
  goals corrected to spring row/arena (dev only).
- Complete in-act 12/19, deaths 0, full-mode replay
  (playthrough-v6/complete-*.rle + replay-complete.sh/.txt):
  GHZ1 2479f r27, GHZ2 1796f r29, GHZ3 6686f boss8->0 r21,
  MZ1 3196f r35, MZ3 2991f boss8->0 r26, SYZ1 2315f r21,
  SYZ2 via giant ring (below), SYZ3 10140f boss8->0 r74,
  SLZ2 3775f r25, SBZ2 7827f r21, SBZ3 7239f ->FZ,
  FZ boss8->0 f907 + ending mode10 (continue-after).
- Bosses in-act 4/7 (GHZ3/MZ3/SYZ3/FZ; was 2/7).
  LZ3/SLZ3 bosses not reached in-act.
- Giant ring PROVEN: SYZ2 enter SS f2524 rings_before 99,
  emerald won (000001), exit f6218, return SYZ3. Separate
  record entered SS at 71 rings.
- Incomplete 7 (best_x vs v5): MZ2 2039=2039 lava-fall
  wall x2039 (objects $71/$52 unimplemented), LZ1 5959
  (3698) goal6736, LZ2 3887 (3032) goal4432, LZ3 2540
  (2559) fall y2325, SLZ1 8468 (4299) past signpost below
  y1842, SLZ3 2807=2807 spring $41@2808,976 wall,
  SBZ1 7441 (2999) goal8800. Planner limit vs guest:
  MZ2/SLZ3/LZ3 exact stalls across all configs incl
  prefix-seeded search = likely missing object/route
  behaviour; others beam diversity limits. No warps
  counted; warp use was diagnostic only.
- Completion records not pinned as unit tests: they only
  reproduce with the player-supplied ROM, which must not
  be baked into source; RLE roundtrip test exists, boss/
  teleporter helpers unit-tested, records + replay script
  pinned under sonic-verification/playthrough-v6/.
- Verification: build zero warnings default+dev-tools;
  tests 157 lib + 1 bin pass (both feature sets);
  hostcheck 0 errors; rom-check 19/19 levels, PLC 189/189,
  music 19/19, sfx 49/49, attribution 126/126, DAC 3/3;
  demo divergence unchanged GHZ pf1974 maxx7415.64/
  7385.96, MZ pf728 3195.97/3957.16, SYZ pf799
  1975.99/2840.14; SS demo GOAL1365 rings44 exit1463
  exact; title port568/capture660 100.0000%, GHZ
  port199/capture937 100.0000%; determinism x2 boot600
  740e966b/ec379659, demo0-600 69450e7a/d2779392
  unchanged; greps clean in guest (comments only), no
  ROM/assets in source. No git/commits/pushes/catalog.
- Completeness: NOT complete. 12/19 acts, 4/7 bosses,
  demos not full-length. Next: MZ2 $71/$52 + SLZ3/LZ3
  route objects, LZ/SBZ1/SLZ1 planner diversity.

## Phase: TASK 3+4 SS residuals + anim ids + final verification (2026-12-22, local only)

- SS Sonic spin: capture anim timeline (attract RAM
  9861-11279, object $09 frame46-50) gives segment duration
  vs |inertia|: 5f at rest, 4f moving, 3f above ~256, 2f
  above ~512, 1f above ~768. Stateful timer with duration
  max(1,(1280-|inertia|)>>8), init frame46, reproduces the
  capture frame sequence exactly on 90.7% of RAM frames
  (97.6% within the +-1 snapshot-lag window; fixed period 5
  matched 23.0%), incl. frame46 at RAM9958 / frame50 at
  RAM10438. Implemented in special.rs (ss_roll_duration,
  sonic_roll_idx, unit test); ss-level-select every-60
  frames (47,49,46 at gsp0) consistent with dur5.
- SS maze transform: cell screen position is floored, not
  +128-rounded. Capture sprite-buffer centres match floor
  exactly 36/36 (RAM10438) and 38/38 (RAM9900); rounding
  matched 8/36 and 9/38 and shifted most maze sprites 1px
  (the bulk of the old port600 diff). SS Sonic flip_x now
  from facing_left (capture render byte $85/status07 at
  RAM10438 vs $84 at 9958; ball shading was mirrored).
- SS pixel result: port120 vs attract9960 99.2718% (522px,
  Sonic bbox) -> 100.0000% (0px); port600 vs 10440
  93.1780% (4890px) -> 100.0000% (0px); port720 vs 10560
  also 100.0000%. No SS residual at the pinned pairs.
- SS late frames: fixed-offset pairs degrade from port780
  (63.94%) because capture lag repeats accumulate (image
  lag grows 2 -> 3+ frames; port720 state = RAM10557
  exactly, port900 = RAM10740, port1200 = RAM11040 in
  pos/vel/angle). Lag-aligned pairs: port779 vs 10620
  100.0000%, port837 vs 10680 99.9470% (38px), port897 vs
  10740 99.2243% (556px), port1197 vs 11040 97.3577%,
  port1377 vs 11220 97.3033%. Late diff is capture
  snapshot alignment plus a small BG/anim phase residual,
  not physics/demo drift. SS demo unchanged: GOAL at
  frame1365, 44 rings, exit (mode title) frame1463.
- Anim-script driving, additional capture-proven ids
  (attract RAM distributions + script frame/timing match,
  sonic-verification/task34/anim-distributions.txt):
  missile $23 anim0 hang frames0/1 speed7 / anim1 fly
  frames2/3 speed1 (transitions dur8/dur2); bumper $47
  anim0 idle frame0 / anim1 hit frames1,2,1,2 speed3 =
  16f cooldown; lava ball $14 and fireball $35 anim0
  script bytes 0,32,1,33 speed5 (transitions dur12).
  Previously wired: monitor, spring, crab, buzz, motobug,
  chopper, newtron, roller, $82/$85/$86. Still
  frame-counter with reason: ring $25 (global cycle,
  script does not describe capture), ring loss $37
  (selection/timing unproven), shield $38 (script matches
  capture but port never spawns the object; shield render
  is placeholder stars, needs spawn/render binding),
  explosion/animals/points (no valid anim offset, frame
  is state/value), platforms/blocks/spikes/spike-log
  (frame is subtype/orientation/state), scenery and
  other constant-anim or script-mismatch ids, bosses/
  capsule/signpost/lamppost (no capture selection
  evidence). Regression: title/GHZ pixel 100.0000%,
  demo step_align divergence unchanged exactly (below).
- Final verification (coordinator rerun, logs
  sonic-verification/task34/verify.log + replay-v6.log):
  build zero warnings default and dev-tools (forced
  recompile, 0 warnings); tests 158 lib + 1 bin pass both
  feature sets (was 157+1; new SS roll test); hostcheck
  0 errors; rom-check 19/19 levels, PLC 189/189, music
  19/19, SFX 49/49, attribution 126/126, DAC 3/3, animal
  12/12+11/11, $82/$85/$86 anim scripts 7/7/3; ROM MD5
  1bc674be034e43c96b86487ac69d9293; greps derive/unsafe/
  banned-std comments only in guest, no ROM/assets in
  source tree; determinism x2 boot600 frame 740e966b
  audio ec379659, demo0-600 frame 69450e7a audio
  d2779392, SS demo3 frame120 dc2d8ab2 frame600 f0c1153b
  audio 6c8577da; playthrough-v6 replay-complete.sh all
  12 full-mode records reproduce (GHZ1/2/3, MZ1/3,
  SYZ1/3, SLZ2, SBZ2 completed deaths0; SYZ2 giant-ring
  SS enter f2524 rings99 emerald 000001 exit f6218 to
  SYZ3; SBZ3 -> Final Zone; FZ boss 8->0 ending mode10);
  demo step_align finals unchanged GHZ pf1974 maxx
  7415.64/7385.96, MZ pf728 3195.97/3957.16, SYZ pf799
  1975.99/2840.14 (pf1994); SS demo GOAL1365/44/1463;
  pixel Sega settled port180-240 vs cap240 100.0000%,
  Presents port311 vs cap400 100.0000%, title port568 vs
  cap660 100.0000%, GHZ port199 vs cap937 100.0000%,
  SS port120/600 100.0000% (above).
- Frame times 3600f x3 hold-right full audio: GHZ1 mean
  1.886-1.908 p50 ~1.885 p99 2.20-2.86 worst 4.43, zero
  over 10ms; MZ1 mean 1.939-1.962 p50 1.923-1.926 p99
  2.69-2.98, worst 4.44 clean run, over-10ms spikes
  10.46@1144 and 34.66@772 at moving indices, identical
  final hash 813c3850; LZ1 mean 1.919-1.950 p50 ~1.920
  p99 2.27-2.84 worst 5.90, zero over 10ms; SBZ1 mean
  1.980-2.006 p50 1.976-1.986 p99 2.28-3.22 worst 5.26,
  zero over 10ms; heavy mean 2.052-2.086 p50 2.007-2.030
  p99 3.08-3.31, worst 5.74 clean run, spikes 17.31@1875
  and 27.72@1299 moving indices, identical hash a015057f.
  Zero reproducible frames over 10ms; solid 60fps (mean
  ~1.9-2.1ms, ~12% of the 16.667ms budget).
- Hardware acceleration posture unchanged, with evidence:
  host Vulkan draw_image present, render scale 1-4 from
  launch settings/config (lib.rs), is the accelerated
  path; SIMD chant PCM mixing via GamePKG simd_u32x4_add
  (sonic.rs) hash-identical; indexed GPU shader ops
  rejected (signed shader pipeline, pixel-identity risk,
  no benefit for a 320x224 software VDP at p50 ~1.9ms).
  Output pixel/audio-identical (hashes above).
- Completeness: NOT complete, and not claimed on hashes
  alone (Blast Corps lesson). Proven by reference
  evidence: Sega/Presents/title/GHZ/SS pinned frames
  100.0000% pixel-exact; SS demo capture-exact
  GOAL1365/44/exit1463 and SS pixel exact at 120/600/720
  (lag-aligned late pairs 97.3-100%); 12/19 acts completed
  in-act replay-verified full mode incl. giant-ring
  emerald (SYZ2, 99 rings) and ending (FZ); bosses 4/7
  in-act (GHZ3/MZ3/SYZ3/FZ); frame times above.
  Remaining: level demos not full-length (GHZ pf1974,
  MZ pf728, SYZ pf799 of pf1994, blockers in Task 1
  record); 7 acts incomplete (MZ2 2039 $71/$52 no
  behaviour, LZ1 5959, LZ2 3887, LZ3 2540, SLZ1 8468,
  SLZ3 2807, SBZ1 7441) and LZ3/SLZ3 bosses unproven
  in-act; SS late-frame BG/anim phase residual at
  lag-aligned pairs (up to ~2.7% at port1197/1377);
  anim-script driving partial (ids above, shield $38
  spawn/render unbound); GitHub/dedicated-repo/catalog
  deferred by Jeffrey's local-only direction; s1disasm
  checkout still blocked/untouched, GitHub-web-pages-only.
  No git/commits/pushes/catalog in this phase.

## Phase record: missing objects + shield (2026-12-22, local only)

Artifacts: sonic-verification/objects-v7/ (placements-objptr.txt,
capture-scan.txt, mz2*.log, lz3.log, verify.log,
demo-step-align.log, replay-complete.log, replan logs/records).
No git/commits/pushes/catalog; s1disasm untouched.

- $71 invisible solid block (ROM code $1141A): half-width
  ((subtype&$F0)+$10)>>1, half-height ((subtype&$0F)+1)<<3.
  Capture MZ demo sub$31 32x16, sub$11 16x16, frame 0,
  mappings $114B6 gfx $8680. Implemented static solid
  (stand + full-width side hit) in objects.rs; unit test
  dimensions/standing.
- $52 moving block (ROM $FDF8): subtype high nibble size/
  frame (mappings $1004A half-widths 16/32/32/64/48;
  capture MZ sub$41 width48 frame4, LZ sub$04 width16
  frame0), low nibble movement: 0 static, 1 horizontal
  oscillator x=origin-96-/+osc3, 2/4/9 wait-for-standing
  then 3/5/10, 3 move right 2px/f while stood on then
  static, 5 move right then oscillator, 6 fall, 7
  button-wait (static, trigger flag unbound), 8 vertical
  oscillator y=origin-128-/+osc7, 10 slide right while
  stood on (provisional). Top y-8, carry dx/dy. Unit tests
  oscillator positions and wait/move transitions.
  Zone map/gfx variants (LZ $100A0/$43BC, SBZ gfx) not yet
  bound; rendering uses attribution default.
- MZ2 verdict: guest gap fixed, planner limit remains.
  Warp diagnostic (disclosed, not completion) from lamppost
  1920,668 holding right with jumps traverses the
  $71/$52 pairs and reaches x3419 deaths0; planner4 from
  start/prefix still best_x 2039 in 150s configs (beam
  converges on lower route at the lava-fall wall).
- $57 rotating spoke platforms (ROM $10782, capture
  ls-lz2): parent outer platform frame1 radius
  subtype-low*16, children frame0 at radii stepping 16
  to frame2 centre, angle -=2/frame (capture delta -120
  units/60f), subtype high nibble initial angle, flip
  reverses. Implemented parent+children, top-only
  standing/carry (side collision blocked SYZ/SBZ replay
  routes; SBZ3 replay restored after top-only change).
  Unit test spawn radii/angle sync. LZ map/gfx variant
  ($1095E/$0310) not yet bound.
- LZ3 verdict: guest gap ($57) implemented; route not yet
  planner-proven. Spoke centres 2400/2560/2720,768 over
  spike floor 768; warp diagnostics die on spikes at
  x2336-2341 without correct jump timing, planner4
  best_x 2520 fall y2313. $61 LZ block implemented as
  static solid (button sliding unbound); $63 conveyor/
  water-current behaviour still provisional/undecoded.
- SLZ3 spring $41 x2808,976 subtype$10 flip_x: spring
  direction is correct (launches left, by ROM subtype/
  flip handling and SYZ analogy); wall x2816-2832
  y784-1016 cannot be jumped from floor y992. Warp
  diagnostic holding right loops spring->slope->wall
  best_x 2791. Bypass is upper/lower route, not through
  spring/wall. Related fixes: $5D fan now horizontal wind
  (ROM $114FC range fan-80..+160 facing, y fan-96..+16;
  push magnitude provisional), $5A circling platforms now
  four quadrant phases radius64 direction by subtype bit2
  (ROM $10D5A, radius provisional), $53 collapsing floor
  solid width32 top y-8, falls after 30f stood on.
  $5B staircase still unimplemented. SLZ3 arena not yet
  reached; verdict planner/route + provisional fan/
  circling parameters, not a spring bug.
- Shield $38: spawn-ensure when player.shield active
  (monitor subtype4), follows Sonic centre (ROM $141A0
  routine2), anim0 script $1434C speed1 frames
  1,0,2,0,3,0 wired in drive_object_anims, renders via
  attribution mappings $143B2/gfx $0541 (placeholder stars
  now invincibility only), deletes when shield flag
  clears on hurt. Capture MZ demo slot6 centred, frame
  cycle duration2. Unit test follow/despawn. Routine4
  orbit/invincibility variant not decoded.
- Regression: build zero warnings default + dev-tools;
  tests 163 lib + 1 bin pass both feature sets (was
  158+1; +5 object tests); hostcheck 0 errors; rom-check
  19/19 levels, PLC 189/189, music 19/19, SFX 49/49,
  DAC 3/3, attribution 126/126; demo step_align
  unchanged GHZ pf1974, MZ pf728, SYZ pf799; SS demo
  GOAL1365/44 rings/exit1463; pixel title/GHZ/SS120/
  SS600 100.0000%; determinism x2 boot600 frame
  740e966b audio ec379659, demo0-600 frame 69450e7a
  audio d2779392 (hashes unmoved); greps derive/unsafe/
  banned-std comments only, no ROM/assets in source.
  Frame times in verify.log: means ~1.86-2.06ms, MZ1
  over-10ms host spikes at moving indices, identical
  hashes (non-reproducible).
- Playthrough replay honesty: v6 complete records no
  longer all reproduce under the new object behaviours.
  Still complete: GHZ1/2/3, MZ1/3, SYZ2 giant-ring,
  SBZ3->FZ, FZ. SYZ1 replanned complete from 1800f
  prefix (objects-v7/syz1-replan.rle, 4760f). Not
  reproduced/replanned yet: SYZ3 (best_x 11231, boss
  unproven in replay), SLZ2 (stuck 5879), SBZ2 (death
  6015,753; replan prefix stuck 3753,512). These records
  exploited previously-missing/inert objects; do not
  claim 12/19 replay-verified until replanned.
- Remaining gaps: MZ2/LZ3/SLZ3 planner completion,
  $52 low7/low10 exact behaviour, $52/$57 zone art
  variants, $61 button sliding, $63, $5B staircase,
  fan push magnitude/timer, circling radius/phase exact,
  shield routine4, SYZ3/SLZ2/SBZ2 replan, level demos
  full-length. NOT complete.

## Demo sync v7 record (2026-12-22, local only)
Artifacts: ~/workspace/sonic-verification/demo-v7/
(match.py/dedup.py exact-velocity alignment, per-fix
step_align logs, final-step-align.txt, pixel dumps).
No git/commit/push/catalog. s1disasm untouched.

Guest fixes, each capture-evidenced:
- Width radius 7 at height14 (capture width byte always
  9@h19, 7@h14, all demos); synced at height changes.
- Wall/push sensor offset 11, hit only when embedded
  d<0 (GHZ pf791 face2368 stop2357.43; MZ pf651
  face1344 stop1333.88 vx701=957-256; SYZ pf783
  face1056 stop1045.53; MZ shaft pf659-661 dist0 vx
  accumulates 24/48/72, no zeroing).
- React half-height height-2 (SYZ spring pf797 dy25=
  8+19-2; GHZ spring pf1289 dy20=8+14-2).
- Leaving solid-object span -> airborne same frame
  (SYZ pf429 x561.35 vx1071 airborne, pf431 vy112).
- Air drag arithmetic shift xvel>>5 (SYZ pf480-481
  vx-272->-263).
- Roll entry only Down without Left/Right (SYZ pf528
  Down+Left gsp-685 no roll, pf533 Down-only rolls);
  control lock does not block roll entry; ground
  friction applies during control lock (SYZ pf531-533
  gsp4096->4084 after horizontal spring).
- Spring push-out word-move: horizontal spring_x+-11
  (SYZ pf530 x547.68, spring536), vertical
  spring_y-+20 (GHZ pf1289 y612.59 spring632, SYZ
  pf797 y564.59 spring584); vertical spring gsp=xvel
  (GHZ gsp308=vx, SYZ gsp0=vx).
- Bumper: speed1792 normalized, centre 2px below
  origin, gsp retained, trigger |dx|<=17 (SYZ pf869
  vx-721 vy-1638 gsp-1904; pf880 vx1512 vy-952;
  no bounce dx-18).

Demo results (step_align pf1994, before -> after):
- GHZ err>24 pf1974 -> pf1974, maxx 7415.64 ->
  7413.07 / capture 7385.96. NOT full-length.
  Intermediate (pre-drag-shift) no err>24, maxx
  7386.38, end dgsp+31; drag shift is capture-proven
  in SYZ and re-exposed channel angle timing.
  Blocker: channel angle transition 1 step late
  pf1855/56 (port g1708 ang16, capture ang2c),
  dgsp accumulates, launch pf1969-74 port angE0
  vx2082 vs capture angC8 vx1260. Floor-sensor +-9
  experiment: no improvement, reverted.
- MZ err>24 pf728 -> pf728, maxx 3195.97 -> 1512.70
  / 3957.16 (post-divergence route now hurt pf760;
  baseline maxx was post-divergence luck). NOT
  full-length. Blocker chain: pf582 swinging-platform
  landing port vx950 vs capture938 (air accel+24 vs
  +12; other platform landings SYZ pf422/MZ pf475
  prove port order, so rule unknown), dx/dy offset
  into pf650 wall, shaft wall vx zeroing pf661/665
  vs capture pf662, slope landing pf696 angle04 vs
  capture FC, jump pf704 vx295 vs667, platform side
  hit pf708 missed.
- SYZ err>24 pf799 sustained879 -> pf896 sustained896,
  maxx 1975.99 -> 1973.99 / 2840.14. NOT full-length.
  Exact/near-exact through spring pf529-533, wall/
  spring pf785-799 (gsp0), bumper pf869. Blocker:
  ceiling-run gsp-1890 vs capture-1904, second bumper
  pf881 port vx1228 vy-1305 vs capture pf880
  vx1512 vy-952 (dy offset -4.8 at bounce), err>24
  pf896 dy-24.82.

Regression: build zero warnings default + dev-tools;
tests 163 lib + 1 bin pass both feature sets;
hostcheck 0 errors; rom-check 19/19 levels, PLC
189/189, music 19/19, SFX 49/49, DAC 3/3; SS demo
GOAL1365 rings44 exit1463 exact; pixel title
port568/cap660, GHZ port199/cap937, SS port120/
attract9960 all 100.0000% (0 diff px); determinism
x2 boot600 frame740e966b audio ec379659, demo0-600
frame69450e7a (unmoved) audio 2de12b61 (moved from
d2779392, frame/rings identical; SFX timing from
react/spring changes, not re-pinned as proof);
frame-time GHZ1 3600f x2 mean1.89-1.91ms p99
2.76-2.86 worst9.03 clean run, one 18.20ms host
spike at moving index, identical hash 66af75db,
zero reproducible >10ms; greps derive/unsafe/
banned-std comments only in guest.
Completeness: NOT complete. Level demos not
full-length; blockers above exact.

## Phase: playthrough proof v7 (2026-12-22, local only)

Artifacts: sonic-verification/playthrough-v7/ (complete-*.rle,
replay-complete.sh/.txt, batch_*.sh, logs/, *-dis.txt ROM
disassembly notes). No git/commits/pushes/catalog in this
phase; s1disasm untouched.

- Inherited killed attempt: batches a/b replanned most acts
  on the demo-v7 guest (v6 records all regressed); guest
  diff vs backup-src-preplanner was dev-only
  (sonic.rs dev_strip_level planner flag, main.rs planner).
- Planner4 (dev only) fixes: on-object reserve/bonus,
  boss-fight proximity + past-capsule penalty, fell-past-
  goal penalty, prefix waypoint skipping, flags in
  diversity key, nav cells for new solid ids. These
  cracked LZ3 and MZ3 (boss 8->0 in-act) and SLZ1.
- Guest fixes, ROM-disassembly evidenced (ObjPtr table
  $D382, entry id-1; capstone tool-only):
  $59 elevator ($10AD2/$10B0A table: stand-triggered
  up/down/diag, travel 2*table byte<<2, subtype>=$80
  spawner period (subtype&$7F)*6 spawning $0E);
  $5B staircase ($10E90: 4 steps, offsets ramp
  [v,v/2,v/4,v/2] to $80 after stand/contact timers;
  single stepped solid, render approximation);
  $46 MZ block ($E7D0 static/oscillator/falling solid)
  + $51 breakable brick ($FC92);
  $69 SBZ trapdoor ($15730), $6C disappearing platform
  ($15FF8), $70 girder ($1652A cycle table $16608).
  Unit tests for each. SLZ2 record regressed under the
  correct elevator and is being replanned.
- Complete in-act replay-verified full mode so far:
  GHZ1/2/3 (boss), MZ1, MZ3 (boss), SYZ1, SYZ2 giant
  ring emerald (89 rings), SYZ3 (boss), LZ1, LZ2,
  LZ3 (boss), SLZ1, SBZ2, SBZ3, FZ (boss + ending).
  Remaining: MZ2, SLZ2, SLZ3 (+boss), SBZ1.
- Final v7 result (supersedes "remaining" above):
  MZ2 completed (beam256/seg16 config, 9427f replay,
  rings 32) and SLZ2 completed (upper seesaw route
  waypoints, 2078f, rings 27) after the draft record.
  17/19 acts complete in-act, deaths 0, replay-verified
  full mode on final guest (replay-complete.txt):
  GHZ1 1826f, GHZ2 1487f, GHZ3 1973f boss 8->0,
  MZ1 5969f, MZ2 9427f, MZ3 2613f boss 0,
  SYZ1 3050f, SYZ2 giant ring (enter f4986, 89 rings,
  emerald 000001, exit f5976 into SYZ3), SYZ3 3654f
  boss 0, LZ1 6150f, LZ2 4841f, LZ3 3367f boss 0,
  SLZ1 3247f, SLZ2 2078f, SBZ2 6366f, SBZ3 5271f
  into FZ, FZ boss 0 + ending=1 (mode 10 at 4000f).
  Bosses in-act: GHZ3, MZ3, SYZ3, LZ3, FZ = 5 of the
  6 act bosses (SLZ3 boss not reached in-act).
- Incomplete, planner-limit verdicts (not proven guest
  gaps): SLZ3 best_x 2805 middle spring wall / 2677
  lower seesaw gate across ~10 searches (configs A/B,
  waypoints upper+lower, prefixes); warp diagnostic
  from staircase 3472,1480 traverses to 7413,1439,
  boss arena unreached. Seesaw double-trigger timing
  (ball side flip) is the suspected planner gate.
  SBZ1 best_x 7487 lower route across ~8 searches;
  warp diagnostic from 7600,1300 completes to signpost
  8802, so the end segment is traversable in guest;
  reaching it in one beam is the limit. $6E/$6F and
  other SBZ ids remain inert/unimplemented; $4C lava
  geyser spawner decoded, not implemented.
- Regressions (verify-v7.log, step-align-v7.txt):
  builds zero warnings default + dev-tools; tests
  167 lib + 1 bin both feature sets; hostcheck 0;
  rom-check 19/19; determinism unchanged boot600
  740e966b/ec379659, demo0-600 69450e7a/2de12b61;
  SS demo GOAL f1365 rings 44 exit f1463; pixel pins
  title/GHZ/SS120/SS600 100.0000%; step_align
  unchanged GHZ pf1974 / MZ pf728 / SYZ pf896;
  guest greps comments only, no ROM/assets in source;
  frametimes mean ~1.9ms, one SBZ1 run had 2
  non-repeating host spikes (worst 28.064ms; repeat
  run same hash worst 4.568ms, 0 over 10ms).

## Final verification (coordinator rerun, 2026-12-22, local only)
- Build zero warnings; tests 167 lib + 1 bin pass, default
  and --features dev-tools. Hostcheck 0 errors vs GamePKG
  0.1.38. rom-check 19/19 levels, PLC 189/189, music
  19/19, SFX 49/49; ROM MD5 1bc674be034e43c96b86487ac69d9293
  (REV00). Greps: derive only in dev bin main.rs, unsafe
  comments only in guest, no ROM/assets in source.
- Determinism x2 boot600 frame 740e966b audio ec379659.
- GHZ1 frametimes 3600f: mean 1.870-1.887ms, p50 ~1.87,
  p99 2.17-2.42, worst 5.132ms, over10ms 0, identical
  hash 66af75db. Zero reproducible frames over 10ms;
  solid 60fps (~11% of 16.667ms budget). Hardware
  acceleration posture unchanged: host Vulkan draw_image
  present scale 1-4 is the accelerated path; SIMD chant
  mixing hash-identical; GPU shader ops rejected (signed
  shader pipeline, pixel-identity risk, no benefit at
  p50 ~1.9ms software VDP). Output pixel/audio-identical.
- Playthrough v7: 17/19 acts complete in-act, deaths 0,
  replay-verified full mode (playthrough-v7/complete-*.rle
  + replay-complete.sh/.txt). Bosses in-act GHZ3/MZ3/SYZ3/
  LZ3/FZ (5/6 act bosses; SLZ3 boss unreached). Giant-ring
  emerald SYZ2 (89 rings, SS enter f4986, emerald 000001,
  exit to SYZ3) and ending (FZ boss 0, ending=1) proven.
  Incomplete: SLZ3 best_x 2805, SBZ1 best_x 7487 —
  planner-limit verdicts with warp-diagnostic traversals,
  not proven guest gaps.
- Pixel 100.0000%: Sega, Presents, title, GHZ, SS pinned
  pairs. SS demo capture-exact GOAL1365/44/exit1463.
  Level demos NOT full-length: GHZ pf1974, MZ pf728,
  SYZ pf896 of pf1994, exact blockers in demo-v7 record.
- Completeness: NOT complete, not claimed on hashes alone
  (Blast Corps lesson). Remaining: SLZ3/SBZ1 in-act proof
  + SLZ3 boss; level-demo full-length sync (GHZ angle-
  transition timing, MZ pf582 accel rule, SYZ ceiling-run
  gsp); SS late BG/anim phase <=~2.7% lag-aligned;
  unimplemented objects $4C/$6E and SBZ $66-$68/$6A/$6B/
  $6D/$6F (inert), zone art variants $52/$57, shield
  routine4 orbit; GitHub/dedicated-repo/catalog deferred
  (local only); s1disasm checkout blocked/untouched.

## Phase v8 — remaining objects, demo physics, planner5, replan (2026-12-22)

Jeffrey: push phase update to the dedicated Sonic repo as
SirDorksAlot, continue to 100%, solid 60 fps, hardware
acceleration where it genuinely helps, **do not touch
GamePKG_Ports**. Push checkpoints in this phase were blocked by
a fresh execution-risk flag on inspecting the Sonic clone tree;
clone processing stopped pending renewed plain-words approval,
so this phase's work is integrated locally and not yet pushed.
Last verified pushed state remains main `64957ba`.

### Planner / acts
- Dev-only planner5: persistent best-first frontier, island
  reserves, elite archive + stagnation restarts, visited
  signatures, fine-timing macros, mechanism bonuses (seesaw,
  boss, elevator, tube mouth, underwater air), nav-field fixes.
  Root nav bug: wall-face cells were standable, converging
  search on SLZ3's impassable middle spring wall.
- Guest gaps found by replanning and fixed with ROM evidence:
  SBZ $66 wheel grab (SolidObject pushing bit, grounded
  side-push to centre∓48; was standing + centre∓59 pinning
  SBZ1 x1365), MZ $31 block (real travel table/widths/button
  behaviour; was 32×32 oscillator), MZ $30 platform (offset
  144 start, button latch, oscillator types), SBZ $72
  teleporter (ROM waypoint table $168AC, tube transport,
  50-ring subtype-7 gate, arrival velocity; was invented
  instant teleport). $30/$31 fixes invalidated the prior MZ3
  record; MZ3 was replanned and completes again (frame 2438,
  boss 0, rings 27).
- **16/19 acts replay-verified complete in-act** on the final
  guest (pad bits only, deaths 0, no cheats/warps): GHZ1/2/3,
  MZ3, SYZ1/2/3, LZ1/2/3, SLZ1/2/3, SBZ2, SBZ3, Final Zone.
  SLZ3 boss and SBZ2 teleporter route now proven; giant-ring
  emerald and ending re-proven. Bosses hit to 0: GHZ3, MZ3,
  SYZ3, SLZ3, FZ; LZ3 boss auto-defeats on fight timer
  (boss_min_hits 7) before capsule.
- Incomplete: MZ1 (best_x 4085; wall column x~3973–3989 +
  ceiling slab), MZ2 (gate1 pillar; apex feet 801 vs top 804,
  centre pinned x1621 — possible guest side-collision/ceiling
  inaccuracy or unfound route; needs capture evidence), SBZ1
  (best_x 6934; final lower segment x6934→8800 not found;
  disclosed warp diagnostic traverses east of x4800 in-guest,
  never counted).

### Demo sync (pf1994, first err>24)
- ROM fixes: AnglePos quadrant boundaries (floor $E0–$20,
  left $21–$5F, ceiling $60–$A0, right $A1–$DF), ROM FindWall
  for wall quadrants / FindFloor for ceiling, platform
  pre-landing ($2F/$56 feet within top−5..top+10), no air drag
  in hurt knockback. Floor-quadrant FindFloor was tried and
  reverted: flipped full block at GHZ flat ground gives dist17
  and wrongly ungrounds Sonic vs capture — unresolved ROM/data
  paradox, recorded.
- GHZ pf1974 → **pf1911** (sustained pf1925): channel gsp
  sequence now correct through gsp2028, but ~1.5px entry offset
  makes angle transitions late, accumulating dgsp+91.
- MZ pf728 → **pf1102** (sustained pf1110): platform
  support/leave timing ~pf1010 vs capture pf1014, then slope
  gsp accumulation.
- SYZ pf896 → **pf917** (sustained pf947): ceiling-run gsp
  −1918 vs capture −1904, second-bumper dy offset.
- SS demo remains capture-exact (GOAL 1365, rings 44, exit
  1463). Level demos are **not** full-length yet.

### Objects / residuals
- Implemented: $4C lava geyser + $4D column, $66 wheel, $67
  orbit disc, $68 conveyor zone (invisible), $6A electric orb,
  $6B sliding door, $6D flame jet, $6E spark, $6F waypoint
  platform chain, shield $38 routine-4 stars/orbit, $52/$57
  zone art variants + $52 movement, $30/$31 MZ, $72 teleporter.
  Attribution 125/125.
- Remaining approximations: $4C subtype-0 parent launch (no
  placements), $6A/$6D exact React sizes, $6B MZ branch (no MZ
  placements), $57 exact React/standing, $52 type3/5 wall stop
  (512px guard), $30 type-3 toggle simplification, button hold
  timing, $46 width. SS late BG/anim phase measured ~2.6–2.7%
  and evidenced as capture-lag/deformation artifact, not a
  proven port bug; early SS pins stay 100.0000%.

### Verification (final guest, fresh binary)
- 178 lib + 1 bin tests pass, zero warnings, hostcheck
  0 errors, guest greps clean (derive/unsafe/banned std only
  comments/dev), rom-check 19/19 levels, 189/189 PLC, 19/19
  music, 49/49 SFX, DAC 3/3, attribution 125/125.
- Pixel pins title/GHZ/SS120/SS600 100.0000% (0 diff) on the
  final binary; Sega/Presents pins unchanged from prior phase.
- Determinism: boot600 frame 740e966b audio ec379659;
  demo0-600 frame 69450e7a audio 2de12b61; SS120 dc2d8ab2,
  SS600 f0c1153b (twice identical).
- Frame times fresh/unloaded, 3600×3: GHZ1 mean 1.86–1.88 ms,
  MZ1 1.89–1.92, LZ1 1.86–1.88, SBZ1 1.85–1.86, heavy
  2.01–2.02; p99 ≤3.09 ms; zero reproducible frames >10 ms
  (two non-repeating host spikes: LZ1 run1 26.2 ms ×2, heavy
  run2 12.4 ms; repeat runs zero). Solid 60 fps.
- Hardware acceleration posture unchanged: host Vulkan
  draw_image present is the accelerated path, SIMD chant
  mixing hash-identical, GPU shader ops rejected with reason.

**Honest completeness: not complete.** 16/19 acts, demos not
full-length, residual object approximations above, no signed
package, no catalog entry, phase-v8 not yet pushed (clone
execution-risk approval pending). Next: renewed approval to
process the clone and push; MZ1/MZ2/SBZ1 completion; demo
blockers above; residual object exactness; signed-package run
only when Jeffrey directs it.

## Phase v9 — remaining acts, $32 button fix (2026-12-22/23, local only)

Local work only: no git, no GitHub clone processing, no
GamePKG_Ports, no parked ports, no signing/packaging. ROM
REV00 MD5 `1bc674be034e43c96b86487ac69d9293`, never copied
into source. Artifacts in
`~/workspace/sonic-verification/phase-v9/acts/`.

### MZ2 gate1 capture evidence and guest fix

- MAME `genesis` NTSC level-select captures (offset 930:
  port frame f -> MAME 930+f) of the gate1 area, plus ROM
  disassembly, decide the v8 question: the pillar/$46
  geometry was not the guest bug. Capture jump from the
  button floor (centre 844.26) apexes at centre 813.54
  (ceiling column underside 800), and running jumps pin at
  centre x1621 / fall to the pit x1653,y1036, matching the
  guest. The $30 platform is two objects in RAM (parent
  routine 6 solid at y920, child routine 8 visual
  oscillating y874-936); guest single solid top 864 is
  correct for collision.
- The real guest inaccuracy was the $32 button. ROM $BD2E:
  y += 3, SolidObject d1=$1B (half-width 16+11), d2=d3=5,
  standing top = placement y-2 (MZ2 gate button 1551,856
  -> top 854), button byte set while Sonic stands on it.
  Capture `v9-jump-btnr`: Sonic stands feet 854.5 on the
  button and the $30 platform lowers y920 -> y1064.
  Guest previously had default 8x8 at placement y (top 848)
  and no solid interaction, so walking the floor (feet 863)
  never triggered `standing_on` and the platform never
  lowered. Fixed in `objects.rs` (width 16, height 5,
  y+3, `solid_interact` every frame, press on stand) with
  unit test `mz_button_32_solid_top_presses`.
- With the fix the gate sequence works in-guest: pin at
  x1524, jump onto the button, platform lowers, ride to
  (1621,989), east pit (1653,1036) or west lower route
  (1198,1164 / 1299,1141). The onward route east of the
  pit / lower gap (x1650-1761, floor 1270) was not found
  this phase: east wall x1762 top 836, pillar lower top
  1062 vs jump apex feet 1063 from floor 1126, platform
  bottom 1120 blocks the shaft. MZ2 best_x 1653, not
  complete. Slab-top hypotheses were disproven: the slab
  entry $4001 is sides/bottom-solid only, no top bit, so
  nav standable cells above it were a heuristic leak.

### Planner (dev harness only)

- `--probe-step` option; NavField standable cells for
  $66/$67/$6B/$6F placements, $6F spawner chain path cells
  from guest group origins/corners, mechanism-proximity
  bonus extended to $52/$53/$66/$67/$69/$6B/$6C/$6F/$71.
  Pad bits only; disclosed warps diagnostic only, never
  counted. SBZ1 chain boarding reached airborne best_x
  7086/7324/7444 on the pre-fix guest, but that record is
  invalidated by the button fix (see below) and was never
  a counted completion.

### Record invalidation and replans (honest)

The $32 fix invalidates prior records that walked through
buttons. Replay of the v8 16-act set on the fixed guest:
GHZ1/2/3, SYZ1, SYZ2 giant-emerald, LZ2, SLZ1/2/3, SBZ2
(completes frame 5787), FZ ending still verify; MZ3, SYZ3,
LZ1, LZ3, SBZ3 do not. Replans (600 s wall lanes):
SYZ3 re-completed (frame 3806, rings 17, deaths 0, boss 0,
`phase-v9/acts/complete-syz3.rle`, replay-verified).
MZ3 (best_x 2037), LZ1 (best_x 5365), LZ3 (best_x 6645),
SBZ3 (best_x 3061), SBZ1 (best_x 2997 from scratch; prior
6934 record invalid), MZ1 (best_x 4085, player 3957,852),
MZ2 (best_x 1653) remain incomplete.

**12/19 acts replay-verified complete in-act** on the
current guest (deaths 0, no cheats/warps counted): GHZ1/2/3,
SYZ1/2/3, LZ2, SLZ1/2/3, SBZ2, Final Zone. Giant-ring
emerald and ending proven. Bosses hit to 0: GHZ3, SYZ3,
SLZ3, FZ. This is fewer than v8's 16/19 because the guest
is more accurate; the v8 count rested partly on walking
through solid buttons.

### Verification

- Build release and release+dev-tools clean, zero warnings.
  179 lib + 1 bin tests pass in both feature sets (one new
  $32 test). Hostcheck 0 errors. Rom-check 19/19 levels,
  189/189 PLC, 19/19 music, 49/49 SFX, DAC 3/3,
  attribution 125/125. Guest greps: derive/unsafe/banned
  std only in comments.
- Determinism/pixel: boot600 frame 740e966b audio ec379659,
  demo0-600 frame 69450e7a audio 2de12b61 (unchanged);
  SS120/SS600 dumps byte-identical to v8 pins
  (100.0000%). SS demo GOAL frame 1365, 44 rings, exit
  1463 exact. Demo traces identical through frame 2100,
  so step-align is unchanged: GHZ pf1911, MZ pf1102,
  SYZ pf917 first err>24 of pf1994. Level demos still not
  full-length.
- Frame times not re-measured unloaded this phase; no
  guest hot-path change beyond $32 solid interaction.

**Honest completeness: not complete.** 12/19 acts, demos
not full-length, residual approximations as v8, no signed
package, no catalog entry, local only. Next: MZ1/MZ2/SBZ1
routes, MZ3/LZ1/LZ3/SBZ3 replans on the fixed guest, demo
blockers.

## Phase v10 — acts recovery, segment chaining (2026-12-23, local only)

Local work only: no git, no GitHub clone processing, no
GamePKG_Ports, no parked ports, no signing/packaging/tagging.
ROM REV00 MD5 `1bc674be034e43c96b86487ac69d9293`, never
copied into source. Artifacts in
`~/workspace/sonic-verification/phase-v10/acts/`. Pad bits
only; warps diagnostic only, never counted. Completion
claims below are full-mode replay, deaths 0.

### Recovered acts (12/19 -> 15/19)

- MZ3: screening old records found
  `phase-v8/replan-g/complete-mz3.rle` (not the v8
  replan-a record, which still fails) verifies on the
  current guest. Copied to `phase-v10/acts/complete-mz3.rle`:
  completed frame 2438, rings 27, boss_min_hits 0,
  best_x 6664, player (6664,594).
- LZ3: segment-chained. Prefix `phase-v9/acts/lz3-replan2.rle`
  (6645,1229), segment east to (7762,1231) best_x 7893,
  then chain segment to the capsule. `complete-lz3.rle`:
  completed frame 7585, rings 0, boss_min_hits 8,
  best_x 8385, player (8385,189). The boss activates,
  flees upward and auto-defeats on its fight timer with
  hits still 8; capsule/act-clear follows. This is the
  ROM boss behaviour, not a hit-to-zero boss kill.
- LZ1: segment-chained from an earlier prefix (the v9
  record ends just before a drowning death). Truncated
  prefix at frame 2000 (4287,726), chain to (6373,344)
  best_x 6373, final segment via (6540,520) to the
  signpost. `complete-lz1.rle`: completed frame 4756,
  rings 25, best_x 6736, player (6736,252).

**15/19 acts replay-verified complete in-act** on the
current guest (deaths 0, no cheats/warps counted):
GHZ1/2/3, MZ3, SYZ1/2/3, LZ1/2/3, SLZ1/2/3, SBZ2,
Final Zone. Giant-ring emerald (SYZ2) and ending (FZ)
proven. Bosses hit to 0: GHZ3, MZ3, SYZ3, SLZ3, FZ;
LZ3 boss auto-defeats on timer (hits 8). Full replay
record: `phase-v10/acts/replay-v10.txt` via
`replay-v10.sh`.

### Remaining acts and exact blockers

- MZ1 best_x 4085, player (3957,852) wall/slab trap.
  Upper-slab and lower-route segment chains (multiple
  900 s lanes, several planner configurations) all
  return to the trap; nav goal_dist leaks to ~18-19
  through the slab. Warp diagnostic east of the gate
  (4832,680) completes to the signpost in 539 frames,
  so the blocker is the single wall/slab gate, not the
  east segment. Warp record not counted.
- MZ2 best_x 1653. Gate sequence works (button ->
  platform lowers -> ride (1621,989)); upper route
  reaches (1614,802)/(1618,815) on/near the $46 block
  but not the lamppost (1920,650); lower lava route
  does not progress east of the pit. Warp diagnostic
  (1920,650) completes to the signpost in 1699 frames;
  blocker is the gate crossing only. Not counted.
- SBZ1 best_x 8512, player (8512,1912) furthest-east
  record; nav-best (7085,1525). Segment chaining from
  the spring segment (5770,1581, best_x 6669) reaches
  east low ground past the signpost x (8800,840) but
  ~1070 px below it; the collapsing-floor/monitors
  upper line (7520-8176, ~1300) is not held. Records
  ending (7743,1768)/(8507,1911) are frontier traps
  (all children die or are pruned).
- SBZ3 best_x 3061 intended route; NOT complete. A
  guest ceiling route completes (frame 518-604,
  best_x ~3560, run on ceiling top y~-20 to the spring
  row), but MAME level-select replication at offsets
  1121/1125/1127 does not reproduce it: MAME jump apex
  centre y~14.7, Sonic hits the east wall x3061 and
  falls to y108, while the guest slope jump
  (vy -2019 at (2826,113), gsp 935) apexes centre
  y~-32. State also differed (MAME gsp 864), so no
  guest fix was made on this evidence alone; the
  candidate is kept as `sbz3-ceiling-candidate.rle`
  and explicitly not counted. Planner now prunes
  y<0 states so search finds the intended west/down
  route; intended-route lanes reach west (2585,227) /
  door (2687,114) but not down/east. Warp diagnostic
  (3300,900) also fails (best (3615,1086), furthest
  (4337,1261)), so the east spoke/button/spring
  segment is itself unproven. A slope-jump/grounded
  yvel guest inaccuracy at this gate remains a
  capture-evidence question for a future phase.
- The final batch of 900 s lanes (MZ1 lower, MZ2 lower,
  SBZ1 segment to 7600, SBZ3 west) was killed by a
  service restart at wall ~640-874 s with no records
  written; last best states are in the lane logs.
  This is an interruption, not a completion or a
  disproof of those routes.

### Planner / guest changes

- Guest: only `ObjectManager::buttons_mask()` accessor
  in `objects.rs` (no behaviour change). No guest fix
  this phase; no records invalidated.
- Dev harness/planner only (`main.rs`): `--plan-target`
  segment mode with `--plan-prefix` chaining,
  `--fast-replay` screening (claims still full-mode),
  macros 21 (tap-and-stay) and 22 (jump-then-dir),
  mechanism-state visited signature (platform/block/
  door travel state + global buttons mask), `--nav-path`
  route analysis, furthest-x record + elite print on
  failure, ceiling-state penalty then prune (y<0),
  tighter waypoint advance (72x112 box; the old
  112x160 box let wall traps claim waypoints), and
  Euclidean terms in priority/progress so nav-distance
  leaks through walls cannot monopolise the frontier.

### Verification

- Build release and release+dev-tools clean; 179 lib +
  1 bin tests pass in both feature sets. Hostcheck
  0 errors. Rom-check 19/19 levels, PLC 189/189,
  music 19/19, SFX 49/49, DAC 3/3, attribution
  125/125. Guest greps: derive/unsafe/banned std only
  in comments; no ROM/assets in source tree.
  (`phase-v10/acts/final-verify.log`)
- Determinism x2: boot600 frame 740e966b audio
  ec379659; demo0-600 frame 69450e7a audio 2de12b61
  (unchanged). Pixel pins title/GHZ/SS120/SS600 all
  100.0000% (0/71680 px diff). SS demo GOAL frame
  1365, 44 rings, exit 1463 exact.
- Demo step-align regenerated on the current guest
  (`phase-v10/demo-align/`, `demo-step-align.txt`):
  unchanged first err>24 GHZ pf1911, MZ pf1102,
  SYZ pf917 of pf1994. Level demos still not
  full-length.
- Frame times: means ~1.88-1.97 ms (heavy ~2.02-2.11),
  p50 ~1.86-1.95 ms; clean runs zero frames >10 ms.
  Post-restart host contention produced non-repeating
  spike clusters at differing frames with identical
  final hashes; no reproducible guest frame >10 ms
  was observed, and the guest hot path is unchanged
  this phase. (`frametimes-repeat.txt`)

**Honest completeness: not complete.** 15/19 acts,
MZ1/MZ2/SBZ1/SBZ3 incomplete with blockers above,
level demos not full-length, SBZ3 ceiling route
capture-disproven and uncounted, residual object
approximations as v8/v9, no signed package, no
catalog entry, local only. Next: MZ1 wall/slab and
MZ2 gate route or capture evidence, SBZ1 upper-line
segment, SBZ3 intended route plus slope-jump capture
comparison, demo blockers.

## Phase v11 (2026-12-23, local only)

### SBZ3 slope-jump resolved: standing span d1 = width+11

Matched-state MAME capture (`captures/v11-sbz3-off1125`,
RAM 1400-1700): jump frame 1510 x2822.48 y113 vx920
vy-1664 gsp920 angle00, apex centre y~14.7. Guest before
the fix: x2826.8 y113.6 vx861 vy-2019 gsp935. Cause was
not slope projection (demo RAM scan confirms ROM projects
ground velocity on shallow angles): Sonic runs on the
$6B door 2688,192 s$CB (width 128, top 128) and MAME
keeps him standing at dx131-134, i.e. ROM SolidObject
d1 = width+11 = 139. The width-only guest span dropped
him at x2819.8 onto the slope below (angle $F0, stale
vy-355), and the jump added full -1664 for vy-2019 and
the capture-disproven ceiling route. Fix: `standing_span`
in objects.rs (used by standing_on and the sonic.rs
on-object support check) returns width+10 inclusive
(ROM exclusive d1) for $30/$31/$32/$6B, whose ROM d1
values are width+11 ($30 d1=43, $32 d1=$1B=27, $31 at
$B7A8). $32 is required in practice: width-only
side-collides Sonic with the SBZ3 button 2864,120 at
x2837 (dx27) and the door never slides. Unit test
`sliding_block_6b_standing_span_width_plus_11`; the $32
button test side case moved below the standing band.
Candidate ceiling record now fails at the wall x3061,
matching MAME. This invalidated SYZ3/LZ1/LZ2/LZ3/SBZ2
records; SYZ3, LZ3 and SBZ2 were replanned complete
(below), LZ1/LZ2 not yet.

Planner (dev harness only): planner5 now honours
--plan-target as a stopping condition, --nav-path prints
all points, wait macros extended to k=3/6/10/14. Lane
bug found and fixed in invocation: repeated --plan-wp
flags overwrite; use one --plan-wp "x,y;x,y" with
--plan-no-wp --plan-wp-start for ordered/westward routes.

### Acts

- **MZ1 COMPLETE in-act**: upper slope crosses the wall
  at y~675 (prior low3 record frames 1209-1494 to
  x4085,683), segment east over $55/$46/$31 blocks to
  (4743,680), then signpost. Full-mode replay
  `phase-v11/acts/complete-mz1.rle`: completed frame
  2688, rings 23, deaths 0, mode 6.
- **SYZ3 replanned COMPLETE**: frame 6898, rings 12,
  boss 0, deaths 0 (`complete-syz3-v11.rle`).
- **LZ3 replanned COMPLETE**: frame 6419, rings 0,
  boss hits 8 (timer auto-defeat, ROM behaviour),
  deaths 0 (`complete-lz3-v11.rle`).
- **SBZ2 replanned COMPLETE**: frame 7061, rings 34,
  deaths 0 (`complete-sbz2-v11.rle`).
- Screening (`replay-screen-v11.txt`): **14/19 complete**
  GHZ1/2/3, MZ1, MZ3, SYZ1/2/3, LZ3, SLZ1/2/3, SBZ2,
  Final Zone; giant-ring emerald and ending retained.
  Bosses to 0: GHZ3/MZ3/SYZ3/SLZ3/FZ; LZ3 timer.
- MZ2 incomplete: upper best (1614,802) near $46
  1648,784 (top 768) under slab 754; lower corridor
  segment proven to (1557,1100) frames 759, east shaft
  best (1743,1004), wall x~1749. Lowered $30 platform
  bottom 1120 blocks the lower corridor at x1557, so
  the lower route must pass under it before the button
  press; east springs 1840-2224,1164 not yet reached.
- SBZ1 incomplete: segment to (6876,1612) frames 5430,
  $6F chain elites (7119,1520-1536), records fall to
  low east (7412,1846); collapsing-floor upper line
  7520-7648,1384 and monitors 8112-8176,1297 not held.
- SBZ3 incomplete, intended route largely proven:
  button press slides door west/down, segment west/down
  to lamppost (1430,1772) frames 2230, east segment to
  (4407,1020) frames 5550 rings 23, spokes elites
  (3723,794)/(3755,794); final climb to spring row
  3728,152 / Final Zone not yet completed. Records
  trap at (4106,954-1005) and (3685,794-816).
- LZ1/LZ2 incomplete after span invalidation: LZ1 best
  (7276,1340)/(7207,1318) east low, LZ2 best
  (3573,1503), gate (2730,1251).

### Verification

- 180 lib + 1 bin tests pass, release and dev-tools;
  hostcheck 0 errors; rom-check 19/19 levels, PLC
  189/189, music 19/19, SFX 49/49, DAC 3/3,
  attribution 125/125. Guest greps derive/unsafe/banned
  std only in comments; no ROM/assets in source.
  (`phase-v11/verify-tests.log`, `verify.log`)
- Determinism x2 unchanged: boot600 frame 740e966b
  audio ec379659; demo0-600 frame 69450e7a audio
  2de12b61; SS120 dc2d8ab2, SS600 f0c1153b (pixel pins
  unchanged). SS demo GOAL frame 1365, 44 rings,
  exit 1463 exact.
- Demo step-align regenerated (`phase-v11/demo-align/`):
  unchanged first err>24 GHZ pf1911, MZ pf1102,
  SYZ pf917 of pf1994. Level demos not full-length.
- GHZ1 frametimes 3600f x3: mean 1.855-1.884 ms,
  p50 ~1.85 ms, zero frames >10 ms in all 3 runs.

**Honest completeness: not complete.** 14/19 acts;
MZ2/LZ1/LZ2/SBZ1/SBZ3 incomplete with blockers above,
level demos not full-length, residual object
approximations as before, no signed package, no
catalog entry, local only. Next: MZ2 east-shaft/spring
crossing, SBZ1 $6F ride phase, SBZ3 spoke climb,
LZ1/LZ2 replans, demo blockers.

## Phase v12 (2026-12-23, local only)

### LZ1 recovered, then invalidated by $63 fix; SBZ3 complete

- **LZ1 COMPLETE** (pre-$63-fix guest): slope waypoint
  correction (signpost 6736,232 reached by slope rising
  east from floor ~496; east-low waypoints were wrong),
  frame 5000, rings 25, deaths 0, full-mode replay
  (`phase-v12/acts/complete-lz1.rle`). Later invalidated
  by the $63 fix below (death f2277 at 4341,527);
  replan best (5365,797) east, signpost climb unrecovered.
- **SBZ3 COMPLETE in-act**: strict waypoint advance
  (dev planner: --plan-wp-start no longer east-skip
  claims waypoints; SBZ3 bubble waypoint had been
  claimed at 4266,951), bubble segment (3525,803)
  frames 6290 rings 27 (air budget to f7919), spoke
  climb to spring row / Final Zone transition.
  Full-mode replay `complete-sbz3.rle`: completed
  frame 7095, rings 29, deaths 0, zone 6.
- Planner dev only: elite records preserved per lane
  (`{record}.eliteN.rle`), wait macros to k=28,
  strict waypoint advance under --plan-wp-start.

### Guest fix: $63 LabyrinthConvey (ROM $1233C)

Guest previously modelled $63 as a static horizontal
conveyor push. ROM routine decoded from ROM bytes
(object table $D37E, $63 -> $1233C): subtype >= $80
spawns a platform group (data table $6B000, groups
$80-$85, 8-12 platforms); $7F is a decorative belt
segment (frame anim only, no solid); other subtypes
are platforms looping waypoint rectangles (table
$125E8 by subtype>>3, counter start (subtype&$F)*4,
step 4, dominant axis 1px/frame, proportional other
axis, frame 4 top y-8, solid half-width 16).
f_conveyrev reversal ($F7C0/$F7EE) remains unbound.
Unit test `lz_conveyor_spawner_and_platform_loop`.
This invalidated the LZ1 record above; LZ3 v11 record
still completes (frame 6419, boss hits 8 timer).
MAME was unavailable after a runtime restart
(/usr/games/mame gone), so evidence is ROM decode,
not capture.

### Acts / blockers

- Replay screen (`phase-v12/acts/replay-screen-v12.txt`):
  **15/19 complete** GHZ1/2/3, MZ1, MZ3, SYZ1/2/3,
  LZ3, SLZ1/2/3, SBZ2, SBZ3, Final Zone; giant-ring
  emerald retained. Bosses to 0: GHZ3/MZ3/SYZ3/SLZ3/FZ;
  LZ3 timer (hits 8).
- MZ2 incomplete: lower corridor terrain-blocked by
  pillar x1636; route is jump over button 1551,856 to
  $30 platform top 864 before press, full jump (~96px)
  to $46 top 768, east over wall 1764 top 832 to lava
  platforms. Planner best upper (1621,894), shaft
  (1743,1004); $46 landing not yet found.
- SBZ1 incomplete: $6F elites (7115,1520), furthest
  falling (7915,1895); group4->group5 transfer and
  collapsing floor 7520-7648,1384 not held.
- LZ1 incomplete after $63 invalidation: best
  (5365,797); east climb to signpost floor 256 unrecovered.
- LZ2 incomplete: lower-east conveyor loops now move
  (groups $82/$83), bubble claimed, best (3246,1359)
  on west climb; transfer to upper loop / signpost
  floor 1028 not yet found. Air management essential.

### Verification

- 181 lib + 1 bin tests pass, release and dev-tools,
  zero warnings; hostcheck 0 errors; rom-check DAC 3/3
  (full log `phase-v12/acts/verify-v12.log`).
- Determinism boot600 x2 unchanged: frame 740e966b,
  audio ec379659. GHZ1 frametimes 3600f: mean
  ~2.05-2.09 ms (loaded VM), worst 7.73 ms,
  zero frames over 10 ms.
- Guest greps derive/unsafe only in comments; no
  ROM/assets in source. SS demo / pixel pins / demo
  alignment not re-run this phase (guest change is
  $63-only, no SS/demo path); boot hash unchanged.

**Honest completeness: not complete.** 15/19 acts;
MZ2/SBZ1/LZ1/LZ2 incomplete with blockers above,
level demos not full-length, $63 f_conveyrev unbound,
residual object approximations as before, no signed
package, no catalog entry, local only. Next: MZ2 $46
jump, SBZ1 $6F transfer phase, LZ1 east climb replan,
LZ2 conveyor transfer, demo blockers.

## Phase v13 (2026-12-23, local only)

Guest fix: object streaming spawn window is x-column only
(removed cam_y-128..cam_y+384 y condition in
`stream_objects`). Capture evidence:
`captures/attract-dense/ram-005321.bin` — objects at y1512
active with cam_y 532, spawned at cam 3200,544 (frame
5285); camera never exceeded y544 in that demo segment.
The y window kept LZ2 $63 conveyor spawners (3432,1152 /
3488,896) from ever spawning when approached from below.

Invalidations (honest): replay screen dropped to 9/19
(GHZ1/2/3, MZ1, MZ3, LZ3, SLZ1, SLZ2, FZ). SYZ1/2/3,
LZ1, SLZ3, SBZ2, SBZ3 records invalidated by earlier
object activation. Replanned and recovered: SYZ1
(frame 4597), SYZ2 signpost (2178) + giant-ring entry
(f2659, 51 rings), SYZ3 boss 0 (3638), LZ1 (3450),
LZ2 (3264, conveyor transfer now works).
**14/19 replay-verified, deaths 0**: GHZ1/2/3, MZ1, MZ3,
SYZ1/2/3, LZ1, LZ2, LZ3, SLZ1, SLZ2, FZ. Bosses hit to
0: GHZ3/MZ3/SYZ3/FZ (SLZ3 boss not yet re-proven; LZ3
timer). Records in `phase-v13/acts/complete-*.rle`,
screen `replay-screen-v13-final.txt`.

Still incomplete (best): MZ2 shaft/upper (1653, $46 plug
geometry confirmed, lower route east gap not held),
SBZ1 $6F transfer (7407 falling, 8449 falling east),
SLZ3 gate 2805/3182, SBZ2 teleporter upper (1824,402),
SBZ3 5872. $63 f_conveyrev still unbound (LZ2 route did
not need it).

Verification: 181 lib + 1 bin tests pass (dev-tools);
SS demo exact GOAL 1365, 44 rings, exit 1463; SS120
dc2d8ab2, SS600 f0c1153b; boot600 740e966b/ec379659 x2;
demo0-600 69450e7a/2de12b61; demo step-align unchanged
GHZ pf1911, MZ pf1102, SYZ pf917; GHZ1 frametimes mean
~1.84-1.88 ms, zero reproducible frames over 10 ms (one
24.2 ms host spike in one run, not reproduced); guest
greps derive/unsafe only in comments; no ROM in source;
MAME 0.264 present at /usr/games/mame (not on PATH).

**Honest completeness: not complete.** 14/19 acts;
MZ2/SBZ1/SLZ3/SBZ2/SBZ3 incomplete, level demos not
full-length, $63 f_conveyrev unbound, residual object
approximations, no signed package, local only.

## Phase v14 (2026-12-23, local only)

No guest change. Dev-harness only: planner mechanism
bonus/visited signature expanded ($15/$33/$46/$56/$57/
$59/$5A/$5B/$5D/$5E/$61/$63/$68/$70/$71 etc.) in
`sonic-dev` (main.rs); shipped guest untouched, so no
record invalidations. Segment-targeted planner lanes
(beam256, frontier12000, seg10) from v13/v14 elites,
pad bits only, no cheats/warps counted.

Completed and full-replay verified, deaths 0:
- SBZ3: frame 4680, transitions to Final Zone, rings 22,
  best_x 5621 (`phase-v14/acts/complete-sbz3.rle`).
- SLZ3: frame 6998, boss_min_hits 0, rings 0 (max 13),
  best_x 8713, capsule/mode 6
  (`phase-v14/acts/complete-slz3.rle`). SLZ3 boss is
  now re-proven after the v13 spawn fix.
- SBZ2: frame 6274, rings 18, best_x 7908
  (`phase-v14/acts/complete-sbz2.rle`), via corrected
  teleporter chain 148,400 -> 1940,912 -> 2196,400 ->
  east upper/middle -> signpost 7904,1444.

**17/19 replay-verified, deaths 0**: GHZ1/2/3, MZ1, MZ3,
SYZ1/2/3, LZ1, LZ2, LZ3, SLZ1, SLZ2, SLZ3, SBZ2, SBZ3,
FZ. Screen `phase-v14/acts/replay-screen-v14.txt`
(includes SYZ2 giant-ring entry f2659, 51 rings).
Bosses hit to 0: GHZ3/MZ3/SYZ3/SLZ3/FZ; LZ3 timer.

Still incomplete:
- MZ2: best held states shaft (1749) / low (1525,1294);
  east gap 1628-1780 / pillar wall 1632 and low corridor
  under floor 1120-1136 not held east. Button-pressed
  prefixes lower $30 to y1064 and block low corridor;
  raised-$30 prefix (1370,1110) stops at (1621,1100).
  No guest bug evidenced; $46 plug static, lower route
  intended.
- SBZ1: stable prefix (6911,1613); $6F group4->group5
  transfer reached falling east states (best_x ~7398,
  y~1896) but collapsing-floor line (7600,1380) /
  signpost not held. $6F origins/corners/children
  ROM-verified against tables $164A6/$6B000; no guest
  fix evidenced.

Verification: 181 lib + 1 bin tests pass release and
dev-tools, zero warnings; hostcheck 0 errors; rom-check
PLC 189/189, music 19/19, SFX 49/49; boot600 x2
740e966b/ec379659; demo0-600 69450e7a/2de12b61; SS demo
GOAL 1365 rings44 exit1463 exact, SS120 dc2d8ab2,
SS600 f0c1153b; GHZ1 frametimes 3600f mean ~2.21-2.27ms
(loaded VM) with zero reproducible frames over 10ms
(one run 2 host spikes to 29.7ms, repeat run worst
6.27ms, over10ms 0); guest greps derive/unsafe/banned
std only in comments; no deps/build.rs; ROM MD5
1bc674be034e43c96b86487ac69d9293, not in source.
Level demo step-align not regenerated (guest unchanged;
demo hashes unchanged): GHZ pf1911, MZ pf1102, SYZ pf917.

**Honest completeness: not complete.** 17/19 acts;
MZ2/SBZ1 incomplete, level demos not full-length,
$63 f_conveyrev unbound, residual object approximations,
no signed package, local only.

## Phase v15 (2026-12-23, local only) — SBZ1 complete, MZ2 blocker exact

Guest fixes (ROM-evidenced, unit-tested):
- $6F waypoint-platform spawner group decode was
  `((subtype >> 4) & 0x07)`, so every spawner $80-$85
  decoded as group 0; SBZ1 group-4 (7040,1536 s$84) and
  group-5 (7296,1408 s$85) chains spawned at the group-0
  origin (3604,880) and despawned — no platforms existed
  at the SBZ1 gate, which is why v11-v14 lanes fell east
  low. The v14 claim "$6F ROM-verified, no fix evidenced"
  was wrong: tables $164A6/$6B000 were right, the spawner
  decode was not. Fix: spawner group = `subtype & 0x0F`;
  children keep `(group<<4)|target`. Test extended
  (`waypoint_platform_chain_spawns_and_moves`, $84/$85
  first children at (6932,1648)/(7188,1504)). Other $8x
  spawner decodes audited ($63 etc.), no second instance.
- $33 pushable block was static 8x8 scenery. ROM $BED2:
  $16/$17=15/15, frame 3, $19 solid base from table $BEE6
  (s$00 -> 1, s$01/$81 -> 16), SolidObject d1=$19+11,
  d2=d3=17 (top y-17); routine 4 ($C046) gravity $18,
  floor probe $14E18, slide; routine 6 ($C1F2) pushed.
  Implemented init size, standing span width+10, grounded
  push 1 px/frame, gravity/land, slide decay, sonic.rs
  floor/wall probes in extra[4..6]. New test
  `push_block_pushes_and_falls`. Lib tests 182 + 1 bin.

SBZ1 COMPLETE in-act, deaths 0, pad bits only:
`phase-v15/acts/complete-sbz1.rle`, full-mode replay
7718 frames, player (8800,844) signpost, rings 27,
best_x 8800. Route: prefix elite22 (6911,1613), g4->g5
ride, collapsing floor, east slope to column face
(8181,1262, a dead end — column x8192 solid all y,
monitors are a trap), upper-route segment to slope
(7693,1022)/(7872,1038), then slope-864/floor-768 to
signpost. $1E at 7920,1228/8176,1036/8080,780 are Ball
Hogs, not springs. Warp diagnostic from 7600,1300 now
also pins at 8181; v7 warp completion does not reproduce.

MZ2 still incomplete, exact blocker: shaft stand
(1749,1004) / pit (1653,1036) west of east wall
x1760-1776 (solid 832-1024, top-only floor 1024-1056,
open 1056-1264, low floor top1279 east). Geometry
probe-verified (button top854, $30 raised top864 /
lowered top1008, $46 top768 under slab y752-767, pillar
gap 960-1056, shaft block top960). Sweeps (platform,
needle, roll, shaft, truncation, mutation) and planner
lanes seg2/5/10/16 all pin x1749 or pit; the
steep-descent needle (centre crossing 1024->1026 in one
frame at x~1746, vy>=~1400, vx~6) is geometrically
possible but not found. $33 block 1296,1168 rests on the
slope; push east uphill not achieved (player pinned
1269,1212, lava death f1366 in push test). MAME capture
v15-mz2-gate (guest elite2 prefix + east attempts) also
pins at pit (1653,1036); $30 parent y1064, child
1028-1080; no guest divergence evidenced at the gate.

**18/19 replay-verified, deaths 0**: GHZ1/2/3, MZ1, MZ3,
SYZ1/2/3, LZ1, LZ2, LZ3, SLZ1, SLZ2, SLZ3, SBZ1, SBZ2,
SBZ3, FZ. Screen `phase-v15/acts/replay-screen-v15.txt`
(19 records incl. SYZ2 giant-ring entry; all completed,
deaths 0, prior 17 unchanged on the fixed guest).
Bosses hit to 0: GHZ3/MZ3/SYZ3/SLZ3/FZ; LZ3 timer;
giant-ring emerald + ending proven.

Verification: 182 lib + 1 bin tests pass release and
dev-tools; hostcheck 0 errors; rom-check 19/19 levels;
boot600 x2 740e966b/ec379659; demo0-600
69450e7a/2de12b61; SS demo3 GOAL f1365 rings44 exit
f1463, SS120 dc2d8ab2, SS600 f0c1153b, boot240
8d5233a5 (pixel pins unchanged); GHZ1 frametimes 3600f
mean ~2.2ms, p99 <3.8ms, over-10ms spikes
non-repeating host spikes, zero reproducible; guest
greps derive/unsafe/banned-std comments only; no
deps/build.rs; ROM MD5 1bc674be034e43c96b86487ac69d9293,
not in source. Level demo step-align not regenerated
(demo hashes unchanged): GHZ pf1911, MZ pf1102,
SYZ pf917.

**Honest completeness: not complete.** 18/19 acts;
MZ2 incomplete (blocker above), level demos not
full-length, residual object approximations, no signed
package, local only.

## Phase v16 — MZ2 micro-search (2026-12-23, local only)

Dev harness only, no guest change: `sonic-dev --micro`
layered beam/BFS over per-frame pad alphabet from cloned
guest states. MZ2 still NOT complete; 18/19 stands.

Search coverage: micro beam searches from pit, platform,
shaft, west-upper, low-west, f400, low-eastbound
(1464,1100), pin (1621,1100), and shaft-stand elite
(1742,959) — beams 512-4096, depths 200-400, up to
8.59M generated children per lane, layer max x1653
(1749 from shaft stand). Scripted truncation/jump/roll
sweeps, mutation/genetic on blockeast, and planner lanes
mz2-eastlow/upper/block (600 s, best_x1653/1621/1653)
all pin shaft stand (1749,1004) or pit (1653,1036);
no state reached east of wall x1760. Alternative routes
audited: $33 push east 1297->1331 slope-pinned, upper
$46/slab (slab y752-767 LRB-only ceiling), monitor
ledge, $46 (1264,1072) top, damage bounce, button phase;
no speed-shoes monitor in MZ2, invincibility east of
gate. MAME scripted needle/upper/west-low attempts pin
pit (1653,1036) / button side (1524,844), max x1655;
$30 respawn-raised matches guest. No guest divergence
evidenced; suspected $46 side width double-count
unproven, unchanged.

Verification: 182 lib + 1 bin tests release and
dev-tools; hostcheck 0; rom-check runs; boot600 x2
740e966b/ec379659, demo0-600 69450e7a/2de12b61,
boot240 8d5233a5, SS120 dc2d8ab2, SS600 f0c1153b;
demo step-align GHZ pf1911/MZ pf1102/SYZ pf917
unchanged; GHZ1 frametimes 3600f x3 unloaded mean
1.894-1.917 ms, worst 9.406 ms, zero over 10 ms.
Guest unchanged, v15 replay screen stands.
Status: `phase-v16/acts/STATUS.md`. Honest
completeness: not complete, MZ2 blocker exact there.

## Phase v17 — MZ2 intended route, 19/19 (2026-12-23, local only)

Intended-route audit from scratch: the gate-east search
was the wrong direction. MZ2 route is button (1551,856)
lowers glass column $30@1600,1064, drop shaft, head
WEST, push $33@1296,1168 into lava/ride west, drop to
pit, push $33@736,1360 east to open the floor gap, drop
to bottom corridor, run east under the gate, exit up to
middle floor, swinging platforms, switch/shield area,
east low under wall x3840, $51 bricks, $31 stompers,
signpost 6240,672. $55 is Batbrain; no teleporter/speed
shoes in MZ2.

Guest fixes (evidenced, unit-tested):
- $46/$51 side-hit width double-count: stored 27 is ROM
  d1=$1B total, guest added 11 (pin dx38). MAME pin
  x1365 vs $46@1392,848 (dx27); guest was x1354.
- $33 pushing stall: strict side-hit at pin distance
  with pixel-truncated player_x gave 1px/~9f pushing;
  pit block stalled 736->739, lava-ball death. Inclusive
  side hit for $33 only (all-solids inclusive invalidated
  records, narrowed). ROM pushing is 1px/frame.

MZ2 COMPLETE in-act, pad only, deaths 0:
`phase-v17/acts/complete-mz2.rle`, full-mode replay
completed frame 4061, signpost (6244,635), rings 3.
Screen `phase-v17/acts/replay-screen-v17.txt`: 19 acts
+ SYZ2 giant, all completed, deaths 0, prior unchanged.
$33 lava-raft float/ride and $4E lava-wall chase remain
unmodelled (guest crosses on ledges/lava taking damage);
accuracy gap disclosed.

Verification: 182 lib + 1 bin tests release and
dev-tools; hostcheck 0; rom-check runs; boot600 x2
740e966b/ec379659, boot240 8d5233a5, demo0-600
69450e7a/2de12b61, SS demo3 GOAL f1365 rings44 exit
f1463, SS120 dc2d8ab2, SS600 f0c1153b; GHZ1 frametimes
3600f x3 mean 1.865-1.899 ms, worst 6.134 ms, zero
over 10 ms. Status: `phase-v17/acts/STATUS.md`.

**Honest completeness: 19/19 acts, still not complete
overall** — level demos not full-length, residual
object approximations, no signed package, local only.
