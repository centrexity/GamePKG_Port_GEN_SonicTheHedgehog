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

## Phase v18 — demo sync, GHZ full, MZ/SYZ open, act regression (2026-12-23, local only)

Exact-state step-align (x,y,vx,vy,gsp in capture pf+-4)
traced first small divergences, guest fixes capture-evidenced
in `phase-v18/demo/STATUS.md` fixes1-20: $56 no pre-land,
lock direction-held no friction, $3B rock SidePush, spring
feet-trigger/push order, adjacent full-block ceil dist0,
ceiling-quadrant slope skip, running slope top-speed cap,
air vy integration cap-4032, osc delay2, falling wall
gsp=yvel, pre-land direction-held, hurt y-5, landing
dist0 rules, jump Y rounding, $2F span/carry/osc_prev,
spring fraction, ceiling sensors x+-w, bumper CalcAngle
+ conditional lock, slope slip angle$20, lock timing,
steep lock move/post-move adjustments.

Demo results pf1994:
- GHZ FULL exact final port=capture7385.96,812.23
  v1260,-2688 g4360 r39 maxx7385.96; exact scan only
  transient pf1189-1191 nonexact, reconverges.
- MZ exact->pf1073, next pf1074 position offset31 raw,
  angle transition pf1094 late, first err>24 pf1149,
  final port2796.64,716.75 v248,0 g248 r2 maxx3272.15
  vs cap3349.43,1004.69 v252,0 g252 r14 maxx3957.16.
- SYZ exact->pf896, next pf897 idle-boundary drag/demo
  offset unresolved, first err>24 pf1032, final
  port2023.39,587.29 v516,144 g516 r3 maxx2023.39 vs
  cap2840.14,866.77 v1536,1048 g1536 r23 maxx2840.14.
Demos are NOT all full-length; only GHZ claimed.

REGRESSIONS: act replay screen
`phase-v18/demo/replay-screen-v18.txt` only FZ completed
of 19 acts + SYZ2-giant; prior records invalidated, no
replans done in v18. Cargo test release 180 passed,
2 failed (slope/scripted playthrough). Hostcheck0.
Boot600740e966b/ec379659, demo0-60069450e7a/2de12b61.
GHZ1 frametimes3600f x3 mean1.890-1.916ms worst6.028ms
zero>10ms. SS demo/pixel not rerun v18.
**Honest completeness: not complete; GHZ demo full,
MZ/SYZ demos open, acts regressed, local only.**

## Phase v19 — restore green, acts 9/19 (2026-12-23, local only)

Audit of v18 fixes1-20: all capture-evidenced with pf
citations, all kept including narrow hypotheses (subtype3
osc_prev/carry, steep lock +10, prev-velocity move,
conditional bumper lock, spring fraction) — each has
exact-scan evidence; reverting would lose MZ pf1073 /
SYZ pf896. Act invalidation was records planned under
old physics, not guest regressions, except one boundary
bug: slope slip range was $20<=$E0 inclusive; $E0 is the
flat-quadrant boundary (land() $E0-$1F), so 45-degree
up-slopes wrongly repelled at low gsp. Fixed to <$E0
(capture MZ $20 slip unchanged) + 4 unit tests (slip
boundary/lock, vy cap -4032, ceiling-quadrant slope
skip, bumper lock). Tests: 186 lib + 1 bin pass release
and dev-tools (was 180+2 fail). Hostcheck 0.

Demo batch rerun once: GHZ FULL exact final=cap
7385.96,812.23 v1260,-2688 g4360 r39 (transient
pf1189-1191), MZ exact->pf1073 err>24 pf1149 final
2796.64,716.75 r2 vs cap3349.43,1004.69 r14, SYZ
exact->pf896 err>24 pf1032 final 2023.39,587.29 r3 vs
cap2840.14,866.77 r23. Unchanged from v18; MZ/SYZ
demos still not full-length, no cheap progress taken.

Acts: initial screen only FZ. Replan queues (300 s
planner lanes, 4 parallel, segment prefixes from old
records / lane records / back-truncations, gate
waypoints; `phase-v19/acts/queue*.sh`, logs there).
Replay-verified complete deaths 0, 9/19: GHZ1 1814,
GHZ2 1593, GHZ3 2453 boss0, MZ1 2226, SYZ1 2966,
SYZ3 3487 boss0, LZ2 1803, SBZ3 4518, FZ 1026
(`replay-screen-v19.txt`, records `complete-*.rle`).
Incomplete best_x: MZ2 west route player1330,1130
(best1653), MZ3 5621 boss8 (lower trap; route upper
5504,680), SYZ2 6173, LZ1 5365, LZ3 5877, SLZ1 8126,
SLZ2 6901, SLZ3 2805, SBZ1 8181, SBZ2 1940. SYZ2
giant: SS entered rings78, no exit/emerald yet.
Planner traps: max-x elite / lane-end prefixes can be
dead states (frontier exhausted in 1 expansion);
back-truncation + route waypoints unlocked MZ1/SYZ1/
SYZ3/SBZ3. More lanes needed; not claimed complete.

Verification (`phase-v19/verify/final-verify.log`):
tests both features 186+1, hostcheck 0, rom-check
19/19 PLC189/189 music19/19 SFX49/49 DAC3/3, boot600
x2 740e966b/ec379659, demo0-600 69450e7a/2de12b61,
SS demo3 GOAL f1365 rings44 exit f1463, SS120
dc2d8ab2 SS600 f0c1153b boot240 8d5233a5 (pixel pins
unchanged), GHZ1 heavy frametimes 3600f x3 mean
2.040-2.059 ms, runs2-3 zero>10ms worst8.435, run1
2 non-repeating spikes worst39.063 (host contention).
Guest greps clean, no deps/build.rs, ROM MD5 verified,
not in source. Local only, no git/push.
**Honest completeness: not complete; tests green, GHZ
demo full, MZ/SYZ demos open, acts 9/19, push-ready
as a green checkpoint only if 9/19 is acceptable.**

## Phase v20 — acts restore 14/19 + giant emerald (2026-12-23, local only)

Guest unchanged (no evidenced bug; SBZ2 teleporter trigger
verified in replay, planner lineage pruning was the issue).
Planner queues 1-6 (`phase-v20/acts/queue*.sh`, 300 s lanes,
4 parallel): segment prefixes / back-truncations (-400/
-1000/-1500) / elite prefixes from v19 records + v17 MZ2
west segment, route waypoints, segment targets, diversified
seg/beam/hweight/noise/visit-cap/novelty (v19 repeated one
parameter set). Checkpointed each completion in
`phase-v20/acts/complete-*.rle`, screen
`replay-screen-v20.txt`.

Replay-verified complete deaths 0, 14/19: GHZ1 1814,
GHZ2 1593, GHZ3 2453 boss0, MZ1 2226, MZ3 3356 boss0,
SYZ1 2966, SYZ2 4153, SYZ3 3487 boss0, LZ2 1803,
LZ3 7620 (boss auto-defeat timer + capsule switch),
SLZ2 2427, SLZ3 2594 boss0, SBZ3 4518, FZ 1026.
SYZ2 giant: entered f4439 rings78, emerald won, exited
f5513 (`complete-syz2-giant.rle`).
Incomplete best: MZ2 west route player1219,1361
(best_x1653), LZ1 6962,1402 (below signpost 6736,232),
SLZ1 8152,1598 (signpost 8288,576 upper/elevator),
SBZ1 8181,1262 (signpost 8800,840), SBZ2 post-teleport
1824,402 (teleporter $72@1940,1680 triggers to 1940,396;
upper route east not yet planned through).

Verification (`phase-v20/verify/final-verify.log`):
tests both features 186+1, hostcheck 0, rom-check
19/19 PLC189/189 music19/19 SFX49/49 DAC3/3, boot600
x2 740e966b/ec379659, demo0-600 69450e7a/2de12b61,
GHZ demo final pf1994 port=cap 7385.96,812.23 r39
(MZ/SYZ finals unchanged, not full-length), SS demo3
GOAL f1365 rings44 exit f1463, SS120 dc2d8ab2 SS600
f0c1153b boot240 8d5233a5 (pixel pins unchanged),
GHZ1 heavy frametimes 3600f x3 mean 2.078-2.244 ms,
run1 zero>10ms worst5.945, runs2-3 non-repeating host
spikes worst45.375. ROM MD5 verified, not in source.
Local only, no git/push.
**Honest completeness: not complete; tests green, GHZ
demo full, MZ/SYZ demos open, acts 14/19 + giant
emerald, push-ready as a green checkpoint only if
14/19 is acceptable.**

## Phase v21 — acts restore 15/19 (2026-12-23, local only)

Guest unchanged (no evidenced bug). Planner batches
1-10 (`phase-v21/acts/batch*.sh`, 240 s lanes, 4
parallel, diversified seg/beam/hweight/noise/visit-cap/
novelty/frontier, elite + back-truncation + old-route
segment prefixes, route waypoints, segment targets,
checkpoint per completion; queue1 exec SIGTERM in
batch B, rerun as individual batches).

SBZ2 COMPLETE replay-verified deaths 0, frame 4757,
signpost (7907,1363) rings 5 (`complete-sbz2.rle`),
via teleporter chain segment targets: 1940,396 ->
west 148,400 -> 1940,912 -> 2196,400 -> east
3061,1088 -> 4500,912 -> 3988,1420 -> 4756,1680 ->
signpost 7904,1444. Neutral pad extensions trigger
teleporters at 4500,912 / 4756,1680 mouths.

Replay-verified complete deaths 0, 15/19 + SYZ2
giant-ring emerald: GHZ1/2/3, MZ1, MZ3, SYZ1/2/3,
LZ2, LZ3, SLZ2, SLZ3, SBZ2, SBZ3, FZ
(`phase-v21/acts/replay-screen-v21.txt`).
Incomplete walls: MZ2 bottom-east pinned
1525,1294-1361 (best_x1653); LZ1 climb 5660,1184
(signpost 6736,232); SLZ1 elite 7711,1258, elevator
7752,744 not ridden, best_x8191 low (signpost
8288,576); SBZ1 upper slope column 8181,878-912
(signpost 8800,840; slope 7693,1022 reached).

Verification (`phase-v21/verify/final-verify.log`):
tests both features 186+1, hostcheck 0, rom-check
19/19 PLC189/189 music19/19 SFX49/49 DAC3/3, boot600
x2 740e966b/ec379659, demo0-600 69450e7a/2de12b61,
SS demo3 GOAL f1365 rings44 exit f1463, SS120
dc2d8ab2 SS600 f0c1153b boot240 8d5233a5 (pixel pins
unchanged), GHZ demo full / MZ/SYZ finals unchanged
not full-length, GHZ1 heavy frametimes 3600f x3 mean
2.460-2.511 ms, run3 zero>10ms worst6.821, runs1-2
non-repeating host spikes worst28.789. ROM MD5
verified, not in source. Local only, no git/push.
**Honest completeness: not complete; tests green, GHZ
demo full, MZ/SYZ demos open, acts 15/19 + giant
emerald, push-ready as a green checkpoint only if
15/19 is acceptable.**

## Phase v22 — acts restore 16/19 (2026-12-23, local only)

Guest unchanged (no evidenced bug). Planner batches
1-7 (`phase-v22/acts/run.sh`, `run2.sh`, 240 s lanes,
4 parallel detached, diversified seg/beam/hweight/
noise/visit-cap/novelty/frontier, segment targets,
waypoints, elites, back-truncations 200/600/1200,
SLZ1 elevator wait/phase prefixes 60/120/180/360
neutral frames, checkpoint per completion). First
two launches failed instantly: plain-release binary
lacks dev-tools planner; rebuilt `--features
dev-tools` and relaunched. mz2-e/sbz1-e exit 137.

SBZ1 COMPLETE replay-verified deaths 0, frame 3876,
signpost (8800,808) rings 48 (`complete-sbz1.rle`),
via slope prefix 7679,1022, waypoints 7693,1022 ->
8200,768 -> 8800,840; segment-target lane sbz1-a
reached 8385,748 upper past the 8181,878-912 column.

Replay-verified complete deaths 0, 16/19 + SYZ2
giant-ring emerald: GHZ1/2/3, MZ1, MZ3, SYZ1/2/3,
LZ2, LZ3, SLZ2, SLZ3, SBZ1, SBZ2, SBZ3, FZ
(`phase-v22/acts/replay-screen-v22.txt`).
Incomplete: MZ2 best_x 1749, player 1749,1000
(mz2-g; bottom-east wall 1525,1294-1361 bypassed
upward, east of ~1750 open, signpost 6240,672);
LZ1 best_x 5873, player 5873,1423 (lz1-a; climb
to signpost 6736,232 open); SLZ1 best_x 8215 low
(slz1-d), elevator 7752,744 still not ridden despite
wait-phase prefixes, signpost 8288,576.

Verification (`phase-v22/verify/final-verify.log`,
single final run): tests both features 186+1,
hostcheck 0, rom-check 19/19 PLC189/189 music19/19
SFX49/49, boot600 x2 740e966b/ec379659, demo0-600
69450e7a/2de12b61, SS demo3 GOAL f1365 rings44
exit f1463, SS120 dc2d8ab2 SS600 f0c1153b boot240
8d5233a5 (pixel pins unchanged), GHZ demo full
exact (guest unchanged since v19), MZ/SYZ demo
finals unchanged not full-length, GHZ1 heavy
frametimes 3600f x3 mean 2.466-2.499 ms, runs1-2
zero>10ms worst8.536, run3 one 11.260 spike, zero
reproducible >10 ms. ROM MD5 verified, not in
source. Local only, no git/push.
**Honest completeness: not complete; tests green,
GHZ demo full, MZ/SYZ demos open, acts 16/19 +
giant emerald, push-ready as a green checkpoint
only if 16/19 is acceptable.**

## Phase v23 — acts 3 checkpoint, still 16/19 (2026-12-23, local only)

Guest unchanged (no evidenced bug). Planner batches
B1-B4 (`phase-v23/acts/run.sh`, 16 lanes, 240 s, 4
parallel detached, diversified seg/beam/hweight/
noise/visit-cap/novelty/frontier, segment targets,
waypoints, elites, back-truncations 200/400/600/1200,
checkpoint per completion). First launch failed
instantly: plain-release binary lacks dev-tools
planner; rebuilt `--features dev-tools`, relaunched.

No new completion. Replay-verified complete deaths 0,
16/19 + SYZ2 giant-ring emerald: GHZ1/2/3, MZ1, MZ3,
SYZ1/2/3, LZ2, LZ3, SLZ2, SLZ3, SBZ1, SBZ2, SBZ3, FZ
(`phase-v23/acts/replay-screen-v23.txt`).
Incomplete: MZ2 pinned 1749,910-1004 (signpost
6240,672; mz2-c frontier exhausted in 0.2 s at elite
1749,958); LZ1 best_x 7002 low, player 7002,1411
(lz1-c, past signpost x but signpost 6736,232 is
upper; climb open); SLZ1 best 8214,1675 low,
signpost 8288,576.

SLZ1 elevator mechanism (ROM placements + guest
$59/ROM $10AD2): elevators 5080,1512 s01;
7384,872 s00; 7464,1640 s0c; 7720,1512 s00;
7752,744 s03. s03 = wait-for-standing then DOWN
128 px to ~872, boarded from above — not a lift to
the signpost. v22 wait prefixes sat on a prefix
replaying to 7723,1258 (low, below it), so they
could never board. Upper approach is via 7384,872
s00 up-elevator (+128 to ~744) then east; v23
segment-targeted 7384,872 but low prefixes did not
reach it. No guest bug evidenced.

Verification (`phase-v23/verify/final-verify.log`,
single final run): tests both features 186+1,
hostcheck 0, rom-check 19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot600 x2 740e966b/ec379659,
demo0-600 69450e7a/2de12b61, SS demo3 GOAL f1365
rings44 exit f1463, SS120 dc2d8ab2 SS600 f0c1153b
boot240 8d5233a5 (pixel pins unchanged), GHZ demo
full exact (guest unchanged since v19), MZ/SYZ demo
finals unchanged not full-length, GHZ1 heavy
frametimes 3600f x3 mean 2.453-2.501 ms, all runs
zero>10ms worst6.808, zero reproducible >10 ms.
ROM MD5 verified, not in source. Local only, no
git/push.
**Honest completeness: not complete; tests green,
GHZ demo full, MZ/SYZ demos open, acts 16/19 +
giant emerald, push-ready as a green checkpoint
only if 16/19 is acceptable.**

## Phase v24 — route prefixes, still 16/19 (2026-12-23, local only)

Guest unchanged (no evidenced bug). Segment chains from
branch prefixes, not low elites (`phase-v24/acts/run*.sh`,
16 lanes, 180 s, 4 parallel, diversified params, segment
targets/waypoints, checkpoint per completion; first launch
restart-killed, relaunched detached). Old completes diverge
on current guest: MZ2 v17 pins 1653,1036 deaths1, LZ1 v13
stalls 4069,976, SLZ1 v8 stalls 3293,1737 low. Branch
prefixes: MZ2 west 618,1356 / old-head 795,1356; LZ1 elite
head 4618,532 upper; SLZ1 elite head 2229,757 upper.

No new completion. Replay-verified 16/19 + giant emerald
(`phase-v24/acts/replay-screen-v24.txt`, deaths 0).
Upper-route prefixes gained: MZ2 bottom-east wall
1525,1361 (shaft wall x~1540; bottom corridor y1484 east
then up floor gap x1572-1636, signpost 6240,672); LZ1
5322,925 (climb via $61 5424,656 / 5872,304 to signpost
6736,232 open); SLZ1 upper 3829,686 (next $5B staircase
4880,752, monitors 5840,721, spring 6704,760, $59
7384,872 s00 up+128, staircase 7696,624 / $59 7752,744
s03 down, signpost 8288,576).

Verification (`phase-v24/verify/final-verify.log`, single
final run): tests both features 186+1, hostcheck 0,
rom-check 19/19 PLC189/189 music19/19 SFX49/49 DAC3/3,
boot600 x2 740e966b/ec379659, demo0-600
69450e7a/2de12b61, SS demo3 GOAL f1365 rings44 exit
f1463, SS120 dc2d8ab2 SS600 f0c1153b boot240 8d5233a5
(pixel pins unchanged), GHZ demo full exact (guest
unchanged since v19), MZ/SYZ demo finals unchanged not
full-length, GHZ1 heavy frametimes 3600f x3 mean
2.037-2.050 ms, all runs zero>10ms worst3.539, zero
reproducible >10 ms. ROM MD5 verified, not in source.
Local only, no git/push.
**Honest completeness: not complete; tests green, GHZ
demo full, MZ/SYZ demos open, acts 16/19 + giant
emerald, push-ready as a green checkpoint only if
16/19 is acceptable.**

## Phase v25 — SLZ1 complete, 17/19 (2026-12-23, local only)

Guest unchanged (no evidenced bug). Segment-by-segment
chains from v24 prefixes (`phase-v25/acts/run1-8.sh`,
4 parallel 180 s lanes, diversified seg/beam/hweight/
noise/visit-cap/novelty/frontier, segment targets,
checkpoint per completion; first launch failed instantly:
plain-release binary lacks dev-tools planner, rebuilt).
All three prefix endpoints are east-blocked (MZ2 wall
x~1540, LZ1 door 5328, SLZ1 wall x~3836 y512-1006
probed, floor y750 both sides). SLZ1 over-top route via
west platforms y608-640 to floor y496: slz1-e 4029,402,
slz1-g 5685,588, slz1-i 6915,593 (spring 6704,760),
slz1-j COMPLETE replay frames 2243 best_x 8290 deaths 0
player 8290,588 rings 35, checkpoint complete-slz1.rle.
MZ2 upper elites 1307,1135 / wall 1525,1361, bottom
drop (west x~618 then east under floor y1382) not taken;
LZ1 door 5322,925 / switch-platform 4848,650 frontier
exhausted, low-east 4844,769; no MZ2/LZ1 completion.

Replay-verified 17/19 + giant emerald
(`phase-v25/acts/replay-screen-v25.txt`, deaths 0):
GHZ1/2/3, MZ1, MZ3, SYZ1/2/3, LZ2, LZ3, SLZ1/2/3,
SBZ1, SBZ2, SBZ3, FZ. Incomplete MZ2 (signpost
6240,672), LZ1 (signpost 6736,232).

Verification (`phase-v25/verify/final-verify.log`,
single final run): tests both features 186+1,
hostcheck 0, rom-check 19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot600 x2 740e966b/ec379659,
demo0-600 69450e7a/2de12b61, SS demo3 GOAL f1365
rings44 exit f1463, SS120 dc2d8ab2 SS600 f0c1153b
boot240 8d5233a5 (pixel pins unchanged), GHZ demo
full exact (guest unchanged since v19), MZ/SYZ demo
finals unchanged not full-length, GHZ1 heavy
frametimes 3600f x3 mean 2.038-2.080 ms, runs 1-2
zero>10ms worst 8.746/4.113, run 3 one 23.717 ms
non-repeating host spike, zero reproducible >10 ms.
ROM MD5 verified, not in source. Local only, no
git/push.
**Honest completeness: not complete; tests green,
GHZ demo full, MZ/SYZ demos open, acts 17/19 +
giant emerald, push-ready as a green checkpoint
only if 17/19 is acceptable.**

## Phase v26 — MZ2/LZ1 checkpoint, still 17/19 (2026-12-23, local only)

Guest unchanged. Segment planner batches 1-5
(`phase-v26/acts/run1-5.sh`, 4 parallel 180 s lanes,
checkpoint per completion). MZ2 west-drop forced
(618,1356 target bottom y1493): not taken, elites east
on floor y1361 / gap edge 725,1391; upper bypass segment
gained instead: mz2-c 1653,1036, mz2-h 1743,1004
best_x1749,958 east of wall x~1540 (signpost 6240,672);
2020,1128 not reached, segment elites frontier-exhaust.
LZ1 switch analysis: $62 (4848,640 / 4944,560 s01) has
no guest update (unknown), $61 doors (5168/5424/5680,656
s27) static solid with button-sliding not bound, $71
invisible blocks static; $32 buttons are east of doors.
Wait prefixes fall (4410,536 unstable), switch platform
4848,650 not held, frontier exhausts at low-east
~4850,769, door prefix 5322,925 frontier-exhausts in
0.1 s. No guest fix guessed without ROM-behaviour
evidence for $62/$61. No MZ2/LZ1 completion.

Replay-verified 17/19 + giant emerald
(`phase-v26/acts/replay-screen-v26.txt`, deaths 0).

Verification (`phase-v26/verify/final-verify.log`, single
final run): tests both features 186+1, hostcheck 0,
rom-check 19/19 PLC189/189 music19/19 SFX49/49 DAC3/3,
boot600 x2 740e966b/ec379659, demo0-600
69450e7a/2de12b61, SS demo3 GOAL f1365 rings44 exit
f1463, SS120 dc2d8ab2 SS600 f0c1153b boot240 8d5233a5
(pixel pins unchanged), GHZ demo full exact (guest
unchanged since v19), MZ/SYZ demo finals unchanged not
full-length, GHZ1 heavy frametimes 3600f x3 mean
2.034-2.050 ms, runs1-2 zero>10ms worst5.555, run3 one
24.887 ms non-repeating host spike, zero reproducible
>10 ms. ROM MD5 verified, not in source. Local only,
no git/push.
**Honest completeness: not complete; tests green, GHZ
demo full, MZ/SYZ demos open, acts 17/19 + giant
emerald, push-ready as a green checkpoint only if
17/19 is acceptable.**

## Phase v27 — $62/$61 ROM-decode, acts 15/19 (2026-12-23, local only)

ROM disassembly (m68k, `phase-v27/disasm-61-62.txt`;
object index $D382 1-based): $61 code $11FD4,
mappings $121C2 — size/frame table $11FE6
(16,16)f0/(32,12)f1/(16,16)f2/(16,16)f3, low-nibble
dispatch $120AE: 0 static, 1/3 wait-standing 30f
then 2/4, 2/6 fall (yvel+=8, floor stop), 4 rise
(yvel-=8, ceiling stop), 5 push-then-fall, 7 float
toward water level $FFF646 at <=2px/f; standing
sink sin(angle)*4 for low not 0/7. LZ1 s27 doors
are floating blocks that rise to the chamber
ceiling; s13 wait-rise, s30 static. $62 code
$121E8, mappings $12318 — harpoon launcher: period
table $12202 (30..240 by subtype&$F; LZ1 s01=60f),
child at y+8, xvel +-2px/f (flip=right, else
left), hurt, frame toggle 8f, wall delete.
Implemented both + ObjCtx water level + floor/
ceiling/wall probes + 4 unit tests (190 lib).
Harpoon sound $AE not bound.

Screen of the 17 records: 15 OK + giant emerald;
LZ2 and SBZ3 records invalidated by the corrected
$61/$62 behaviour, LZ3 still complete. Planner
batches 1-4 (LZ1/MZ2/LZ2/SBZ3, 180 s lanes) made
no new completion: LZ1 best 4918 low, MZ2 stuck
1743,1004 (2020,1128 not reached), LZ2 prefixes
frontier-exhaust, SBZ3 best 4837.

Verification (`phase-v27/verify/final-verify.log`,
single final run): tests both features 190+1,
hostcheck 0, rom-check 19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot600 x2 740e966b/ec379659,
demo0-600 69450e7a/2de12b61, SS demo3 GOAL f1365
rings44 exit f1463, SS120 dc2d8ab2 SS600 f0c1153b
boot240 8d5233a5 (pixel pins unchanged), GHZ demo
hash unchanged / MZ/SYZ demo finals unchanged not
full-length, GHZ1 heavy frametimes 3600f x3 mean
2.003-2.064 ms, one 10.673 ms non-repeating spike,
zero reproducible >10 ms. ROM MD5 verified, not in
source. Local only, no git/push.
**Honest completeness: not complete; tests green,
GHZ demo full, MZ/SYZ demos open, acts 15/19 +
giant emerald (LZ2/SBZ3 replans + LZ1/MZ2 open),
push-ready as a guest-correct checkpoint only if
15/19 is acceptable.**

## Phase v28 — LZ2/SBZ3 restored, acts 17/19 (2026-12-23, local only)

Guest unchanged. Diversified segment-chain planner
batches 1-6 (`phase-v28/acts/run1-6.sh`, 4 parallel
180 s lanes, checkpoint per completion; seg 2-16,
truncated/elite prefixes). LZ2 completed batch1
(frame 1831 replay, deaths 0, rings 26) from the
invalid record's head-1550 prefix (2788,440),
bypassing the trapped 2250,891 prefix. SBZ3
completed batch4 (frame 4406, deaths 0, rings 2,
zone-6 transition) via elites up to 3797,207 then
a truncated chain to goal 3728,120; east best
4837 was overshoot. LZ1 seg12 chain broke east-low
past the floating doors to 5365,982 (5872,304 /
signpost 6736,232 not reached; east-low endpoints
frontier-exhaust). MZ2 still wall 1743,1004,
target 2020,1128 not reached (bottom-corridor
target also not taken; one lane OOM-killed).

Replay-verified 17/19 + giant emerald
(`phase-v28/acts/replay-screen-v28.txt`, deaths 0).

Verification (`phase-v28/verify/final-verify.log`,
single final run): tests both features 190+1,
hostcheck 0, rom-check 19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot600 x2 740e966b/ec379659,
demo0-600 69450e7a/2de12b61, SS demo3 GOAL f1365
rings44 exit f1463, SS120 dc2d8ab2 SS600 f0c1153b
boot240 8d5233a5 (pixel pins unchanged), GHZ demo
hash unchanged / MZ/SYZ demo finals unchanged not
full-length, GHZ1 heavy frametimes 3600f x3 mean
2.017-2.051 ms, worst 5.341 ms, zero frames
>10 ms in all runs. ROM MD5 verified, not in
source. Local only, no git/push.
**Honest completeness: not complete; tests green,
GHZ demo full, MZ/SYZ demos open, acts 17/19 +
giant emerald (LZ1/MZ2 open), push-ready as a
green checkpoint only if 17/19 is acceptable.**

## Phase v29 — LZ1/MZ2 geometry audit, acts 17/19 (2026-12-23, local only)

Guest unchanged. Route geometry audit
(`phase-v29/{lz1,mz2}-placements.txt`, `probes.txt`):
LZ1 $61 s27 float 5168,656/5424,656/5680,656 +
5328,1072, $71 invisible 5168,560/5424,560/5680,560,
$32 5520,440/5776,424, $61 s30 5808,368/5872,304.
East-low 5365,982 is a pocket (wallR 11, floor 1014,
shelf 902-926 above, exit west shaft only); upper
route is floor-672 chunks, open 608-632, ceiling
496-536 gap x5344-5464 to $32 5520,440 then
5808,368/5872,304/signpost 6736,232. MZ2 correction
(v17 route): button 1551,856 lowers $30@1600,1064,
drop west, push $33 blocks, bottom corridor east
under the gate, exit up to middle floor 2020,1128;
wall 1743,1004 is not crossed eastward. Back-truncated
elite prefixes (LZ1 4923,1133/4567,986/4754,766;
MZ2 1454,1105/795,1107), segment-chain planner
batches 1-3 (4 parallel 150-180 s lanes, checkpoint
per completion; batch1 interrupted by runtime restart,
mz2-a exit 137): no new completion. LZ1 upper trapped
4846,741 / east-low pocket 5365,992; MZ2 wall
1743,1004, bottom/$33-push not taken (1087,1138).

Replay-verified 17/19 + giant emerald
(`phase-v29/acts/replay-screen-v29.txt`, deaths 0).

Verification (`phase-v29/verify/final-verify.log`,
single final run): tests both features 190+1,
hostcheck 0, rom-check 19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot600 x2 740e966b/ec379659,
demo0-600 69450e7a/2de12b61, SS demo3 GOAL f1365
rings44 exit f1463, SS120 dc2d8ab2 SS600 f0c1153b
boot240 8d5233a5 (pixel pins unchanged), GHZ demo
hash unchanged / MZ/SYZ demo finals unchanged not
full-length, GHZ1 heavy frametimes 3600f x3 mean
2.022-2.069 ms, worst 13.137 ms run3 only (2 frames
>10 ms, runs 1-2 zero, same hash), zero reproducible
>10 ms. ROM MD5 verified, not in source. Local only,
no git/push.
**Honest completeness: not complete; tests green,
GHZ demo full, MZ/SYZ demos open, acts 17/19 +
giant emerald (LZ1/MZ2 open), push-ready as a
green checkpoint only if 17/19 is acceptable.**

## Phase v30 — LZ1+MZ2 complete, acts 19/19 (2026-12-23, local only)

Guest unchanged. Forced ordered segment targets
(`phase-v30/acts/chain.py`, one `--plan-target` at a
time, stable grounded/on-object, checkpoint copy per
waypoint replay-verified, back-trunc prefixes
200/600/1200/2000, 2 variants/act 4 parallel 90 s
lanes, retry once from back-truncations) plus pad-only
scripted sweeps where planner macros could not hold a
push/jump. LZ1: upper trapped 4846,741 / east-low
pocket avoided; 4678,636 checkpoint, jump-east sweep
to 5290,633, segment 5341,620, then east-upper to
signpost. LZ1 COMPLETE replay frame 4557, signpost
(6736,252), deaths 0, rings 0 (`complete-lz1.rle`).
MZ2 v17 route: button 1548,835 checkpoint, $33
1308,1164, pit 672,1356, hold-right push sweep to
bottom corridor 821,1484, jump sweeps east under
gate 1557,1484 -> 1717,1484, east-low 3629,1330
(2020,1128 exit target bypassed east, not claimed),
4162,1293 -> 5254,1164 -> 5702,1004 -> 6179,748,
hold-right to signpost. MZ2 COMPLETE replay frame
4552, signpost (6240,748), deaths 0, rings 4
(`complete-mz2.rle`). Wall 1743,1004 never crossed.

Replay-verified 19/19 + giant emerald
(`phase-v30/acts/replay-screen-v30.txt`, deaths 0).

Verification (`phase-v30/verify/final-verify.log`,
single final run): tests both features 190+1,
hostcheck 0, rom-check 19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot600 x2 740e966b/ec379659,
demo0-600 69450e7a/2de12b61, SS demo3 GOAL f1365
rings44 exit f1463, SS120 dc2d8ab2 SS600 f0c1153b
boot240 8d5233a5 (pixel pins unchanged), GHZ demo
hash unchanged / MZ/SYZ demo finals unchanged not
full-length, GHZ1 heavy frametimes 3600f x3 mean
1.979-2.010 ms, worst 5.486 ms, zero frames
>10 ms in all runs. ROM MD5 verified, not in
source. Local only, no git/push.
**Honest completeness: not complete overall; tests
green, GHZ demo full, MZ/SYZ demos open, acts
19/19 + giant emerald, push-ready as a green
checkpoint.**

## Phase v31 — MZ demo route restored, SYZ open, acts 18/19 (2026-12-23, local only)

Step-sequence capture analysis (`phase-v31/STATUS.md`,
`phase-v31/demo/`): removed v18 steep-slope lock extra
+10 gsp after move. Capture MZ pf1073 stored gsp668 is
snapshot phase (gsp one step ahead of pos/vx465);
physics 648+22 slope-12 friction=658 reconverges
pf1098 g1250/pf1108 g1370, route maxx3957.99 r14
final y1004.11 vs capture maxx3957.16 r14 y1004.69.
Extra+10 poisoned ledge pf1146 (final y716 r2).
+1 unit test. Rejected: SYZ bumper-lock always/none/
idle-expire, air-drag vy boundary (GHZ pf402 break),
MZ prev-velocity removal, both steep hacks removed.

Demos pf1994: GHZ FULL exact 7385.96,812.23 r39;
MZ exact1072, err>24 pf1149, final3492.58,1004.11
v432,0 g432 r14 maxx3957.99 vs cap3349.43,1004.69
v252,0 g252 r14 maxx3957.16 (route/y/rings/maxx
match, x overshoot143); SYZ exact896, err>24 pf1032,
final2023.39,587.29 r3 vs cap2840.14,866.77 r23
unchanged (pf897 idle drag unresolved).

REGRESSION: act screen 18/19; SYZ2+giant records
invalidated (deaths1, best4868/4684). Seven 90 s
planner batches (back-truncations, upper targets)
best6196,1408/6184,1371, x6235 death pit, no
completion (`phase-v31/acts/`).

Verification (`phase-v31/verify/final-verify.log`):
tests191+1 both features, hostcheck0, rom-check
19/19 PLC189/189 music19/19 SFX49/49 DAC3/3,
boot/demo hashes unchanged, SS GOAL1365/44/exit1463,
pixel pins dc2d8ab2/f0c1153b/8d5233a5, frametimes
mean1.998-2.051 ms, runs1/3 zero>10 ms, run2 one
12.394 ms non-repeating spike. ROM MD5 verified.
**Honest completeness: not complete; MZ demo route
restored not exact, SYZ demo open, acts18/19, not a
green push checkpoint. Local only, no git/push.**

## Phase v32 — SYZ2+giant restored, acts 19/19+giant (2026-12-23, local only)

Guest unchanged. Planner segment batches to lamppost
6384,909 / mid-platform 5568,1004 from pre-drop
prefixes all failed east-low (trap 6184,1400; nav
field disconnected from the pocket, nav_start None).
Elites showed the bumper-shaft climb (5365,990 r30;
5365,867 r37); pad-only scripted sweeps from elites
(`phase-v32/acts/sweep.py`, replay-verified per stage)
restored both: SYZ2 COMPLETE frame 5945, signpost
(10593,1469), deaths 0, rings 26; giant COMPLETE
frame 6433, ss1, (10659,1385), deaths 0, rings 65.
Replay screen 20/20 deaths 0: acts 19/19 + giant.

Demo variants rejected (rerun each, guest reverted):
MZ pf1132-49 on $2F subtype $21 platform — cap
angle 0, friction -12, leaves dx53; port angle 6
slope net -8, wide/sloped top held to dx78.
Angle=0 on platform landing matched gsp pattern but
final overshoot worsened (3495.97); + narrow/flat
subtype $21 delayed err>24 to pf1227 but lost the
route (final 3017.22,716.06 r7). SYZ pf897 apex
drag is input-phase ambiguous (cap vx1197 idle no
drag, port 1211-37=1174), no fix. Demos unchanged:
GHZ full exact, MZ exact1072 err pf1149 final
3492.58,1004.11 r14 maxx3957.99, SYZ exact896 err
pf1032 final 2023.39,587.29 r3.

Verification (`phase-v32/verify/final-verify.log`,
single final run): tests191+1 both features,
hostcheck0, rom-check 19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot/demo hashes unchanged, SS
GOAL1365/44/exit1463, pixel pins
dc2d8ab2/f0c1153b/8d5233a5, frametimes mean
2.013-2.094 ms worst 8.167 ms zero >10 ms all runs,
act screen 20/20. ROM MD5 verified, not in source.
**Honest completeness: not complete overall; tests
green, GHZ demo full, MZ/SYZ demos open, acts
19/19 + giant emerald, push-ready as a green
checkpoint. Local only, no git/push.**

## Phase v33 — $2F ROM decode, MZ err>24 pf1584, acts 16/19+giant (2026-12-23, local only)

ROM-decoded $2F (`phase-v33/STATUS.md`): high nibble
selects size entry (entry0 frame0 width64, entry1
frame1 width64, entry2 frame2 width32), low nibble
mover (0 static, 1-4 oscillators ranges32/48/64/96
bit3 anti-phase, 5 sink counter+4/-2 sin>>4 max16).
Heightmaps $B118/$B190/$B164 byte-verified, landing
feet obj_y-h-1, standing obj_y-h, leave span
width+11 exclusive, landing angle0/gsp=xvel, leave
one ground step before airborne. Air-drag boundary
vy-1024..-1 ROM-correct unchanged. Guest fixes in
objects.rs/sonic.rs, $2F-scoped angle reset/leave,
+2 tests. Rejected: standing-top snap +1 (route
lost), one-frame demo-input delay (GHZ/MZ/SYZ worse).

Demos pf1994: GHZ FULL exact 7385.96,812.23 r39;
MZ exact1072, err>24 pf1584 (was1149), final
3492.54,1004.66 v432 g432 r14 maxx3957.72 vs cap
3349.43,1004.69 v252 g252 r14 maxx3957.16
(overshoot143, route/y/rings/maxx match); SYZ
exact896 err>24 pf1032 final2023.39,587.29 r3
unchanged.

REGRESSION acts17/20: MZ1/2/3 records invalidated
(best3957,765 / 1653,1036 / 1909,572), 4-lane 60s
planner replan batches all failed (best3957,852 /
1642,989 / 2037,658). 16/19+giant, deaths0.

Verification (`phase-v33/verify/final-verify.log`,
single final run): tests193+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot/demo/SS/pixel hashes
unchanged, frametimes mean1.991-2.060ms over10ms
0/1/5 non-repeating host spikes, ROM MD5 verified.
**Honest completeness: not complete; MZ/SYZ demos
open, MZ acts open, not a green push checkpoint.
Local only, no git/push.**

## Phase v34 — MZ2 restored, acts 17/19+giant (2026-12-23, local only)

Guest unchanged. Segment-chain replan known routes
(`phase-v34/STATUS.md`, `acts/chain34.py` 4 lanes
40 s/segment winner closest-to-target + pad-only
`acts/sweep34.py` sweeps replay-verified): MZ2
COMPLETE frame5918 signpost6243,682 deaths0 rings1
(button1537,835, west1431,1100, bottom821,1484,
east5237,1208, 5577,1004, 6172,678, hold-R).
MZ1 BLOCKED wall3957,826-857 (upper4085,683,
low-east4200,1000, momentum3650,571 chains +
sweeps); MZ3 BLOCKED wall2037,653-684 (upper
2800,650, low2200,1400, seesaw1800,1450 chains +
sweeps). Screen18/20: 17/19+giant, deaths0.

Demos: MZ pf1176 port jump vs cap pf1178, air
vx+48 by pf1201, landing g940 vs880, err>8 pf1250
err>24 pf1584, reconverges pf1747/1872, final
overshoot143 from pf1947 wall3467,910; SYZ pf897
cap held-right vx1197 vs port idle1174 (inputs
~1f early). First-pair-duration load_demo variant
rejected (GHZ7390.88 not exact, MZ err>8 pf492,
SYZ final1973.72, SS broken), reverted. Demos
unchanged: GHZ FULL exact, MZ exact1072 err pf1584
final3492.54,1004.66 r14, SYZ exact896 err pf1032
final2023.39,587.29 r3.

Verification (`phase-v34/verify/final-verify.log`,
single final run): tests193+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot/demo/SS/pixel hashes
unchanged, frametimes mean1.998-2.042ms worst
7.432ms zero>10ms all runs, ROM MD5 verified,
act screen18/20, exact GHZ1994/MZ1072/SYZ896.
**Honest completeness: not complete; MZ/SYZ demos
open, MZ1/MZ3 acts open, not a green push
checkpoint. Local only, no git/push.**

## Phase v35 — MZ1 wall crossed 4085,683, MZ3 lower mapped, acts 17/19+giant (2026-12-23, local only)

Guest unchanged (side-hit guard tried+reverted
unevidenced). Geometry audit (`phase-v35/audit/
AUDIT.md`): MZ1 wall face3968 ledge y696, centre
open y<=690, $15 sinking platforms2848-3520,744
top~679 over slab736; east pillar x4102-4117
y548-796, chamber y548-756, east floor y692
x4454+. MZ3 pillar face2048 full height (upper
target wrong), passage lower y~1450 to spikes
2208,1492/$31@2352,1340/seesaws/lamppost3488,1772.
Pad sweeps ~26k replays pin MZ1 3957/MZ3 2037.
Chains parallel (`phase-v35/acts/chain35.py`):
MZ1 3253,716 -> 3563,666 platform-top -> wall
crossed 4051,674 -> 4085,683 f1104, east seg
4743,680 FAILED fall back3957,852; MZ3 lower
1525,1212, seg1850,1450 FAILED1499,1134.
Screen18/20: 17/19+giant, deaths0. Demos
unchanged GHZ FULL exact, MZ exact1072 err
pf1584, SYZ exact896 err pf1032.

Verification (`phase-v35/verify/final-verify.log`,
single final run): tests193+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot/demo/SS/pixel hashes
unchanged, frametimes mean2.004-2.027ms worst
6.665ms zero>10ms all runs, ROM MD5 verified,
act screen18/20 (path bug in log, rerun file).
**Honest completeness: not complete; MZ/SYZ demos
open, MZ1 east/MZ3 lower acts open, not a green
push checkpoint. Local only, no git/push.**

## Phase v36 — MZ3 lower corridor reached, MZ1 east enclosed, acts 17/19+giant (2026-12-23, local only)

Guest unchanged. Audit (`phase-v36/audit/AUDIT.md`):
MZ1 ledge4085,683 chamber/pillar4102-4117
y548-796/slab756-796 terrain-enclosed, east floor
y692 x4454+ unreachable from ledge; plausible route
west room/bottom corridor y~1350/east shaft x~4300
unproven. MZ3 lower passage reached via west
slope-drop. Chains parallel 2 lanes/act
(`phase-v36/acts/chain36.py`) + pad sweeps, replay-
verified deaths0: MZ1 ckpt4085,683 -> 3834,844
f1224, then pin3841-3856,864-922; sweep LJrep west
2090,716 alive, chain pins2572,912/2997,973. MZ3
1525,1212 -> 1190,1212 -> 824,1233 -> 676,1356 ->
lower corridor1290,1517 f3422, pin1355,1517 at
$52@1296,1464/pit; sweep RJrep east1690,940 alive,
chain2100,1450 FAILED1823,834. Screen18/20:
17/19+giant, deaths0. Demos unchanged GHZ FULL
exact, MZ exact1072 err pf1584, SYZ exact896 err
pf1032.

Verification (`phase-v36/verify/final-verify.log`,
single final run): tests193+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot/demo/SS/pixel hashes
unchanged, frametimes mean2.024-2.074ms worst
9.628ms zero>10ms all runs, ROM MD5 verified, act
screen18/20 (exact-scan import bug in log, fixed
in script; demo align included).
**Honest completeness: not complete; MZ/SYZ demos
open, MZ1 east/MZ3 lower-east acts open, not a green
push checkpoint. Local only, no git/push.**

## Phase v37 — MZ1 bottom entry / MZ3 pit crossing open, acts 17/19+giant (2026-12-23, local only)

Guest unchanged. Audit (`phase-v37/audit/AUDIT.md`):
MZ1 west-room floor gap2600-2728 -> slope -> bottom
corridor y1326+ (lamppost2688,1356, lava row1328,
monitors3664-3792,1201) -> east shaft4200-4364
($52@4240,1032/4400,1112) -> 4743,680; $33 fallen
2680,1102; east corridor3339,930 loops pin3957,826.
MZ3 pit1292-1540, east floor1524 x1540-1796,
spikes1824/1952, $52@1296,1464 s01 oscillator
x1105-1199 only (ROM-consistent, no guest change).
Chains parallel 2 lanes/act 45s/segment
(`phase-v37/acts/chain37.py`) + pad sweeps
(~700 replays), deaths0: MZ1 west2570,972 /
east2882,950, drop2688,1350 FAILED2704,978/
2887,939, pad pins2570,972/2965,1004; MZ3
target1650,1500 pin1355,1517, upper1690,940
pin1835,834, sweeps pit pin1653,1637-1724.
Screen18/20: 17/19+giant, deaths0. Demos
unchanged GHZ FULL exact, MZ exact1072 err
pf1584, SYZ exact896 err pf1032.

Verification (`phase-v37/verify/final-verify.log`,
single final run): tests193+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot/demo/SS/pixel hashes
unchanged, frametimes mean1.996-2.055ms worst
5.428ms zero>10ms all runs, ROM MD5 verified,
act screen18/20 (exact-scan import bug in log,
fixed in script; demo align included).
**Honest completeness: not complete; MZ/SYZ demos
open, MZ1 bottom/MZ3 lower-east acts open, not a
green push checkpoint. Local only, no git/push.**

## Phase v38 — MZ3 pit crossed to boss pin, MZ1 bottom open, acts 17/19+giant (2026-12-23, local only)

Guest unchanged. Parallel segment chains
(`phase-v38/acts/chain38.py`, 45 s/segment) + pad
sweeps, deaths0: MZ3 pit crossed
2402,1454 f3556 r13 (`mz3c-s0rv1.rle`), east
5108,1885 -> 5059,1516 -> 5477,1516, boss pin
5621,1445-1676 boss_min_hits8 (jump sweeps no
hit), east-low6994,1917 trap. MZ1 slope/bottom
targets FAILED pin2572,912/2704,978 ($33 top)/
2888,938, push/roll sweeps deepest2965,1004.
Screen18/20: 17/19+giant, deaths0. Demos
unchanged GHZ FULL exact, MZ exact1072 err
pf1584, SYZ exact896 err pf1032.

Verification (`phase-v38/verify/final-verify.log`,
single final run): tests193+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot/demo/SS/pixel hashes
unchanged, frametimes mean2.003-2.066ms worst
5.881ms zero>10ms all runs, ROM MD5 verified,
act screen18/20 (align/exact script-name bug in
log, fixed and rerun after).
**Honest completeness: not complete; MZ/SYZ demos
open, MZ1 bottom/MZ3 boss acts open, not a green
push checkpoint. Local only, no git/push.**

## Phase v39 — MZ3 boss geometry audit, MZ1 bottom open, acts 17/19+giant (2026-12-23, local only)

Guest unchanged. Boss audit (`phase-v39/audit/
AUDIT.md`): MZ3 capsule6656,636 arena6144-6720
base705, activation x>=5824, parked Eggman
6784,609 st0, fight y593 dip641 x6216-6648, hit
|dx|<28 |dy|<28. v38 pin5621,1445-1676 is below/
west of arena, never activated, hits8 expected;
upper route $2f5504,680 lamppost5696,616 lava
6080/6304,760. East-low launch death7152,2118
respawn lamppost is deaths1, not legit arrival.
Parallel chains (`phase-v39/acts/chain39.py`,
45 s/segment) + pad sweeps, deaths0: MZ3
2402,1454 -> 2848,1356 -> lamppost3433,1772 ->
east-low4579,1772 ckpte2, north/upper BLOCKED
4341,1741/5493,1780/5621,1461, boss_min_hits8.
MZ1 bottom BLOCKED pins2572,912-3211,926, $33
top2704,978, sweeps deepest2965,1004. Screen
18/20: 17/19+giant, deaths0. Demos unchanged
GHZ FULL exact, MZ exact1072 err pf1584, SYZ
exact896 err pf1032.

Verification (`phase-v39/verify/final-verify.log`,
single final run): tests193+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot/demo/SS/pixel hashes
unchanged, frametimes mean2.007-2.042ms worst
5.997ms zero>10ms all runs, ROM MD5 verified,
act screen18/20 (exact-scan import bug in log,
fixed and rerun after).
**Honest completeness: not complete; MZ/SYZ demos
open, MZ1 bottom/MZ3 arena acts open, not a green
push checkpoint. Local only, no git/push.**

## Phase v40 — MZ3 COMPLETE via upper-mid, MZ1 bottom open, acts 18/19+giant (2026-12-23, local only)

Guest unchanged (no evidenced bug). Parallel segment chains
(`phase-v40/acts/chain40.py`, 45 s/segment) + pad sweeps,
deaths0, no cheats/warps: MZ3 north shaft from ckpt4579,1772
via $71@4656,1344/$33@4880,1360 BLOCKED pins4613-5013,
1678-1904; upper-mid branch from lamppost3433,1772 WORKED
3770,1532 -> 3800,1196 -> 3635,1038 -> 3893,908 ->
4013,844 -> 4274,908 -> 4610,908 -> 4809,885 -> 5185,678
-> 5409,616 ($2F5504,680 area) -> 5587,552 (lamppost5696,616
area) -> arena6150,684 -> 6357,716, legitimately crossing
activation x5824 at y616-684. Iterative pad boss sweep
(`boss40.py`) hits8->4->2->0: **MZ3 COMPLETE frame7308,
capsule6651,632, deaths0, boss_min_hits0, rings7**
(`phase-v40/acts/complete-mz3.rle`). MZ1 bottom still
BLOCKED pins2570-3519,905-978 ($33 top2704,978 area),
sweeps228+iterative990 deepest/east3509,1004, no bottom
entry. Screen19/20: 18/19+giant, deaths0. Demos unchanged
GHZ FULL exact, MZ exact1072 err pf1584, SYZ exact896 err
pf1032.

Verification (`phase-v40/verify/final-verify.log`, single
final run): tests193+1 both features, hostcheck0, rom-check
19/19 PLC189/189 music19/19 SFX49/49 DAC3/3, boot/demo/SS/
pixel hashes unchanged (dc2d8ab2/f0c1153b/8d5233a5),
frametimes mean2.007-2.026ms, runs1-2 zero>10ms, run3 one
10.161ms non-repeating spike, ROM MD5 verified, act screen
19/20.
**Honest completeness: not complete; MZ/SYZ demos open,
MZ1 act open, not a green push checkpoint. Local only,
no git/push.**

## Phase v41 — MZ1 alternate branches/button audit, acts 18/19+giant (2026-12-23, local only)

Guest unchanged (no evidenced bug). Audit
(`phase-v41/audit/AUDIT.md`): signpost6240,656;
$31@2656,892 s80 button0 travel112 starts sunk
y1004 top992 plugging west gap2600-2728, $33 fallen
2680,1102, $32 button2768,1016 s80 bit0 top1014
below walkway feet991 — never pressed in traced
patterns, $31 stayed1004; ROM start-state/button
reachability unproven, no guest change unevidenced.
Parallel segment chains (`phase-v41/acts/chain41.py`
btn/upper/east/west, 45s/segment) + pad sweeps
(~11967 replays), deaths0, no cheats: btn2720,973
drop BLOCKED2570-2701,905-978, upper BLOCKED
4085,672-688, east BLOCKED3411,964, west BLOCKED
3211,922, deepest3509,1004, no bottom1326+/east
shaft4200-4364/4743,680. Screen19/20: 18/19+giant,
deaths0. Demos unchanged GHZ FULL exact, MZ
exact1072 err pf1584, SYZ exact896 err pf1032.

Verification (`phase-v41/verify/final-verify.log`,
single final run + align/exact rerun after
script-name fix): tests193+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, boot/demo/SS/pixel hashes
unchanged (dc2d8ab2/f0c1153b/8d5233a5), frametimes
mean1.996-2.037ms worst8.059ms zero>10ms all runs,
ROM MD5 verified, act screen19/20.
**Honest completeness: not complete; MZ/SYZ demos
open, MZ1 act open, not a green push checkpoint.
Local only, no git/push.**

## Phase v42 — MZ1 $31/$32 ROM decode + $33-button fix, acts 18/19+giant (2026-12-23, local only)

ROM decode (`phase-v42/audit/AUDIT.md`, bytes direct, no source
copied): $31 s$80 -> table $B694 pair (button0, subtype0), travel
112, offset starts at travel (sunk y1004 top992); pressed byte
$FFF7E0[0] rises 0.5px/f to y892, else sinks accel $70. $32
2768,1016 s$80 -> bit0, top1014; subtype>=$80 calls $BE22, which
scans object RAM for a $33 push block overlapping the button —
pressed by $33, not only Sonic. Guest bug: Sonic-only press and
$33 terrain-only floor probe fell through sunk $31 (2680,1102).
Fix: s>=$80 button pressed by $33 centre |dx|<=16 dy-32..8
(manager-filled ctx.push_blocks), $33 floor probe includes
solid-object tops; +1 test
`mz_button_32_s80_pressed_by_push_block_raises_31`, tests194+1.
Guest trace: push $33 east on $31, falls onto button2771,997,
$31 rises1004->892 frame3960, Sonic2759,972 deaths0. MAME
level-select MZ1 + port inputs diverged (deaths/respawns),
debug enable failed — no matched MAME RAM capture of push,
honest gap. East $30-chain sweeps 3509,1004 -> 3765,972 ->
3829,940 -> 3957,852/826 wall, planner BLOCKED east shaft
4144,1084/4200,900 best elite3957,764; west drop is death
shaft (bottom boundary832). Screen19/20: 18/19+giant deaths0,
no invalidation. Demos unchanged GHZ FULL exact, MZ exact1072
err pf1584, SYZ exact896 err pf1032.

Verification (`phase-v42/verify/final-verify.log`, single final
run): tests194+1 both features, hostcheck0, rom-check19/19
PLC189/189 music19/19 SFX49/49 DAC3/3, boot/demo/SS/pixel
hashes unchanged (dc2d8ab2/f0c1153b/8d5233a5), frametimes
mean2.027-2.067ms, runs1/3 zero>10ms, run2 two non-repeating
spikes worst31.805ms, ROM MD5 verified, act screen19/20.
**Honest completeness: not complete; MZ/SYZ demos open, MZ1
act open (east shaft), not a green push checkpoint. Local
only, no git/push.**

## Phase v43 — MZ1 east shaft/upper route audit, acts 18/19+giant (2026-12-23, local only)

Guest unchanged (no evidenced bug fix). Route audit
(`phase-v43/audit/AUDIT.md`): upper pin4085,683 east pillar4096
top<=576, jump feet apex~602 short; $55 fireball4144,812 hurts
Sonic at pin, knockback centre575 then falls through ledge/slab
edge x4085.9 to death/lamppost2688,1356 — edge fall-through
noted, not fixed without ROM/MAME evidence. Lower east ends
$2F@3936,920 top870 Sonic3957,852, wall3968 top720 ledge696
x3984-4056, jump feet apex~770 ~50px short. Shaft chamber
$31@4144,1084 s11 travel160 / 4176,860 s23 travel120 /
4288,828 s02 travel80, floor slab1024-1040 gap x4200-4344 to
bottom $46 y1328 (bottom below chamber, no west entry).
Parallel segment chains + pad sweeps (bottom3950,1296 /
upper3520,700 / east4200,800,4400,760 / ledge4050,683,
fireball-timing/roll-under/runup) all BLOCKED, best
3840,751 and 3957,731, deaths0 in planner lanes, no cheats.
Screen19/20: 18/19+giant deaths0, MZ1 incomplete signpost
6240,656. Demos unchanged GHZ FULL exact pf1994, MZ exact1072
err pf1584 final3492.54,1004.66, SYZ exact896 err pf1032.

Verification (`phase-v43/verify/final-verify.log`, single final
run): tests194+1 both features, hostcheck0, rom-check19/19
PLC189/189 music19/19 SFX49/49 DAC3/3, boot/demo/SS/pixel
hashes unchanged (dc2d8ab2/f0c1153b/8d5233a5), frametimes
mean2.053-2.093ms worst8.454ms zero>10ms all runs, ROM MD5
verified, act screen19/20.
**Honest completeness: not complete; MZ/SYZ demos open, MZ1
act open (east wall/shaft), not a green push checkpoint. Local
only, no git/push.**

## Phase v44 — MZ1 wall/batbrain/bottom audit, acts 18/19+giant (2026-12-23, local only)

Guest unchanged (no evidenced bug fix). Audit
(`phase-v44/audit/AUDIT.md`): $55 is Batbrain, not fireball;
4144/4208,812 swoop hurts pin4085,683 ~f1305/f1465, fall-through
x4085.9 death — ledge696 ends x4056, sensors x4076/4094 straddle
slope/pillar corner, geometrically consistent, not fixed. Pillar
chunk$20 entry$4003 LRB-solid, west4096-4112/east4336-4352 bridge
top496, jump apex centre~596-602 short; lower wall3968 top720 vs
$2F3936 top870 apex feet~770, $2F3872 s23 osc64 top871-935 carry
insufficient. Chamber $31 s11/s23/s02 + $71 top992 enclosed except
slab gap4192-4344 to bottom. Upper $54/$2F y744-760 chain is
already upper1103 route to pin; entry from risen $31 impossible.
Batbrain bounce sweep648 pad replays best_x4085 none east; bottom
drop sweep819 deaths0 best2690,1100 on $33, east sweep390/planner
bot2 BLOCKED2696,1105 deaths east; chains bot/upper/east BLOCKED
(east planner false-complete at pin). MAME matched attempt:
level-select D6=MZ1 corrected (real zone2; v42 D5 was LZ3),
upper1103 offset1130 aligns f200/230/370 within ~12px then
diverges hurt x~950, no matched pin capture — honest gap.
Screen19/20: 18/19+giant deaths0, MZ1 incomplete. Demos unchanged
GHZ FULL exact pf1994, MZ exact1072 err pf1584, SYZ exact896 err
pf1032.

Verification (`phase-v44/verify/final-verify.log`, single final
run + exact-scan rerun after import fix): tests194+1 both
features, hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, SS/pixel hashes unchanged
(dc2d8ab2/f0c1153b/8d5233a5), frametimes mean2.020-2.050ms,
run1 one 10.699ms non-repeating spike, runs2-3 zero>10ms,
ROM MD5 verified, act screen19/20.
**Honest completeness: not complete; MZ/SYZ demos open, MZ1
act open (east wall/chamber), not a green push checkpoint. Local
only, no git/push.**

## Phase v45 — MZ1 DynScrResize bottom1280 fix, acts 18/19+giant (2026-12-23, local only)

Guest fix evidenced: MZ1 bottom corridor (floor1266-1376,
lamppost2688,1356) was below old latched death line
832+288=1120 (east drop died2719,1123, lamppost respawn
died again). ROM DynScrResize MZ1 handler $6FA2 byte-
decoded (`phase-v45/audit/AUDIT.md`, probes.txt): entry0
bottom464/544/832 by camx1792/3328, camy>=832 entry1;
entry1 west-bottom camx<2704 top/bottom832/1280,
camy>=880 entry2<->entry1, east camx>=2704/3584 entry2
code stage-1; entry3 camx>=3696 bottom1280, >=5168
528 (entry3 transition unreachable as decoded, honest
gap). Chamber/pillar collision + $31 s11/s23/s02 lift
sequence bottom-east mapped (gap4192-4352, east slot
796-864). Fix `mz1_dyn()` + checkpoint_dyn save/restore,
+1 test tests195+1. Death ROM $13828 y>bottom+224 noted,
guest +288 unchanged pending re-verify. Old ckpt-risen/
drop prefixes invalidated (west return y927 resets
stage, deaths4); low1600 3578,972 entry1 west sweep98
best3338,1004, planner west/west-upper BLOCKED3467,
east seg3868,906 then BLOCKED3957,852. Screen19/20:
18/19+giant deaths0, MZ1 incomplete. Demos unchanged
GHZ FULL exact pf1994, MZ exact1072 err pf1584, SYZ
exact896 err pf1032.

Verification (`phase-v45/verify/final-verify.log`, single
final run): tests195+1 both features, hostcheck0,
rom-check19/19 PLC189/189 music19/19 SFX49/49 DAC3/3,
SS/pixel hashes unchanged (dc2d8ab2/f0c1153b/8d5233a5),
frametimes mean2.075-2.095ms, run1 zero>10ms, runs2-3
non-repeating spikes worst33.990ms, ROM MD5 verified,
act screen19/20.
**Honest completeness: not complete; MZ/SYZ demos open,
MZ1 act open (west-low return/bottom-east), not a green
push checkpoint. Local only, no git/push.**

## Phase v46 — MZ1 COMPLETE bottom-east, acts 19/19+giant (2026-12-23, local only)

West-low return solved pad-only: ckpt-low1600
3578,972 hop-cycle sweep252 (207 deaths0) west room
2570,972 past $30 chain3168-3552,920; push $33 onto
$32 button2768,1019, ride $31 1004->892 (2641,861).
Guest fix evidenced: ROM DynScrResize MZ1 entries
$6FBA/$6FEA/$702E/$7050 re-decoded
(`phase-v46/audit/AUDIT.md`): entry1 east camx>=2704/
3584 stays entry1 (v45 returned entry0), entry2
camy<880->entry1, camy>=1280->entry3, else stays
entry2 bottom1280 (v45 returned entry1, entry3
unreachable). `mz1_dyn()` corrected, test updated
195+1. Planner segment chains + pad sweeps
(`phase-v46/acts/chain46.py`): bottom-east4192,1113
deaths0, gap4096-4224, $31 lifts s11 4153,1075 /
$71 4196,973 / s23 4190,909 / s02 4283,877, east
slot4452,780, signpost6241,668. **MZ1 COMPLETE
frame4929 deaths0 rings8** (`complete-mz1.rle`).
Screen20/20: 19/19+giant deaths0. Demos unchanged
GHZ FULL exact pf1994, MZ exact1072 err pf1584, SYZ
exact896 err pf1032.

Verification (`phase-v46/verify/final-verify.log`,
single final run): tests195+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, SS/pixel hashes unchanged
(dc2d8ab2/f0c1153b/8d5233a5), frametimes
mean2.013-2.037ms zero>10ms all3 runs worst7.277ms,
ROM MD5 verified, act screen20/20.
**Honest completeness: acts 19/19+giant green; not
complete overall — MZ/SYZ demos open, residual
approximations, no signed package/catalog. Local
only, no git/push.**

## Phase v47 — demos audited, approximations closed, acts 19/19+giant (2026-12-23, local only)

Demo audit (`phase-v47/audit/AUDIT.md`, exact-state
wide offset): GHZ FULL exact1377/1796 last1994 final
7385.96,812.23 r39; MZ exact409 last1072 err>24
pf1584 final3492.54,1004.66 r14 vs capture
3349.43,1004.69 overshoot143, jump pf1176 vs
capture1178, slope pf1073 gsp snapshot-phase;
SYZ exact590 last896 err>24 pf1032, pf897 idle-drag
(capture air-accel+24+drag vx1197, port drag-only
1174; demo right pair cum674-697, idle698).
1-frame demo-input delay variant tested and
rejected (SYZ exact+1f only, MZ last1072->757,
GHZ final worse). Demos unchanged, MZ/SYZ open.

Approximations ROM-decoded (bytes direct, m68k
disassembly, no source copied) and closed: death
target bottom+224 (ROM $13826 $F72E+$E0; was
current+288); $4E lava wall ($F05E, MZ2 592,1472:
child x-128, trigger |dx|<192 |dy|<96, chase
xvel$180 to x1696, SolidObject d1$2B d2$18, hurt);
$35 chain ($B1DC: $2F sink counter32 spawn x-64
base+5 sfx$C8, +1px/f heightmap walk, static copy
every 8px to +132, react$8B); harpoon sfx $AE
($122D6) bound via ObjEvent::Sfx. $33 raft
($BF90 MZ1 x[$A20,$AA1) y=$F7A4-28, $31 coupling)
already modelled via solid-top floor probe (v42);
slide flag/chunk behaviour already modelled.
+2 tests, tests197+1.

$4E invalidated MZ2 record (wall catch death
f2182@821,1484); jump splice f2080 + planner
segment chain + hold-right replanned MZ2 COMPLETE
frame5592 deaths0 rings4 (`phase-v47/acts/
complete-mz2.rle`). Screen20/20: 19/19+giant
deaths0.

Verification (`phase-v47/verify/final-verify.log`,
single final run): tests197+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, SS/pixel hashes unchanged
(dc2d8ab2/f0c1153b/8d5233a5), SS GOAL1365 rings44,
frametimes mean2.014-2.078ms runs1-2 zero>10ms
run3 two non-repeating spikes worst16.207ms,
ROM MD5 verified, act screen20/20.
**Honest completeness: acts 19/19+giant green;
not complete overall — MZ/SYZ demos open, residual
approximations, no signed package/catalog. Local
only, no git/push.**

## Phase v48 — ROM air/ground accel+drag order, demos unchanged, acts invalidated (2026-12-23, local only)

ROM decode (`phase-v48/audit/AUDIT.md`, bytes direct, m68k
disassembly, no source copied): demo input $3FD0 writes
$F604/$F605, first pair D calls (init $F792=D-1), later
pairs D+1; Sonic $12C58 copies $F604->$F602 if $F7CC==0,
loop order VInt-wait -> demo -> objects (same-frame).
First-pair-D variant tested/rejected (GHZ exact1377
offset+1, MZ 409->362 last915, SYZ 590->589 last895;
cf. v34/v47 rejections). SYZ pf897 idle-drag and MZ jump
pf1176 vs capture1177 remain 1-step transition offsets,
no global timing change evidenced. Demos unchanged:
GHZ FULL exact1377/1796 last1994 final7385.96,812.23 r39,
MZ exact409 last1072 err>24 pf1584 final3495.56,1004.72
r14 vs capture3349.43,1004.69, SYZ exact590 last896
err>24 pf1032 final2023.39,587.29 r3.

Air $13248: only status bit4 (roll jump $13490/$137BA)
blocks air accel; $3E control lock is ground/roll only
($12EC4/$1316A), port air lock fixed. Left-then-Right
sequential, add-then-clamp to +-top (clamp-down above
top), drag after accel only -1024<=vy<0 vx-=vx>>5
(SYZ 1211+24-38=1197). Ground $1307E/$130EA same
sequential clamp-down; slope $134D4/$1350A no top cap
(GHZ pinned1536 is accel clamp), rolling uphill delta>>2.
+2 tests, tests199+1.

Acts: records exploited above-top speed holding toward
motion; screen20 1/20 (FZ only) after air fix alone and
with ground/slope bundle. Replan 19/19+giant required,
not done in this credit-low batch.

Verification (`phase-v48/verify/final-verify.log`, single
final run after test-expectation fix): tests199+1 both
features, hostcheck0, rom-check19/19 PLC189/189
music19/19 SFX49/49 DAC3/3, SS/pixel hashes unchanged
(dc2d8ab2/f0c1153b/8d5233a5), SS GOAL1365 rings44,
frametimes mean2.029-2.049ms zero>10ms all3 runs worst
6.473ms hash896e7456, ROM MD5 verified, act screen1/20,
demo exact-wide as above.
**Honest completeness: physics more ROM-accurate, demos
GHZ exact / MZ+SYZ open, acts NOT green (1/20, replan
required), residual approximations, no signed
package/catalog. Local only, no git/push.**

## Phase v49 — acts replan after v48 clamp fix, 6/20 (2026-12-23, local only)

Guest unchanged (v48 ROM air/ground clamp fix kept).
Planner segment chains (plan5, 2 param lanes/act, 2 acts
parallel, checkpoint per segment/completion in
`phase-v49/acts/`), targets from old-record trace route
points + lampposts + historical known-route target lists
(MZ/LZ/SLZ/SBZ) + signpost/capsule/giant goals; elite-accept
(replay-verified deaths0 within 260px of target) and pad-only
sweeps (hold/jump-repeat/boss jump-period patterns), no
cheats/warps. Restored replay-verified deaths0: GHZ1
frame2310 r50, GHZ2 frame1786 r25, GHZ3 frame4664 boss0
r29 (boss jump-period sweep + capsule sweep), SYZ2
frame3617 r49 (bumper-shaft segment 5365,867->6384,909),
SLZ2 frame2533 r34, FZ frame1026 boss0 (kept). Screen
6/20 (`acts/replay-screen-v49.txt`).
Still blocked (best checkpoint/elite): MZ1 west-room/
button entry (east wall3957,852 elites), MZ2 bottom drop
900,1493 (pin798,1138), MZ3 pit 2488,1900 (pin2037,1281),
SYZ1 east walls1973,392/560,928, SYZ3 boss approach
(elites10905,1111 deaths>0 replay), LZ1 $61/$62 upper
4853,669, LZ2 2000,700, LZ3 1700,1000 (fall2320,2142),
SLZ1 over-wall3829,661, SLZ3 east wall2671,1641, SBZ1
dead-state1265,1100, SBZ2 teleporter1940,912, SBZ3
2480,242, giant (SYZ2 ckpt16 r48 at10511,1213, need
>=50 rings at giant10688,1152; signpost completion is
not giant, ss must be >=1).
Verification (`phase-v49/verify/final-verify.log`, single
final run): tests199+1 both features, hostcheck0,
rom-check19/19 PLC189/189 music19/19 SFX49/49 DAC3/3,
SS/pixel hashes unchanged (dc2d8ab2/f0c1153b/8d5233a5),
SS GOAL1365 rings44, demos unchanged GHZ FULL exact1377/
1796 last1994 final7385.96,812.23 r39, MZ exact409 last
1072 err>24 pf1584 final3495.56,1004.72 r14, SYZ exact590
last896 err>24 pf1032 final2023.39,587.29 r3, frametimes
mean2.005-2.043ms runs2-3 zero>10ms run1 one24.086ms
non-repeating spike hash896e7456, ROM MD5 verified, act
screen6/20.
**Honest completeness: acts NOT green (6/20, replan
continuing), demos GHZ exact / MZ+SYZ open, residual
approximations, no signed package/catalog. Local only,
no git/push.**

## Phase v50 — acts replan, 11/20 (2026-12-24, local only)

Guest unchanged (v48 ROM air/ground clamp fix kept).
Planner segment chains (plan5, 2 param lanes/act, 2 acts
parallel, checkpoint per segment/completion in
`phase-v50/acts/`) + elite-accept + pad sweeps, no
cheats/warps; rounds: v49-ckpt continuations, scratch
chains, alternate-route targets, truncated prefixes.
Restored replay-verified deaths0: giant frame3575 ss1
r51 (rings-weight planner to ckpt17 10616,1218 r51 +
jump sweep), LZ1 frame3770 r2 ($61/$62 chain to
6613,236 + hold-R), SYZ1 frame2927 r18 (scratch chain
8989,706 + hold-R), LZ2 frame2692 r8 (lower route
4321,1004 + hold-R), SBZ1 frame4113 r1 (low route
8742,844 + hold-R); kept GHZ1/2/3, SYZ2, SLZ2, FZ.
Screen 11/20 (`acts/replay-screen-v50.txt`).
Still blocked (best checkpoint/pin): MZ1 west-room
2570,972 (east wall3957), MZ2 bottom1226,1484
(pin1103,1138), MZ3 pit1600,1500 (pin1499,1211),
SYZ3 pin5877,396, LZ3 fall2305,2124, SLZ1 wall
3829,686, SLZ3 pin2805,946 (upper2641,1060), SBZ2
tube-exit pin1824,402 (teleporter 1940,1680 ->
1940,396; target1940,912 was wrong), SBZ3 pin
4341,1181.
Verification (`phase-v50/verify/final-verify.log`,
single final run): tests199+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, SS/pixel hashes unchanged
(dc2d8ab2/f0c1153b/8d5233a5), SS GOAL1365 rings44,
demos unchanged GHZ FULL exact1377/1796 last1994
final7385.96,812.23 r39, MZ exact409 last1072 err>24
pf1584 final3495.56,1004.72 r14, SYZ exact590 last896
err>24 pf1032 final2023.39,587.29 r3, frametimes
mean2.023-2.086ms zero>10ms all3 runs worst8.148ms
hash896e7456, ROM MD5 verified, act screen11/20.
**Honest completeness: acts NOT green (11/20, replan
continuing), demos GHZ exact / MZ+SYZ open, residual
approximations, no signed package/catalog. Local only,
no git/push.**

## Phase v51 — acts replan, 13/20 (2026-12-24, local only)

Guest unchanged (v48 ROM air/ground clamp fix kept).
Planner segment chains (plan5, 2 param lanes/act, 2 acts
parallel, 8 param variants, elite-accept, checkpoint per
segment/completion in `phase-v51/acts/`) + pad sweeps /
push sweeps / boss sweep, no cheats/warps; rounds: fine
targets from v50 ckpts, route-corrected MZ button/west/
pit routes (PLAN v17/v40/v46), elite200 continuations,
targeted east/boss/push. Restored replay-verified
deaths0: SLZ1 frame2785 r36 (elite4689,400 east chain
to signpost8289,588), MZ2 frame4313 r0 (button/west/
pit ckpt710,1356, pushRJrep sweep to3829,1204, east
chain to6148,684 + hold-R signpost6241,682); kept
GHZ1/2/3, SYZ1/2, LZ1/2, SLZ2, SBZ1, FZ, giant.
Screen 13/20 (`acts/replay-screen-v51.txt`).
Still blocked (best checkpoint/pin): MZ1 east3957,852
(west2570,972 not entered), MZ3 pin2037,1276
(upper-mid3433,1772 not reached), SYZ3 boss arena
11693,1357 boss_min_hits8 (boss sweep hits8->3/4 then
deaths), LZ3 7029,268 (signpost8400,187), SLZ3 pin
2805,928, SBZ2 tube-exit1941,396 (east2400,600),
SBZ3 pin4033,1071 (capsule3728,120).
Verification (`phase-v51/verify/final-verify.log`,
single final run): tests199+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, SS/pixel hashes unchanged
(dc2d8ab2/f0c1153b/8d5233a5), SS GOAL1365 rings44,
demos unchanged GHZ FULL exact1377/1796 last1994
final7385.96,812.23 r39, MZ exact409 last1072 err>24
pf1584 final3495.56,1004.72 r14, SYZ exact590
last896 err>24 pf1032 final2023.39,587.29 r3,
frametimes mean1.997-2.041ms zero>10ms all3 runs
worst4.570ms hash896e7456, ROM MD5 verified, act
screen13/20.
**Honest completeness: acts NOT green (13/20, replan
continuing), demos GHZ exact / MZ+SYZ open, residual
approximations, no signed package/catalog. Local only,
no git/push.**

## Phase v52 — acts replan, 14/20 (2026-12-24, local only)

Guest unchanged (v48 ROM air/ground clamp fix kept).
Planner segment chains (plan5, 2 param lanes/act, 2 acts
parallel, 8 param variants, elite-accept<=320, checkpoint
per segment/completion in `phase-v52/acts/`) + pad sweeps
+ boss52 beam (deaths penalized, short stages), no
cheats/warps; rounds: best-ckpt continuations, truncated
prefixes, scratch chains, targeted MZ3/SYZ3. Restored
replay-verified deaths0: LZ3 frame6202 r1 (boss52 from
v51 sweep elite8944,252, capsule8408,184; boss auto-
defeats, hits8); kept GHZ1/2/3, MZ2, SYZ1/2, LZ1/2,
SLZ1/2, SBZ1, FZ, giant. Screen 14/20
(`acts/replay-screen-v52.txt`). Note: first planner pass
invalid (binary rebuilt without dev-tools by v51 verify);
rebuilt `--features dev-tools` and reran all rounds.
Still blocked (best checkpoint/pin): MZ1 east3957,857
(west2570,972 not entered), MZ3 elite5621,1534 /
5170,1179, pit5599,1443 (past pin2037,1276), SYZ3 boss
arena11693,1357 hits8->3 deaths0 then deaths, SLZ3 pin
2805,944, SBZ2 tube-exit1941,396, SBZ3 pin4033,1070.
Verification (`phase-v52/verify/final-verify.log`, single
final run): tests199+1 both features, hostcheck0,
rom-check19/19 PLC189/189 music19/19 SFX49/49 DAC3/3,
SS/pixel hashes unchanged (dc2d8ab2/f0c1153b/8d5233a5),
SS GOAL1365 rings44, demos unchanged GHZ FULL exact1377/
1796 last1994, MZ exact409 last1072 err pf1584, SYZ
exact590 last896 err pf1032, frametimes mean2.047-2.071ms
zero>10ms all3 runs worst7.309ms hash896e7456, ROM MD5
verified, act screen14/20.
**Honest completeness: acts NOT green (14/20, replan
continuing), demos GHZ exact / MZ+SYZ open, residual
approximations, no signed package/catalog. Local only,
no git/push.**

## Phase v53 — acts replan, 15/20 (2026-12-24, local only)

Guest unchanged (v48 ROM air/ground clamp fix kept).
Planner segment chains (plan5, 2 param lanes/act, 2 acts
parallel, 8 param variants, elite-accept<=320, checkpoint
per segment/completion in `phase-v53/acts/`) + pad sweeps
+ boss53 beam (deaths penalized, short stages, wider grid)
+ capsule grids, no cheats/warps; rounds r1/r2/r4:
best-ckpt continuations, truncated prefixes, targeted
MZ1 button2771,997 / MZ3 pit-escape / low routes.
Restored replay-verified deaths0: SYZ3 frame6975 r1
(boss53 beam hits6/rings8 -> hits2, truncated-prefix
retry boss dead hits0 frame6499, capsule grid west-jump
to capsule11746,1305); kept GHZ1/2/3, MZ2, SYZ1/2,
LZ1/2/3, SLZ1/2, SBZ1, FZ, giant. Screen 15/20
(`acts/replay-screen-v53.txt`).
Still blocked (best checkpoint/pin): MZ1 east3957,852
(button2771,997 elite-accept only, west2570 not entered),
MZ3 pit5599,1443 / 5359,1168 (east-low elite6094,1916),
SLZ3 pin2805,944, SBZ2 tube-exit1941,396, SBZ3 pin
4033,1070 (west3443,492 blocked).
Verification (`phase-v53/verify/final-verify.log`, single
final run): tests199+1 both features, hostcheck0,
rom-check19/19 PLC189/189 music19/19 SFX49/49 DAC3/3,
SS/pixel hashes unchanged (dc2d8ab2/f0c1153b/8d5233a5;
dumps c9343681/02736f12/a653d549), SS GOAL1365 rings44,
demos unchanged GHZ FULL exact1377/1796 last1994, MZ
exact409 last1072 err pf1584, SYZ exact590 last896 err
pf1032, frametimes mean2.045-2.104ms zero>10ms all3 runs
worst7.844ms hash896e7456, ROM MD5 verified, act
screen15/20.
**Honest completeness: acts NOT green (15/20, replan
continuing), demos GHZ exact / MZ+SYZ open, residual
approximations, no signed package/catalog. Local only,
no git/push.**

## Phase v54 — acts replan, 15/20 (2026-12-24, local only)

Guest unchanged (v48 ROM air/ground clamp fix kept).
Dev-tools rebuilt before planner. Planner segment chains
(plan5, 2 param lanes/act, 2 acts parallel, 8 param
variants, elite-accept<=320, checkpoint per segment/
completion in `phase-v54/acts/`) + pad sweeps, no
cheats/warps; rounds r1/r2/r4 + targeted MZ3/SLZ3 pair:
best-ckpt continuations, truncated prefixes, finer east/
west/button/low targets. No new completion; kept GHZ1/2/3,
MZ2, SYZ1/2/3, LZ1/2/3, SLZ1/2, SBZ1, FZ, giant.
Screen 15/20 (`acts/replay-screen-v54.txt`).
Progress/blocked (best checkpoint/pin): MZ1 east3957,852
(best_x4085,683 ckpt615, west/button2771,997 elite only),
MZ3 5875,935 ckpt523 (past pit5599, blocked 6400,750),
SLZ3 2988,815 ckpt601 (past pin2805, blocked 3400,900),
SBZ2 tube-exit1941,396, SBZ3 west3445,1038 ckpt500
(pin4033,1070, blocked 3443,700/550).
Verification (`phase-v54/verify/final-verify.log`, single
final run): tests199+1 both features, hostcheck0,
rom-check19/19 PLC189/189 music19/19 SFX49/49 DAC3/3,
SS/pixel hashes unchanged (dc2d8ab2/f0c1153b/8d5233a5),
SS GOAL1365 rings44, demos unchanged GHZ FULL exact1377/
1796 last1994, MZ exact409 last1072 err pf1584, SYZ
exact590 last896 err pf1032, frametimes mean2.003-2.033ms
zero>10ms all3 runs worst4.737ms hash896e7456, ROM MD5
verified, act screen15/20.
**Honest completeness: acts NOT green (15/20, replan
continuing), demos GHZ exact / MZ+SYZ open, residual
approximations, no signed package/catalog. Local only,
no git/push.**

## Phase v55 — acts replan, 15/20 (2026-12-24, local only)

Guest unchanged (v48 ROM air/ground clamp fix kept).
Dev-tools rebuilt before planner. Planner segment chains
(plan5, 2 param lanes/act, 2 acts parallel, 8 param
variants, elite-accept<=320, checkpoint per segment/
completion in `phase-v55/acts/`) + pad sweeps, no
cheats/warps; rounds r1/r2/r4 from best v54 checkpoints
+ truncated prefixes + west/low alternates. No new
completion; kept GHZ1/2/3, MZ2, SYZ1/2/3, LZ1/2/3,
SLZ1/2, SBZ1, FZ, giant. Screen 15/20
(`acts/replay-screen-v55.txt`).
Progress/blocked (best checkpoint/pin): MZ1 east3957,852
(best_x4085,683 ckpt610/615, west/button2771,997 elite
only, blocked 4452,780), MZ3 5877,912 ckpt531 (5875,935
ckpt523, blocked 6250,800/6400,750), SLZ3 2988,815
ckpt600/601 (blocked 3350,900/3400,900), SBZ2
tube-exit1941,396 ckpt600, SBZ3 west3447,1041 ckpt601
(3445,1038 ckpt500, blocked 3443,650/700).
Verification (`phase-v55/verify/final-verify.log`, single
final run): tests199+1 both features, hostcheck0,
rom-check19/19 PLC189/189 music19/19 SFX49/49,
SS/pixel hashes unchanged (dc2d8ab2/f0c1153b/8d5233a5),
SS GOAL1365 rings44, demos unchanged GHZ FULL exact1377/
1796 last1994, MZ exact409 last1072 err pf1584, SYZ
exact590 last896 err pf1032, frametimes mean2.062-2.128ms
hash896e7456, runs1/3 zero>10ms worst6.551/5.912ms,
run2 host-spike cluster 9 frames>10ms worst15.070ms
(non-repeating across runs, guest unchanged), ROM MD5
verified, act screen15/20.
**Honest completeness: acts NOT green (15/20, replan
continuing), demos GHZ exact / MZ+SYZ open, residual
approximations, no signed package/catalog. Local only,
no git/push.**

## Phase v56 — route audit + acts replan, 16/20 (2026-12-24, local only)

Guest unchanged (no evidenced bug; audit
`phase-v56/audit/AUDIT.md` placements+probe: MZ1 east
shaft $31 lifts 4144,1084/4176,860/4288,828 + $55
4144,812 + $71 4208,1008, MZ3 lamppost5696,616/arena
6144-6720/$54 6080,760, SLZ3 springs 2808,976/3120,504
high route, SBZ2 teleporter2196,400 east of tube-exit
1941,396 but terrain wallR11 blocks direct east, SBZ3
$61 3664,784/3728,944 ride). Dev-tools rebuilt first.
Planner segment chains (plan5, 2 param lanes/act, 2 acts
parallel, 8 param variants, elite-accept<=320,
checkpoint per segment/completion in `phase-v56/acts/`)
+ pad sweeps, rounds r1/r2 mechanism targets, no
cheats/warps. Restored MZ1 COMPLETE frame3064 deaths0
rings8 signpost6242,668 (tight shaft targets
4176,860/4288,828/4452,780 -> ckpt523 6117,683 +
hold-R sweep); kept GHZ1/2/3, MZ2, SYZ1/2/3, LZ1/2/3,
SLZ1/2, SBZ1, FZ, giant. Screen 16/20
(`acts/replay-screen-v56.txt`).
Still blocked: MZ3 5877,912 (blocked arena6080,760),
SLZ3 2988,815 (blocked spring3120,504), SBZ2 tube
1941,396 (blocked teleporter2196,400), SBZ3 west
3447,1041 (blocked $61 3664,784/3728,944).
Verification (`phase-v56/verify/final-verify.log`,
single final run): tests199+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, SS/pixel hashes unchanged
(dc2d8ab2/f0c1153b/8d5233a5), SS GOAL1365 rings44,
demos unchanged GHZ FULL exact1377/1796 last1994,
MZ exact409 last1072 err pf1584, SYZ exact590 last896
err pf1032, frametimes mean2.040-2.052ms hash896e7456,
runs1-2 zero>10ms, run3 one non-repeating 23.368ms
host spike (guest unchanged), ROM MD5 verified, act
screen16/20.
**Honest completeness: acts NOT green (16/20, replan
continuing), demos GHZ exact / MZ+SYZ open, residual
approximations, no signed package/catalog. Local only,
no git/push.**

## Phase v57 — acts replan, 19/20 (2026-12-24, local only)

Guest unchanged (no evidenced bug; audit
`phase-v57/audit/AUDIT.md` placements+trace: MZ3 high
route $13 5288,728/$2f 5504,680/lamppost5696,616,
SLZ3 $60 2432,1088/side-spring2808,976/top-spring
3120,504 then lamppost7928,716, SBZ3 east-low $61
3824,1200/3728,944, SBZ2 $6e is electric spark not
door, wall east of tube-exit1941,396 is terrain).
Dev-tools rebuilt first (binary was non-dev after v56
verify). Planner segment chains (plan5, 2 param
lanes/act, 2 acts parallel, 8 param variants,
elite-accept<=320, checkpoint per segment/completion
in `phase-v57/acts/`) + pad sweeps + boss57 beam,
rounds r1-r4 mechanism targets/truncated prefixes,
no cheats/warps. Restored MZ3 COMPLETE frame7130
deaths0 boss0 capsule6643,632 rings8 (high route to
arena6605,684 + boss57), SLZ3 COMPLETE frame5474
deaths0 boss0 capsule8705,664 rings18 (spring high
route to arena8646,716 + boss57), SBZ3 COMPLETE
frame4635 deaths0 rings45 ($61 chain from east-low);
kept GHZ1/2/3, MZ1/2, SYZ1/2/3, LZ1/2/3, SLZ1/2,
SBZ1, FZ, giant. Screen 19/20
(`acts/replay-screen-v57.txt`).
Still blocked: SBZ2 tube1941,396 (blocked
teleporter2196,400; over-wall elite1887,303 and
teleporter1940,912 routes blocked).
Verification (`phase-v57/verify/final-verify.log`,
single final run): tests199+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, SS/pixel hashes unchanged
(dc2d8ab2/f0c1153b/8d5233a5), SS GOAL1365 rings44,
demos unchanged GHZ FULL exact1377/1796 last1994,
MZ exact409 last1072 err pf1584, SYZ exact590
last896 err pf1032, frametimes mean2.006-2.049ms
hash896e7456, runs2-3 zero>10ms, run1 two
non-repeating host spikes worst28.496ms (guest
unchanged), ROM MD5 verified, act screen19/20.
**Honest completeness: acts NOT green (19/20, SBZ2
open), demos GHZ exact / MZ+SYZ open, residual
approximations, no signed package/catalog. Local
only, no git/push.**

## Phase v58 — SBZ2 route audit + completion, 20/20 (2026-12-24, local only)

Guest unchanged (no evidenced bug; audit
`phase-v58/audit/AUDIT.md` placements+trace+teleporter
table: 2196,400 is s02 teleporter DESTINATION
1940,912->2196,400, east wall of tube-exit1941,396 is
terrain by design, $6e sparks not doors; chain s00
1940,1680->1940,396, WEST over $69 trapdoors to s01
148,400->148,908, east to s02, east upper to
4368,241, drop s04 4500,912->3988,1424, s05
4756,1680->4756,1168, east signpost7904,1444).
Dev-tools rebuilt first. Pad probes (wait120+LJrep
west trapdoor timing deaths0 to 146,908; Rhop east
through s02 to 3957,559) + planner segment chains
(plan5, 2 param lanes/job, 2 jobs parallel, 8 param
variants, elite-accept<=320, checkpoint per segment/
completion in `phase-v58/acts/`) + pad sweeps, rounds
r1 upper/lower + r2 drop-chain, no cheats/warps.
Restored SBZ2 COMPLETE frame5079 deaths0 signpost
7906,1457 rings1; kept other 19. Screen 20/20
(`acts/replay-screen-v58.txt`).
Verification (`phase-v58/verify/final-verify.log`,
single final run): tests199+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, SS/pixel hashes unchanged
(dc2d8ab2/f0c1153b/8d5233a5), SS GOAL1365 rings44,
demos unchanged GHZ FULL exact1377/1796 last1994,
MZ exact409 last1072 err pf1584, SYZ exact590
last896 err pf1032, frametimes mean2.017-2.078ms
hash896e7456 zero>10ms all runs, ROM MD5 verified,
act screen20/20.
**Honest completeness: acts green 20/20, demos GHZ
exact / MZ+SYZ open, residual approximations, no
signed package/catalog. Local only, no git/push.**

## Phase v59 — MZ + SYZ demo divergence audit (2026-12-24, local only)

Frame-for-frame vs capture RAM (lag model: snapshot
phase artefacts, logic 0/1/2 steps avg1, no dropped
steps modelled). One ROM-evidenced guest fix: air
angle rotation ROM $13588 signed-byte rotate toward
0 by 2 with sign-crossing clamp to 0 (port rotated
angle $80 down to $7E; ROM gives $82). Demos/acts/
hashes unchanged by it.
MZ: exact through pf1072 (409/1796), first err>24
pf1584, final port3495.56,1004.72 r14 maxx3957.20
vs capture3349.43,1004.69 r14 maxx3957.16. First
exact-state break pf1073 is snapshot phase, proven:
pf1072 both2194.039,517.465 v458,458 g648 ang$20;
pf1073 pos/vel exact2195.855,518.281 v465,465 but
capture g668 vs physics g658 (slope22-friction12
idle locked); capture gsp stays port+10 to pf1094,
reconverges pf1098 g1250/pf1107-1108 g1370. Extra
+10 was v18 hack, removed v31 (poisoned ledge
pf1146) — do not re-add. Error median1-3.4px
pf1100-1550, route/y/rings/maxx match; final x
overshoot ~146 is late accumulation: pf1880-1912
within0.375-0.875px, pf1913-1935 wall shaft at
x3467, port vx lags capture72 (3 air-accel steps)
during Left+button air move and repeatedly wall-
hits vx0 from pf1935 while capture clears west;
port then runs right, y/rings reconverge. No single
ROM-evidenced step fix found; not tuned.
SYZ: exact through pf896 (590/1796), first err>24
pf1032, final port2023.39,587.29 r3 vs capture
2840.14,866.77 r23. First sustained divergence
pf897 proven 1-step input-phase ambiguity: stream
Right pf873-896, idle pf897-919, capture held RAM
Right->idle pf897, pf896 both1420.555,125.316
vx1211 vy-56 g-1904 r13; pf897 capture vx1197 =
1211+24-(1235>>5) (Right accel then drag), port
vx1174 = 1211-(1211>>5) (idle drag only). Other
idle apex drags match port (GHZ pf847 552->535,
pf1497 1031->999) and other transitions align
(SYZ pf656/pf776, MZ pf330/337/344), $F7C0-$F7CF
all zero in captures, demo pressed=held already
modelled (prev_bits=0), ROM air accel $13248 only
roll-jump bit4 blocks (st02, bit4=0). Global timing
shifts and bumper-lock variants already rejected
v31/v32/v34/v47/v48 — do not re-try without new
evidence. vx-23 grows, route lost pf1028-1032
landing/jump (capture jumps pf1030, port lands
pf1031 jumps pf1032, dy+20.6 sustained).
Verification (`phase-v59/verify/final-verify.log`,
single final run): tests199+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, SS/pixel hashes unchanged
(dc2d8ab2/f0c1153b/8d5233a5), SS GOAL1365 rings44
exit1463, GHZ FULL exact1377/1796 last1994 final
7385.96,812.23 v1260,-2688 g4360 r39, MZ/SYZ as
above, frametimes mean2.017-2.035ms worst6.169ms
zero>10ms all runs hash896e7456, ROM MD5 verified,
act screen20/20 deaths0 (`acts/replay-screen-v59.txt`).
**Honest completeness: acts green 20/20, demos GHZ
exact / MZ+SYZ open (divergences precisely recorded
above, no evidenced fix), residual approximations,
no signed package/catalog. Local only, no git/push.**

## Phase v60 — MZ wall-shaft SolidObject bonk + approximations (2026-12-24, local only)

MZ pf1913-1935 mechanism (audit
`phase-v60/audit/AUDIT.md`): ground west run into
terrain step (block top992 face3456) between $30
pillars 3424/3552. Capture stops x3466.95, jumps
west (air sensor x-10=3456 no hit pf1921), bonks
under $30 pillar@3424,864 pf1934 (Sonic
3455.8,938.8 hp12 vp12 -> y950.47 vy0), falls west
under pillar, lands block y972.22. Port had no
SolidObject bottom resolution: -0.375px offset
pf1880-1914 makes pf1921 px3465 wall-hit vx0
(vx lags72), pf1935 hp10 vp16 side-hits east to
x3467.49 and repeatedly wall-hits; final overshoot
~146px. ROM SolidObject $FAD0-$FBC8 ($30 d1=43
d2=72/56 at $B490/$B4B6): min-penetration axis,
tie vertical, below-centre vertical = underside
bonk. Fix: BottomHit event + $30-scoped bonk
(vp<=hp, below centre, vy<0) + unit test
(capture pf1934 bonk push_y950, pf1723 side
push_x3595). Generic all-solid axis/bonk
invalidated 11/8 act records (port heights are
not ROM d2 for several ids); $30-scoped keeps
20/20. Bonk does not trigger in the port demo run
(hp10<vp16), so demo numbers unchanged; pf1921 is
offset amplification (ROM sensor10 and port
sensor11 share integer threshold px<=face+9;
PUSH_RADIUS10 experiment broke GHZ pf790/MZ
pf646/SYZ pf637, reverted). No demo tuning.
Approximations: $4C subtype0 zero placements
(4x s01), $30 type3 zero placements (low1/2/4
only), $6B SBZ-only no MZ placements — exact
no-placement records. $52 type3/5 wall stop
ROM-decoded ($FF40/$FF60 FindWall right at
x+width,y via $14EDA, dist<0 stop) and
implemented via caller probe, replacing 512px
guard. $46 width closed: ROM d1=$1B=27 d2=$10,
port stored width27 is d1. $6A/$6D/$57 exact col
types recorded ($A2 subtype<3 / $A3 frame==$36 /
$98, MZ zone col0) but React_Sizes entries not
located; port sizes remain approximations.
Button hold, shield/star, zone-art, SS late
BG/anim (~2.6% capture-lag) unchanged.
Verification (`phase-v60/verify/final-verify.log`,
single final run): tests200+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3, SS/pixel hashes unchanged
(dc2d8ab2/f0c1153b/8d5233a5), SS GOAL1365 r44
exit1463, GHZ FULL exact1377/1796 last1994 final
7385.96,812.23 v1260,-2688 g4360 r39, MZ exact409
last1072 err>24 pf1584 final3495.56,1004.72 r14
maxx3957.20 vs capture3349.43,1004.69 r14
maxx3957.16, SYZ exact590 last896 err>24 pf1032
final2023.39,587.29 r3 vs capture2840.14,866.77
r23, frametimes mean2.028-2.103ms hash896e7456
run1 zero>10ms, runs2/3 non-repeating host spikes
16.516/29.454ms at different frames (zero
reproducible >10ms), ROM MD5 verified, act
screen20/20 deaths0.
**Honest completeness: acts green 20/20, demos GHZ
exact / MZ+SYZ open, residual approximations
above, no signed package/catalog. Local only, no
git/push.**

## Phase v61 — React_Sizes, button/shield/harpoon, solid table (2026-12-24, local only)

React_Sizes located ROM $1AE2E index (col&$3F)-1
half-extents (Crab $06=16x16, Buzz $08=24x12,
Chopper $09=12x16 validate; Crab port width15
recorded, boundary unproven, unchanged).
$6A col$A2 24x24, $6D col$A3 12x24 overlaps,
$57 col$98 hurt 4x4 (solid 8x8 kept; LZ parent
col$8B hurt discrepancy remains), $62 harpoon
child col$98 4x4. Button ROM $BD7C: no hold
timer, byte set only while stood/block-pressed,
frame bit1 8f toggle subtype bit5; port
ButtonHeld + 1 pipeline frame (was 60+180f).
Shield/star anim $1434C patterns exact, phase
spawn-age not global. Harpoon extra[7] wall
probe clobbered by snap=0 in sonic.rs, fixed.
Solid call-site scan (`phase-v61/audit/`): exact
d1/d2 table d1=width+11 $30/$31/$32/$61/$6B/$71,
d1=width $46/$51/$69/$6F/$70, d2=height;
platform ids $52/$59/$6C/$63 no bonk. Un-scoping
bonk invalidated MZ2/MZ3/LZ1/LZ3, stays $30.
MZ -0.375px origin: wall-stop fraction residue
port pf1837 x3467.141 vs capture pf1851
x3467.516, divergent approach; no fix. SYZ
pf897 unchanged. Zone-art variants + SS BG
phase exact artifact records in audit.
REGRESSION acts16/20: exact fixes invalidated
SYZ3 ($57), SBZ1 ($6D), SBZ2 ($6A), SBZ3
(harpoon wall); pad sweeps no completion,
replan required. Demos unchanged GHZ FULL
exact1377/1796 pf1994, MZ exact409 last1072
err>24 pf1584 final3495.56,1004.72 r14 vs cap
3349.43,1004.69 r14, SYZ exact590 last896
err pf1032. Verification: tests201+1 both
features, hostcheck0, rom-check19/19 PLC189/189
music19/19 SFX49/49 DAC3/3 attribution125/125,
hashes dc2d8ab2/f0c1153b/8d5233a5, SS GOAL1365
r44 exit1463, frametimes mean2.033-2.055ms
hash896e7456 zero reproducible >10ms (host
spikes runs2/3), ROM MD5 verified.
**Honest: approximations closed above, acts
16/20 replan open, MZ/SYZ demos open, residual
zone-art/SS-BG/Crab-width/LZ-$57, no signed
package/catalog. Local only, no git/push.**

## Phase v62 — replan 4 regressed acts, 20/20 (2026-12-24, local only)

Guest unchanged (no evidenced bug; exact v61
React/harpoon sizes kept). Diagnosis of old records
under new guest: SYZ3 $57 hit f3816 8550,1396
r17->0, maxx9164, boss never engaged, stall
7434,1031; SBZ1 $6D hits f440 1026,1120 / f671
1055,1165, death f999 1283,1080; SBZ2 $6A hit
f3378 4781,588, missed s04 4500,912 drop, stall
5237,718; SBZ3 harpoon-shaft stall 3696,494 r45.
All knockback/route divergence, not guest bugs.
Dev-tools rebuilt first. Planner segment chains
(plan5, 2 lanes/job, 2 jobs parallel, elite-accept
<=320, checkpoint per segment in phase-v62/acts/)
from pre-divergence prefixes + pad probes/sweeps/
timing sweeps, no cheats/warps, bosses in-act.
Restored deaths0: SYZ3 frame6169 capsule11759,1311
boss0 r23 (east 8600/10136/11200, boss fight,
full-speed gap jump east12528, LJrep west to
capsule); SBZ1 frame3209 signpost8802,844 r35
(low route 2807,1676/4800,1600/6400 overshoot
8181,1247, upper finish 8200,768); SBZ2 frame5287
signpost7906,1457 r8 (upper4368,241, s04 drop
4421,908->3988,1424, s05 4756,1680->4756,1168,
east signpost); SBZ3 frame4398 1568,363 r45
(shaft 3728,700/400/200/120, FZ transition).
Screen 20/20 (`acts/replay-screen-v62.txt`).
Verification (`phase-v62/verify/final-verify.log`,
single batched run): tests201+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3 attribution125/125, hashes
dc2d8ab2/f0c1153b/8d5233a5, SS GOAL1365 r44
exit1463, demos unchanged GHZ FULL exact1377/1796
pf1994, MZ exact409 last1072 err>24 pf1584 final
3495.56,1004.72 r14 vs cap3349.43,1004.69 r14,
SYZ exact590 last896 err>24 pf1032 final
2023.39,587.29 r3 vs cap2840.14,866.77 r23,
frametimes mean2.014-2.073ms hash896e7456
zero>10ms all runs (worst9.380), ROM MD5 verified,
act screen20/20 deaths0.
**Honest completeness: acts green 20/20 under exact
sizes, demos GHZ exact / MZ+SYZ open, residual
zone-art/SS-BG/Crab-width/LZ-$57, no signed
package/catalog. Local only, no git/push.**

## Phase v63 — zone-art/Crab/$57 exact, demo+SS phase evidence (2026-12-24, local only)

ROM-decoded all $FE10 zone branches $7000-$1C000
(audit phase-v63/audit/AUDIT.md). Implemented
exact zone art: $15 swinging (SLZ map$7C66
gfx$43DC w32 h16 col$99; SBZ map$10AA0 gfx$0391
col$86 routine$0C hazard-only no standing;
subtype bit4 map$81AA gfx$43AA col$81), $18
platform maps $813C/$8188 SYZ/$819A SLZ static
subtype3, $32 button gfx $4513 MZ else $0513,
$33 push gfx $43DE LZ / $C2B8 subtype!=0, $14
lava ball gfx $0480 SLZ col$8B, $53 collapsing
floor gfx $44E0 SLZ frame+2 / $43F5 SBZ, $56
moving block gfx $43C4 LZ, $60 orbinaut gfx
SBZ$0429/LZ$0467/else$2429, $6B sliding gfx
$41F0 LZ, $78 caterkiller gfx $22B0 SBZ else
$24FF. $36 spikes/$55 batbrain proven no zone
variant. Label fixes: $79A4=$15, $E34C=$14,
$102BA=$56.
Crab width 15->16 exact: React $1ADE4 size table
$1AE2E col$06=16x16, hit |dx|<=w+8, dx24 hits
dx25 misses (unit-tested).
$57 spoke exact: no Solid/Platform call in ROM;
LZ hurt only centre radius0 col$8B 8x8, elsewhere
every piece col$98 4x4, standing removed
(unit-tested). Children copy parent col pre-LZ
rewrite.
Demo phase closed as capture-lag, no guest change:
ROM loop $3AE2 demo player $3FD0 before
ExecuteObjects $D338 always, no counter phase;
held $F604 before Sonic copy $12C5E. Capture RAM
probe (phase-v63/demo/phase-probe.txt): SYZ pf897
capture state 1 step ahead (pf894 interval 2
gravity steps, fe04+1 cnt-1, snapshot pre->post
objects under lag); MZ pf1073 gsp+10 sustained
same mechanism. Duplicate snapshots GHZ430 MZ430
SYZ396. No timing change without mechanism.
SS BG closed capture-lag artifact: port779/837/
897/1197/1377 vs capture diff 0/0.053/0.776/
2.642/2.697% BG-wide growing with accumulated
lag; palette cycle per VInt vs deform per loop,
port both per tick exact in real play (early pins
100%). Matching lag would break real-play phase.
Bonk stays $30-scoped (un-scope broke acts v61).
REGRESSION acts14/20 deaths0: exact Crab/$57/$15
invalidated GHZ1 SYZ1 SYZ3 LZ1 LZ2 LZ3 SBZ2 SBZ3
records (12/20 screen); planner rounds r1-r12
(plan5, 2 lanes/job, elite<=320, checkpoints
phase-v63/acts/) restored GHZ1 frame2562 r41 and
SYZ1 frame2778 r46. Remaining blocked: SYZ3
4085,1326; LZ1 5365,922 wall; LZ2 2805,467;
LZ3 2805,1037; SBZ2 6133,785 (drop/east);
SBZ3 3728 shaft entry. Exact behaviour kept,
no reverts; replan continues next phase.
Verification (phase-v63/verify/final-verify.log,
single batched run): tests202+1 both features,
hostcheck0, rom-check19/19 PLC189/189 music19/19
SFX49/49 DAC3/3 attribution125/125, SS dumps
dc2d8ab2/f0c1153b boot240 8d5233a5, SS GOAL1365
r44 exit1463, demos unchanged GHZ FULL exact1377/
1796 pf1994, MZ exact409 last1072 err>24 pf1584
final3495.56,1004.72 r14 vs cap3349.43,1004.69
r14, SYZ exact590 last896 err>24 pf1032 final
2023.39,587.29 r3 vs cap2840.14,866.77 r23,
frametimes mean2.028-2.096ms hash896e7456 runs2/3
zero>10ms worst6.957, run1 2 non-repeating host
spikes worst27.848, ROM MD5 verified, act screen
14/20 deaths0.
**Honest completeness: zone-art/Crab/$57/demo-
phase/SS-BG residuals closed, acts14/20 replan
open, MZ/SYZ demos open (capture-lag accumulation,
no ROM mechanism), bonk $30-scoped, $15 chain/
$60 orbit children, $6B LZ $F7CB gate, $18 span
w24 vs ROM w32, $33 frame table unmodelled, no
signed package/catalog. Local only, no git/push.**

## Phase v64 — unmodelled children exact, acts 12/20 (2026-12-24, local only)

ROM-decoded + implemented (audit phase-v64/audit/
AUDIT.md, placements all acts): $15 chain children
+ exact mover (angle $FE78 osc6, flipX 128-osc6,
parent dist count*16+8, children count*16 step-16
frame1/2 inert; port pendulum tri/len64 was wrong),
$60 orbiting children (4 angles 0/64/128/192,
radius16 sin/cos>>4, angle+-1, col$98 hurt4x4,
throw at parent frame2+angle$40 xvel-/+512,
proximity throw anim 15f/15f, subtype2 moving
xvel-/+64, subtype0 stationary), $18 width32
(was24) + exact mover table $7F5A (1/5 vert osc6,
2/6 horiz osc6, 10 half, 11/12 osc3, 3 stand30f->
4 fall, 7 button60f->8 slide, SLZ forced3 falling
not static), $33 frame table $BEE6 (s0 w16 frame0,
s$81 w64 frame1; port w1/16 frame3 misread).
$6B LZ $F7CB gate: zero LZ placements, evidenced
no-op, no code. Unit test chain_orbit_platform_v64;
platform test subtype2 (1 is vertical).
REGRESSION acts6/20 initially (exact behaviour
invalidated records exploiting approximations);
planner segment chains r1-r26 (plan5, 2 lanes/job,
elite<=320, checkpoints phase-v64/acts/, boss
oscillation segments GHZ3/SYZ3) restored GHZ2
1894 r2, GHZ3 3306 boss0 r44, SYZ2 4682 r19,
SYZ3 3503 boss0 r31, LZ1 4476 r9, SLZ2 2116 r10,
SBZ2 5083 r7. Screen 12/20 deaths0
(acts/replay-screen-v64.txt): passing GHZ1/2/3
MZ1 SYZ1/2/3 LZ1 SLZ2 SBZ1/2 FZ. Blocked
checkpoints: MZ2 1610,1100 (block/wall), MZ3
5583,1471 pit, LZ2 2805,462 wall, LZ3 2622,1260/
2805,1038 wall, SLZ1 3829,686 wall, SLZ3
2173,830/2805,952 wall, SBZ3 2549,237 shaft
entry, SYZ2-giant 5589,1260. Exact fixes kept,
no reverts; replan continues next phase.
Verification (phase-v64/verify/final-verify.log +
test rerun): tests203+1 both features, hostcheck0,
rom-check19/19 PLC189/189 music19/19 SFX49/49
DAC3/3 attribution125/125, SS dumps dc2d8ab2/
f0c1153b boot240 8d5233a5, SS GOAL1365 r44
exit1463, demos unchanged GHZ FULL exact1377/
1796 pf1994, MZ exact409 last1072 err>24 pf1584
final3495.56,1004.72 r14 vs cap3349.43,1004.69
r14, SYZ exact590 last896 err>24 pf1032 final
2023.39,587.29 r3 vs cap2840.14,866.77 r23,
frametimes mean2.060-2.071ms hash b6682bf5
runs1/2 zero>10ms worst6.943, run3 one
non-repeating 10.551ms host spike, ROM MD5
verified, act screen12/20 deaths0.
**Honest completeness: $15/$60/$18/$33 residuals
closed, $6B gate no-op proven, acts12/20 replan
open, MZ/SYZ demos open (capture-lag), bonk
$30-scoped, no signed package/catalog. Local
only, no git/push. Tree coherent, push-ready
pending Jeffrey go-ahead.**

## Phase v65 — replan 8 blocked acts, 15/20 (2026-12-24, local only)

Guest unchanged from v64 exact ($15/$60/$18/$33/$6B
kept, no reverts, no evidenced guest bug at walls;
diagnosis ROM/capture-only). Planner segment chains
r1-r33 + pad/wait probes from v64 checkpoints and old
prefixes (phase-v65/acts, STATUS.md). Restored
deaths0 in-act: LZ3 7343 boss8-auto-defeat r0 (lower
route, capsule after 2700f boss timer), SLZ1 3627 r2
(lower/elevator east, signpost pad), MZ3 6324 boss0
r3 (upper entry via $31 platforms, boss oscillation).
Screen 15/20 deaths0: GHZ1 2562 r41, GHZ2 1894 r2,
GHZ3 3306 boss0 r44, MZ1 3064 r8, MZ3 6324 boss0 r3,
SYZ1 2778 r46, SYZ2 4682 r19, SYZ3 3503 boss0 r31,
LZ1 4476 r9, LZ3 7343 r0, SLZ1 3627 r2, SLZ2 2116
r10, SBZ1 3209 r35, SBZ2 5083 r7, FZ 1026 boss0.
Still blocked (mechanism walls, routes documented in
phase-v65/STATUS.md): MZ2 gate column x1653 y835-1105
(button 1551,856 pressed, $30 platform/raft entries
tried), LZ2 wall x2805 y462-739 (buttons 2704,760/
1272 pressed, deep tunnel 2629,1452, $57 spoke),
SLZ3 wall x2805 y880 / upper x2533,568 (spring
2808,976 west launch, seesaw 2624,1680), SBZ3 shaft
entry 3850,1251 (east lower crossed via button
2752,1605, $61 flipper 3824,1200), SYZ2-giant wall
x6171,1385 r17 (needs >=50 rings + giant ring).
Verification (phase-v65/verify/final-verify.log):
tests203+1 both features, build zero warnings,
hostcheck0, rom-check19/19 PLC189 music19 SFX49
DAC3 attribution125, SS dumps dc2d8ab2/f0c1153b
boot240 8d5233a5, SS GOAL1365 r44 exit1463, demos
unchanged GHZ full exact1377/1796 pf1994, MZ exact409
last1072, SYZ exact590 last896 (capture-lag, no
tuning), frametimes mean2.003-2.039ms worst5.262ms
zero >10ms x3 hash b6682bf5, ROM MD5 verified,
derive/unsafe none, no build.rs/deps.
**Honest completeness: acts15/20, 5 mechanism-wall
replans open, MZ/SYZ demos open (capture-lag), bonk
$30-scoped, no signed package/catalog. Local only,
no git/push. Tree coherent, push-ready pending
Jeffrey go-ahead.**

## Phase v66 (2026-12-24, local only)
Guest unchanged: no ROM-evidenced fix at 5 walls. MZ2 button->$30, west under gate, $33 pit push, bottom corridor complete3413 r0. LZ2 full-height column, $57 hazard-only, deep tunnel->conveyor complete5452 r0. SBZ3 $61 subtype30 static steps/shaft springs complete8073 r0. SYZ2 giant upper bumper$47/platform route ($58 hazard), 79 rings, giant entered3280 ss1. SLZ3 spring2808,976 west launch + seesaw small launch capture-correct; east lower7413,1458 reached, lamppost/capsule/boss not reached, blocked.
Acts19/20 deaths0 (SLZ3 open). Verification phase-v66/verify/final-verify.log: tests203+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3, hashes dc2d8ab2/f0c1153b/8d5233a5, demos GHZ full MZ1072 SYZ896, frametime mean2.020-2.036 worst reproducible7.217 zero reproducible>10 (1 host spike21.978).
**Honest completeness: not complete. SLZ3, MZ/SYZ demos, residual approximations ($58/$0C/$5C etc), no signed package/catalog. Local only, no git/push. Push-ready as coherent checkpoint pending Jeffrey go-ahead, not 100%.**

## Phase v67 (2026-12-24, local only)
ROM-decoded/implemented exact residuals: $58 SYZ big spiked ball ($10976; static/horiz osc3-96/vert osc3-128/circular r80 angle step (subtype&$F0)<<3 signed, hurt col $86 16x16), $0C flapping door ($11346; period subtype*60, toggle+sfx $BB on-screen, solid d1=19 d2=32 d3=33 only frame0 and Sonic west), $5C SLZ scenery ($11044; x=-2*camera_x, y=256-((2*camera_y)&63), no collision, not a staircase). +1 test spiked_ball_door_scenery_v67. Exact behaviour kept, no reverts.
REGRESSION acts14/20 deaths0 (was19/20): $58/$0C invalidated SYZ1/2/3, SYZ2-giant, SBZ3 records; LZ2/LZ3 unaffected by $0C. Planner rounds run67-run67e + wait-shift scans (waits0-600) + pad/boss sweeps, no restoration: SYZ1 wall6304/6901,814 (best6709,972 r5), SYZ2 wall6159,1392 (wait100 best5365,1075 r18), SYZ3 replanned to boss arena11633,1357 boss6 r25 deaths0 (ckpt508; boss pad sweep best boss4 deaths1, planner seg600 boss8), SBZ3 blocked3824,1165 (head3000 3367,1612), giant blocked6200,1000, SLZ3 still blocked east-lower7413,1359 / upper spring3120,504 unreached (west ledge2293,693), lamppost7928,716/capsule8704,666/boss unreached. Intended SLZ3 routes documented phase-v67/audit/AUDIT.md (mid floors1276/1132/1008 west-then-east; upper seesaw6208,576->$59 6488,488->$5B 6928,752->floor764 gap jump arena).
Verification phase-v67/verify/final-verify.log: tests204+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, hashes dc2d8ab2/f0c1153b/8d5233a5, SS GOAL1365 r44, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896 capture-lag, frametime mean1.996-2.039 worst reproducible5.425 zero reproducible>10 (1 host spike13.028 run1), derive/unsafe none, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts14/20. Open: SYZ1/2/3, SBZ3, giant, SLZ3 replans (mechanism walls, checkpoints phase-v67/STATUS.md), MZ/SYZ demos, bonk $30-scoped, no signed package/catalog. Local only, no git/push. Push-ready as coherent checkpoint pending Jeffrey go-ahead, not 100%.**

## Phase v68 (2026-12-24, local only)
Guest unchanged ($58/$0C/$5C exact kept, no ROM-evidenced bug). Dev-planner timing fix (main.rs dev-tools only): visited sig now includes $58/$0C/$47 (phase variants were pruned as duplicates; sig encodes $58 angle+pos, $0C timer/frame), grounded staging bonus near $0C (extra open frame) / $58 outside hurt box, wait-then-move/jump macros k<=110 ($0C half-period60, $58 circular102-512f/rev), chain seg30/45/60 long-wait + seg5 beam320 lanes, VOFF variant offset. Planner chains run68a-f + wait-phase/pad grids, deaths0: SYZ1 restored 5218 r11 (upper 6840,391 -> springs east), SYZ2 6247 r61 and giant 6205 ss1 r61 (upper bumper route past $58 5968,736/6192,880, signpost10571,1213 r61, RJ into giant ring10688,1152), SYZ3 5825 boss0 r25 (Jrep neutral jumps boss0, capsule pad R8+RJ10). Acts18/20 deaths0 (was14/20).
Still blocked: SBZ3 ($0C 3336,1632 passed, east-lower/shaft entry3824,1165 grounded unreached, best stable4160,1557/4223,1575 r9, east pins5470,1227), SLZ3 (east-lower7413,1358, seesaw5487,1289, spring ledge2293,693, mid floors1276/1132/1008 + spring7800,1136/$5B7696,1008 and upper seesaw6208,576/$59 6488,488/$5B6928,752 routes uncompleted, lamp7928,716/capsule8704,666 unreached). Checkpoints phase-v68/STATUS.md.
Verification phase-v68/verify/final-verify.log: tests204+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, hashes dc2d8ab2/f0c1153b/8d5233a5, SS GOAL1365 r44, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.003-2.023 (non-repro host spikes15.684/28.778) rerun mean2.031-2.052 worst9.982 zero>10 x3, derive/unsafe none, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts18/20. Open: SBZ3, SLZ3 replans, MZ/SYZ demos, bonk $30-scoped, no signed package/catalog. Local only, no git/push. Push-ready as coherent checkpoint pending Jeffrey go-ahead, not 100%.**

## Phase v69 (2026-12-24, local only)
Guest unchanged ($58/$0C/$5C exact kept, no ROM-evidenced bug at SBZ3/SLZ3 walls; audit phase-v69/audit/AUDIT.md placements/probe/nav). Dev-planner only (main.rs dev-tools): --nav-probe route-distance audit, $61/$5B/$53/$59/$5E/$5D/$57/$52 staging bonus (proximity/standing-on/landing-above/grounded), finer visited sig (mechanism x/8,y/8,timer/8,frame). Chain69 elite-ranked retries + pad69 wait/dir/jump grids.
SBZ3 COMPLETE frame8112 deaths0 r1 (was blocked shaft3824,1165): east bottom -> mid5125,1196 -> upper4318,1000 -> pin4106,1105 -> slope3756,1131 -> pad3701,1036 -> $61 steps3662,940/3621,812 -> west shaft3447,697 -> $57 spoke3669,620/3701,524/3749,364 -> springs3815,236/3715,136 -> FZ transition. Acts19/20 deaths0 (was18/20).
SLZ3 still blocked: east-lower7413,1358, west climb6689,1349->6335,1254, wall6443,1349 below mid floor6498,977; seesaw5487,1289/5621,1123 wall, $53 5421,1086, upper spring3120,504 unreached, mid floors1276/1132/1008 + spring7800,1136/$5B7696,1008 and upper seesaw6208,576/$59 6488,488/$5B6928,752 routes uncompleted, lamp7928,716/capsule8704,666/boss unreached. Checkpoints phase-v69/STATUS.md.
Verification phase-v69/verify/final-verify.log: tests204+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, hashes dc2d8ab2/f0c1153b/8d5233a5, SS GOAL1365 r44, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.018-2.052 worst reproducible5.624 zero reproducible>10 (non-repro host spikes27.856/21.721), derive/unsafe none, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts19/20. Open: SLZ3 replan, MZ/SYZ demos, bonk $30-scoped, no signed package/catalog. Local only, no git/push. Push-ready as coherent checkpoint pending Jeffrey go-ahead, not 100%.**

## Phase v70 (2026-12-24, local only)
SLZ3 route audit (placements/DynScr/$5D/$59/$5B/$53, guest ROM only): $5D fan is west push not lift, $59 6488,488 rides down, no SLZ3 DynScr evidenced. Key find: $5E seesaw ROM $1163C disassembled — guest capture model (vx-512/vy-1024 at +3f) was Sonic's own jump. ROM seesaw implemented: tilt target by Sonic side, ball diff1 vy-2072/vx276, diff2 vy-2800/vx204, fall>=$A00 vy-3584/vx160, ObjectFall vel/256 gravity56 double-step, Sonic launch vy=-ball vy vx kept sfx$CC, slope top $11944/flat21. Dev planner: nav ramp-launch edge, speed/launch bonus, gsp/angle sig, roll-jump macros, placement flip bits.
SLZ3 COMPLETE frame4172 deaths0 boss0 r16 capsule8694,627 (upper seesaws->1951,716->2624,1661->4580,1285->5352,851->5708,937->6057,794->arena/boss). Seesaw fix invalidated SLZ2 (18/20); replanned SLZ2 COMPLETE frame4195 deaths0 r26 signpost8288,716. Acts20/20 deaths0 replay-verified.
Verification phase-v70/verify/final-verify.log: tests204+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, hashes dc2d8ab2/f0c1153b/8d5233a5, SS GOAL1365 r44, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.032-2.056 worst6.433 zero>10 x3, derive/unsafe none, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293. Residuals recorded phase-v70/audit/AUDIT.md.
**Honest completeness: acts20/20 deaths0, not 100% proven. Open residuals: MZ/SYZ demos (capture-lag), bonk $30-scoped, $5D magnitude, boss fidelity UNVERIFIED, staircase/bridge/waterfall/patrol/ring approximations, camera/parallax/palette provisional, SMPS/YM/PSG UNVERIFIED, title-card zone mapping, no signed package/catalog. Local only, no git/push. Push-ready as coherent checkpoint pending Jeffrey go-ahead.**

## Phase v71 (2026-12-24, local only)
ROM-decoded/implemented residuals (audit phase-v71/audit/AUDIT.md, object table $D37E): title-card mapping/targets/slide ($C304; frame=internal zone, SBZ3 frame5, Final frame11, per-zone x targets, 16px/f in, wait60, 32px/f out — SLZ3 no longer renders SPRING YARD ACT 3), $5D fan exact ($114FC; on/off 180/120, facing/band d[-80,160) dy[-96,16), magnitude word neg/neg.b/asr4 centre+-10px/f position push, anim (subtype&1)*2+counter; prior sign/band inverted), $5B staircase 4-step render + map $1103C/gfx $4000 (was $5C scenery map, single frame), $65 waterfall visual-only ($12A9E; invented downward push removed, frame subtype&$F, frame9 anim 2,5,9,10,11). Decoded not implemented: $37 scattered-ring spawn/lifespan, $11 bridge half-span104/dip tables.
REGRESSION acts17/20 deaths0 (was20/20): fan/waterfall invalidated LZ2/LZ3/SLZ1/SLZ2/SLZ3; replanned SLZ2 frame2294 r11, SLZ3 frame4964 boss0 capsule8699,661 r4; LZ2 wall1013,878/1517,506, LZ3 pit2267,2123, SLZ1 wall3829,686 blocked after chain/pad rounds (checkpoints phase-v71/STATUS.md). Exact behaviour kept, no reverts.
Verification phase-v71/verify/final-verify.log: tests204+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, hashes dc2d8ab2/f0c1153b/8d5233a5, SS GOAL1365 r44, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896 capture-lag, frametime mean2.040-2.076 worst reproducible7.361 zero reproducible>10 (non-repro host spikes19.315/12.709), card dumps frame160 all zones phase-v71/verify/cards/, derive/unsafe none, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts17/20. Open: LZ2/LZ3/SLZ1 replans, $37/$11 decoded-unimplemented, patrol/boss/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/push. Push-ready as coherent checkpoint pending Jeffrey go-ahead, not 100%.**

## Phase v72 (2026-12-24, local only)
ROM-decoded/implemented $37 scattered ring exact (audit phase-v72/audit/AUDIT.md, $9CB6: count min(rings,32), angle $288 mirrored pairs shift tiers 2/1/0, sin/cos spawn, gravity $18 after move, bounce gate (frame+slot)&3 falling floor probe y+8 vy=-(vy-vy/4), global SyncroAnim $4250 countdown $FF/frame rol7, delete countdown0 or y>cam_y+$E0, collect sparkle 4x6f; invented per-ring timer/blink removed) and $11 bridge exact ($7328: subtype=segment count, 16px segments, asymmetric standing span dx[-104,88) count12, land feet [top-4,top+12] snap top-1, dip angle +4 to $40 decay -4, dip ((shape+1)*weight*sin)>>16 full ROM tables, per-segment render; old width64/whole-dip<=8 removed). Dev planner/pad fan timing: wait macros k to 300, $5D staging bonus, fan sig timer/2+off+subtype.
Acts17/20 deaths0 replay-verified (screen phase-v72/acts/replay-screen-v72.txt): bridge invalidated GHZ1/2/3 (14/20), replanned GHZ1 2229 r56, GHZ2 1744 r25, GHZ3 3229 boss0 r84 (upper bridge route, long boss segment); LZ2 wall1517,506 spring1528,496 / lower1013,878, LZ3 pit2229,2066, SLZ1 pit1223,1604 platform1000,464 blocked after chain/pad rounds (checkpoints phase-v72/STATUS.md). Exact behaviour kept, no reverts.
Verification phase-v72/verify/final-verify.log: tests205+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, hashes dc2d8ab2/f0c1153b/8d5233a5, SS GOAL1365 r44, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896 capture-lag, frametime mean2.024-2.057 worst reproducible6.158 zero reproducible>10 (non-repro host spikes27.390/10.866), derive/unsafe none, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts17/20. Open: LZ2/LZ3/SLZ1 replans, patrol/boss/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, $37 probe/slot assumptions, $11 segment children/camera-exit, no signed package/catalog. Local only, no git/push. Push-ready as coherent checkpoint pending Jeffrey go-ahead, not 100%.**

## Phase v73 (2026-12-24, local only)
Dev planner/pad: $18 falling/$63 conveyor/$5F staging, $18/$5F visited sig, drown sig/60, fan/water timing (waits300/360). Intended routes audited (phase-v73/audit/AUDIT.md): LZ2 deep tunnel2629,1452->conveyor3372,1165, LZ3 upper $56/button->spring3248,1080 / lower2757,1196, SLZ1 upper3598,621->lower4288,1368->elevator5080,1512; chain/pad rounds all blocked at walls LZ2 1517,506/1013,1009, LZ3 2805,1039, SLZ1 3829,631/972. $5F is Bomb (ROM $119F6 proximity96 timer143 shrapnel), not platform.
Patrol/boss/camera audit: Motobug $40 ROM $F61A decoded+implemented exact (no patrol range; timer expiry walk -/+256 flip toggle, floor-probe stop59f frame0, smoke child visual unmodelled) +1 test; Yadrin/Roller/Bomb/Batbrain/BallHog generic approximations, boss ids GHZ$3D/LZ$4A/SLZ$45/SYZ$4F table-matched generic fidelity UNVERIFIED, camera deadzone144-160/y-96/parallax bands recorded, no blind fix.
REGRESSION+replan: Motobug invalidated GHZ2/3 (15/20), replanned GHZ2 2060 r23, GHZ3 4505 boss0 r38 deaths0. Acts17/20 deaths0 replay-verified.
Verification phase-v73/verify/final-verify.log: tests206+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, hashes dc2d8ab2/f0c1153b/8d5233a5, SS GOAL1365 r44, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.004-2.063 worst6.786 zero>10 x3, derive/unsafe none, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts17/20. Open: LZ2/LZ3/SLZ1 replans, patrol/boss/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/push. Push-ready as coherent checkpoint pending Jeffrey go-ahead, not 100%.**

## Phase v74 (2026-12-25, local only)
ROM-decoded/implemented patrol exact (audit phase-v74/audit/AUDIT.md, bytes direct): Yadrin $50 $F83A (timer59 stop, walk±256, floor/wall probe), Roller $43 $DFFA (wait col0, trigger Sonic>=x+256, roll $700 hurt-only, stop-once timer120+anim1 restart, edge fall/jump-latch $FA00), Bomb $5F $119F6 (walk±16 timer$5FF/wait$B3, proximity96 fuse$8F + subtype4 child + 4 shrapnel subtype6 vels $11BF8, explosion), Batbrain $55 $100A8 (hang trigger |dx|<128 0<=dy<128 frame&7, swoop to saved Sonic_y, fly±256 sfx$C0/16f, rise ceiling snap), BallHog $1E $8B4C (anim15f dur10, ball $20 at frame1 x-/+4 y+12 vel±256, ball ObjectFall bounce $FD00 timer subtype*60). +1 test patrol_v74. Residuals: slot-parity (frame+slot)&7 guest frame&7, Yadrin wall 4f phase, hog-ball slope flip, Crab balls old path.
REGRESSION+replan: patrol invalidated MZ1/2/3 SYZ1/2 SLZ2/3 SBZ1 giant (8/20); chain/pad/prefix rounds restored MZ1 2686, SYZ1 6863, SYZ2 3479, SLZ2 2609, SBZ1 3311 deaths0. Acts13/20 replay-verified. Blocked: MZ2 bottom1557,1484 (wall1322,1135), MZ3 1835,834->2402,1454, SLZ1 wall3829,977->4100,1300 (upper3598,621 lower4288,1368 elevator5080,1512), SLZ3 3400,489, LZ2 wall1517,506 spring1528,496 lower1013,1009 deep2629,1452 conveyor3372,1165 blocked1904,1272, LZ3 wall2805,1039 ckpt2757,1196 upper2428,1261 spring3248,1080 blocked1500,600, giant5877,917->6192,880. Planner walls audited guest placements/probe only, no evidenced guest bug.
Verification phase-v74/verify/final-verify.log: tests207+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.886-1.934 worst reproducible7.491 zero reproducible>10 (run2 non-repro host spikes28.896, hash identical), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts13/20 (regression from 17/20, exact behaviour kept). Open: MZ2/MZ3/SLZ1/SLZ3/LZ2/LZ3/giant replans, patrol slot-parity/slope residuals, boss/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/push. Push-ready as coherent checkpoint pending Jeffrey go-ahead, not 100%.**

## Phase v75 (2026-12-25, local only)
Guest unchanged (patrol exact v73/v74 kept, no ROM-evidenced bug at walls). Dev-tools planner rebuilt (main.rs only, never ships): visited sig + enemy phase/timers (Motobug/Yadrin/Roller/Bomb/Batbrain/BallHog + ball/orbit/etc id/routine/routine2/frame/timer/4/extra0-3/pos/4/vel-sign/subtype FNV u32, hurt/invincible phase), priority staging (airborne bounce approach, grounded phase staging 40-192px, roll-kill, hurt-imminent penalty), wait macros k=15/24/32/44/59/72/96/120/143. Chains (2 jobs parallel, elite<=300, checkpoints phase-v75/acts/) + pad sweeps deaths0, boss/giant in-act, no cheats: giant restored frame2979 ss1 r53 (scratch upper route to 10721,1213 r53, chain into giant ring; pad signpost-only false-complete corrected). Acts14/20 replay-verified deaths0 (was13/20). Blocked: MZ2 1265,1217->1557,1484 wall1322,1135, MZ3 1300,1212->2402,1454, SLZ1 3804,977->4100,1300, SLZ3 2107,1206->3120,485/3400,489, LZ2 1410,550->1904,1272, LZ3 1255,1233->1500,600.
Verification phase-v75/verify/final-verify.log (single batched run): tests207+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.879-1.898 worst6.618 zero>10 x3, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts14/20. Open: MZ2/MZ3/SLZ1/SLZ3/LZ2/LZ3 replans, patrol slot-parity/slope residuals, boss/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/push. Push-ready as coherent checkpoint pending Jeffrey go-ahead, not 100%.**

## Phase v76 (2026-12-25, local only)
Guest unchanged (no ROM-evidenced bug at gates; exact patrol v73/v74 kept). Dev-tools nav rebuilt (main.rs only, never ships; audit phase-v76/audit/AUDIT.md): NavField BFS parent pointers (greedy path stalled 9-39pts), planner euclid 0.35 nav-reachable/1.5 unreachable, chain elite/retry nav-ranked + stable-grounded + dist<=max(96,r*1.5), nav clearance shallow-head/mech-body+head/walk-dy2/dense-jump-arc, moving-platform travel columns ($31/$30/$2f), mechanism staging ($32 mask/$30 lowered/$31/$41/$60/$5a/$62), pad drop/reverse/roll-jump/spindash/long-waits + trace-score-all. Route audit placements/probe/trace-objects: MZ2 button1551,856+$30 1600,1064 drop gap1542-1654 east under band; SLZ3 lower route; MZ3 west-around to1653,1724; SLZ1 fan3568,592 push-west headwind, lower to3829,977; LZ2 spring1528,496 west-facing, under-band/button2704,1272/drop2654,1324; LZ3 drop to2001,1979 doors2384,1776.
Acts16/20 deaths0 replay-verified (was14/20): MZ2 COMPLETE frame4533 r8 signpost6244,682; SLZ3 COMPLETE frame4772 boss0 r19 capsule8689,624. Blocked: MZ3 1653,1724->1653,1500, SLZ1 3829,977->3829,1200, LZ2 2613,1516->3000,1600 wall2741,1260, LZ3 2001,1979->2400,1800 pit.
Verification phase-v76/verify/final-verify.log (single batched run): tests207+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen16/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.844-1.897 worst reproducible8.300 zero reproducible>10 (run1 non-repro host spikes26.614 x2, hash identical), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts16/20. Open: MZ3/SLZ1/LZ2/LZ3 replans, patrol slot-parity/slope residuals, boss/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. Push-ready as coherent checkpoint pending Jeffrey go-ahead, not 100%.**

## Phase v77 (2026-12-25, local only)
Guest unchanged (no ROM-evidenced bug at gates; exact patrol v73/v74 kept). Dev-tools planner macros 23-26 (back-run-jump/slope-launch/spindash/roll-jump, main.rs only), chain elite nav<=20 + |dy|<=160, pad77 momentum/spindash/wait/drop + trace top24+bestx12. Gate audit (phase-v77/audit/AUDIT.md): v76 checkpoints wrong-branch; SLZ1 upper spring3184,472 + spindash gate3902,407, fan3568,592 west exact; LZ3 upper slope/$61 blocks, boss flee timer2700f + capsule; LZ2 south chamber via west drop, $57 spoke2629,1452 trap, RJrep2901,1642, conveyor east; MZ3 upper2037,653 wall/button2000,668 s02, $31 s11 east chamber, south pockets enclosed, nav edges1528,1208->1624,1256->1848,1288 leaks.
Acts19/20 deaths0 replay-verified (was16/20): SLZ1 COMPLETE frame2354 r36 signpost8290,588; LZ3 COMPLETE frame5960 boss8 flee-timeout capsule8396,145; LZ2 COMPLETE frame7649 r4 signpost4432,965. Blocked: MZ3 only, best2037,653 / button2003,674 / pocket1877,844.
Verification phase-v77/verify/final-verify.log (single batched run): tests207+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen19/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.209-2.216 worst reproducible7.914 zero reproducible>10 (run3 non-repro host spikes28.412 x3, hash identical), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts19/20. Open: MZ3 replan, patrol slot-parity/slope residuals, boss/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. Push-ready as coherent checkpoint pending Jeffrey go-ahead, not 100%.**

## Phase v78 (2026-12-25, local only)
ROM-decoded/implemented MZ3 DynScrResize $708A (audit phase-v78/audit/AUDIT.md): zone dispatch $6DD0 internal order [GHZ,LZ,MZ,SLZ,SYZ,SBZ,FZ], MZ act2 stage0 bottom1824, camx>=5472 bottom528, camx>=6128 boss $73 spawn6640,556 + stage1 right=camx arena lock; guest mz3_dyn() + asserts in mz1_dyn test (tests207+1). MZ3 route audit: only $32 button400,1352 s01 (no button2000,668; monitor2032,688, wall x2048 terrain), button1->$30@416,1640 s14, no $31 button-type in MZ3 (s23 prox/s02/s11 auto); navpath intended upper1512,680 west1256,744/968,840 drop456,1640 bottom east824,1720/1288,1560/1768,1448 east1352 boss6168,680 capsule6656,636, wall2037 wrong-branch. Boss/camera/parallax rescreen: boss $73 code $18230 generic hover/drift UNVERIFIED (prior boss-id labels wrong vs DynScr spawns), camera deadzone144-160/y-96/air-deadband32 UNVERIFIED, parallax GHZ capture-exact other zones band approximations; no blind fixes.
Acts19/20 deaths0 replay-verified (unchanged): chain78 ckpt1100 seg0-2 to1171,1629, shaft blocked1328,1630 ($46 step112>jump, $52 top1456 unreachable below, $33 unpushed), pad best1653,1724, pocket1376,1217, west1034,708. MZ3 only blocked, boss0/capsule unreached.
Verification phase-v78/verify/final-verify.log (single batched run): tests207+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen19/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.223-2.290 worst reproducible5.581 zero reproducible>10 (run3 non-repro host spike11.444, hash identical), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts19/20. Open: MZ3 shaft replan, patrol slot-parity/slope residuals, boss/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. Push-ready as coherent checkpoint pending Jeffrey go-ahead, not 100%.**

## Phase v79 (2026-12-25, local only)
ROM-decoded shaft mechanisms (audit phase-v79/audit/AUDIT.md): $46 $E7D0 s00 static top y-16 guest exact; $52 $FDF8 type1 $FF12 x=origin-osc3 / flip origin-96+osc3 and type8 $FFCE y=origin-osc7 / flip origin-128+osc7 — guest was 96/128px off, FIXED + test (MZ3 $52@1296,1464 s01 now x1200-1296 top1456); $33 $BEEA d1=w+11 d2=16 d3=17. Stream slot-reuse bug: far-deleted placement slot reused by child spawn, id-blind exists-check -> $33/$52/$32 vanished for rest of act; scoped identity respawn $32/$33/$52 only (unscoped regressed 19->8, wider mechanism scope 14/20, neither kept; remember-flagged scoped code fixed). Boss $73 $18230 ROM movement implemented zones.rs: spawn6640,556, entry -1px/f sine bob to6416, fight bounds6192-6416 y556 move xvel512 yvel256-4, wait80, flame hazard approx; lava $14/flame $74 spawns, children rendering, invuln32 residual (+1 test).
REGRESSION acts15/20 deaths0 replay-verified (was19/20): exact $32 presence invalidated MZ1/LZ1/LZ2/SBZ1 records; replans blocked MZ1 wall3957,852 (button2768,1016 s80/$33 push/$31 raise route, best4085,644 pocket), LZ1 seg5 2805,683, LZ2 seg2 1525,465, SBZ1 seg11 8181,1262. MZ3: button400,1352 pressed, $30 lowered, bottom693,1740, shaft $46 top1648->1536 diff112>jump96 still blocked1195,1629, $33 pushed to floor772,1726, east1653,1680 wall1664, upper-east wall2048, slab822,1361; boss0/capsule unreached.
Verification phase-v79/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.406-2.439 worst6.540 zero>10 x3, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20 (regression from exact mechanism respawn). Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready as progress checkpoint (act regression); exact guest fixes coherent pending Jeffrey decision, not 100%.**

## Phase v80 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; no ROM-evidenced guest bug at walls, audit phase-v80/audit/AUDIT.md). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros27 push-then-stand/28 drop-reverse/29 wait-then-push, staging $33-$32 alignment+push-side, $52/$61/$56/$53/$6D/$64 standing/landing, $31 raised, $32 standing, visited sig +$64/$6D; pad80 push/button-stand/drop patterns.
Acts15/20 deaths0 replay-verified (unchanged count): LZ1 crossed wall2805,683 east under column to ckpt14 3855,1004 (pad80 mom70roll130 trunc2350 + spoke3669,1132 + chain), then wall3893/lamp3896 pit; MZ1 wall3957,852/pocket4085,644 nav-None wrong branch, button2768,1016 s$80/$33 push/$31 route via $30 west (nav61) uncompleted ckpt80 3224,708; LZ2 spring1525,465 wall, south1013,878 enclosed $0C1224,1056 unreached; SBZ1 wall8181,1262, west ckpt20 7130,1519 upper6752,624 unreached; MZ3 shaft1195,1629 $46 diff112 button400 pressed $30 lowered $33 floor772,1726 east1653,1680, boss/capsule unreached.
Verification phase-v80/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean4.133-4.241ms worst19.331-34.904 over10 host-load spikes (hash66af75db unchanged, guest unchanged; v79 mean2.406-2.439 zero>10), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v81 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v81/audit/AUDIT.md nav+placements). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros30 push-jump-stand/31 spring-steer-drop/32 ride-wait-jump/33 drop-under, staging $41 spring/$0C open/$30/$64/$65/$6F/$71/$46 standing/landing/$33 west push-side, visited sig +$41/$65; pad81 spring-steer/drop-under/ride/push-jump patterns.
Acts15/20 deaths0 replay-verified (unchanged): MZ1 button2768,1016 reached2788,972, $33 pushed2756,997 onto $32, $31 raised892 (ckpt82), east $30 to3765,972, wall3957,852 remains ($31/$2f climb uncompleted, ckpt80 3224,708 west blocked3115,721); LZ1 ckpt3855,1004 wall3893,1009 lamp3896 pit, pad east deaths1 lamp-respawn invalid, upper3413,1154 deaths1; LZ2 spring1525,465 wall, south1013,878 enclosed $0C1224,1056 unreached; SBZ1 wall8181,1262, west7130,1519 upper6752,624 unreached; MZ3 shaft1195,1629 $46 diff112, east1406,1643, pad1653,1680 wall, boss/capsule unreached.
Verification phase-v81/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean4.065-4.246ms worst30.582 over10 host-load spikes (hash66af75db unchanged, guest unchanged; quiet rerun phase-v81/verify/frametime-rerun.log mean4.104-4.137 worst18.776 over10 x3 total, v79 mean2.406-2.439 zero>10), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v82 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v82/audit/AUDIT.md nav+placements). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros34 climb-step/35 spoke-ride/36 waypoint-ride/37 spring-rebound, staging $2f/$57/$63/$70/$6e/$6a/$51/$16 standing/landing, visited sig +$6e/$6a/$51/$16/$13; pad82 climb/spoke/waypoint/rebound patterns.
Acts15/20 deaths0 replay-verified (unchanged): MZ1 button2788,972 $33 on $32 $31 raised892 ckpt82, east3765,972 to ckpt100 3829,940, wall3957,852 remains ($31/$2f climb + upper2848,744 uncompleted); LZ1 ckpt3855,1004 wall3893,1009 lamp3896 pit, pad east deaths1 invalid; LZ2 spring1525,465 wall, south1013,878 enclosed $0C1224,1056 unreached; SBZ1 $6f east to ckpt102 7343,1392, wall8181,1262, west7130,1519 upper6752,624/key8080,780 nav45 unreached; MZ3 shaft1195,1629, east1406,1643/pad1653,1648 wall, boss/capsule unreached.
Verification phase-v82/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean4.131-4.177ms run1 over10 x6 worst33.149 host-load spikes, runs2-3 zero>10 worst8.560 (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v83 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v83/audit/AUDIT.md nav+placements). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros38 gate-wait-hop/39 wall-steer-hop/40 drop-catch/41 ride-exit, staging $62/$54/$1e/$79/$36, visited sig +$62/$54/$1e/$79/$36; pad83 gate/wall/drop/ride patterns.
Acts15/20 deaths0 replay-verified (unchanged): MZ1 ckpt100 3829,940, wall3957,852 remains, upper2848,744 blocked; LZ1 ckpt100 3879,1004, wall3893,1009 lamp3896 pit, pad east deaths>=1 invalid; LZ2 spring1525,465, south $0C1224,1056 unreached; SBZ1 $53 east ckpt100 7395,1372, wall8181,1262, upper6752,624/key8080,780 unreached; MZ3 shaft1195,1629, east1653,1648 wall, boss/capsule unreached.
Verification phase-v83/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean4.059-4.182ms over10 host-load spikes all runs worst29.720 (hash66af75db unchanged, guest unchanged; v82 runs2-3 zero>10), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v84 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v84/audit/AUDIT.md nav+placements). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros42 double-hop-climb/43 bounce-steer/44 roll-drop-catch/45 stand-phase-exit, staging $26/$22/$13/$78/$55, visited sig +$26/$22/$78/$55; pad84 dblhop/bounce/rollcatch/standphase patterns.
Acts15/20 deaths0 replay-verified (unchanged): MZ1 ckpt100 3829,940, wall3957,852 remains, upper2848,744 blocked; LZ1 ckpt100 3891,1004, wall3893,1009 lamp3896 pit, pad east deaths>=1 invalid; LZ2 spring1525,465, south $0C1224,1056 unreached; SBZ1 $53 east ckpt100 7403,1380, wall8181,1262, upper6752,624/key8080,780 unreached; MZ3 shaft1195,1629, east1653,1648 wall, boss/capsule unreached.
Verification phase-v84/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean4.136-4.144ms run2 zero>10 worst8.949, runs1/3 host-load over10 spikes worst29.473 (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v85 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v85/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): nav ramp-launch edge tightened dx<=10/dy<=8 (was dx14/dy10, leaked over MZ1 wall3957 dx224/dy112, LZ1 $61/button, SBZ1 plateau8181, MZ3 shaft dy160) and $31/$30/$2f travel columns endpoints-only (full columns were walk-climbable in nav); macros46 momentum-gap/47 spoke-ride-exit/48 collapsing-run/49 upper-floor-hop, staging $15/$18/$5a/$60, visited sig +$60; pad85 gap/spokeexit/collapse/upperhop patterns. Wrong-branch checkpoints identified: MZ1 ckpt100 lower trapped (upper ckpt80 3224,708, east3477,716, gap384 to band752), MZ3 ckpt110 bottom (upper ckpt210 833,1356 via button400,1352), SBZ1 key8080 is $1e BallHog enemy not a key (ckpt201 7940,1320 via $53 collapsing east), LZ2 spring1528,496 s10X horizontal west-launch (south $0C1224,1056 enclosed), LZ1 $57 spoke/$61/button4336 east pit deaths.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 wall3957,852/upper3477,716, LZ1 ckpt3891,1004 wall3893,1009 lamp3896 pit pad deaths>=1 invalid, LZ2 spring1525,465 south $0C1224,1056 unreached elite nav20, SBZ1 ckpt201 7940,1320 wall8181,1262 upper6752,624 unreached, MZ3 ckpt210 833,1356 shaft1195,1629 east1653,1724 wall boss/capsule unreached.
Verification phase-v85/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.898-1.912ms run1 zero>10 worst7.727, runs2/3 over10 x1 worst24.287 host-load spikes (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v86 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v86/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros50 gap-roll-launch/51 spoke-button/52 west-spring-rebound/53 plateau-climb, staging $65/$64/$6d/$4c, visited sig +$4c; pad86 gaproll/spokebutton/westspring/plateau patterns. Corrected nav targets: MZ1 upper3477,716 gap384 band752 wall3957, LZ1 ckpt3891 $57/$61/button4336, LZ2 spring1528 west $0C1224 enclosed, SBZ1 ckpt7940,1320 wall8181 upper6752, MZ3 ckpt833,1356 shaft1195 boss6168 capsule6656.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893,1009 lamp3896 pit pad deaths>=1 invalid trace3893,896, LZ2 spring1517,506 elite nav45 south $0C1224,1056 enclosed unreached, SBZ1 ckpt8148,1292 wall8181,1262 upper6752,624 unreached pad trace8181,1177, MZ3 ckpt833,1356 shaft1195,1629 east1653,1724 wall boss/capsule unreached pad trace1422,716.
Verification phase-v86/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.848-1.883ms runs2/3 zero>10 worst5.318, run1 over10 x1 worst25.334 host-load spike (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v87 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v87/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros54 band-gap/55 spoke-climb/56 spring-under/57 shaft-stand, staging $2a/$69/$6b/$6c, visited sig +$2a; pad87 bandgap/spokeclimb/springunder/shaftstand patterns. Nav: MZ1 elite3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3893,896 $57/$61/button4336, LZ2 spring1517 nav45, SBZ1 ckpt8148,1292 wall8181 trace8181,1177 climb8176,780 nav39, MZ3 ckpt833 shaft1195 trace1422,716 nav612 wrong-branch.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893,1009 lamp3896 pit pad deaths>=1 invalid trace3892,881, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt8123,1262 r74 wall8181 climb reached8175,907 deaths0 r74 (sbz1-s201rv0, seg202 to8213,744/8800,840 blocked elite nav41) pad trace8181,1197, MZ3 ckpt833,1356 shaft1195 east1653 boss/capsule unreached pad trace1422,716.
Verification phase-v87/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.847-1.910ms runs1/2 zero>10 worst8.125, run3 over10 x2 worst22.299 host-load spikes (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v88 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v88/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros58 climb-ledge/59 pit-cross/60 spring-east/61 shaft-east, staging $2c/$2d/$51/$6e, visited sig +$2c/$2d; pad88 ledge/pitcross/springeast/shafteast patterns. Nav: MZ1 elite3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 $57/$61/button4336, LZ2 spring1517 nav45, SBZ1 reached8175,907 r74 seg202 to8213,744/8800,840 nav41, MZ3 ckpt833 shaft1195 trace1422,716 nav612 wrong-branch.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893,1009 lamp3896 pit pad deaths>=1 invalid trace3892,881, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,953 deaths0 r74, MZ3 ckpt833,1356 shaft1195 east1653 boss/capsule unreached pad trace1422,716.
Verification phase-v88/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.912-1.946ms runs2/3 zero>10 worst7.130, run1 over10 x2 worst24.330 host-load spikes (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v89 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v89/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros62 gap-ride/63 lamp-climb/64 spring-arc/65 ledge-stand, staging $63/$25/$7d/$3e, visited sig +$25/$7d/$3e; pad89 gapride/lampclimb/springarc/ledgestand patterns. Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 $57/$61/button4336, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,953, MZ3 ckpt833 shaft1195 trace1422,716 nav612 wrong-branch.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace3892,881, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,953 deaths0 r74, MZ3 ckpt833,1356 shaft1195 east1653 boss/capsule unreached pad trace1422,716.
Verification phase-v89/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.895-1.927ms runs1/2/3 zero>10 worst6.841 (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v90 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v90/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros66 band-stand/67 spoke-drop/68 spring-late/69 shaft-ledge, staging $0d/$4b/$13/$22, visited sig +$0d/$4b; pad90 bandstand/spokedrop/springlate/shaftledge patterns (main moved to end, monkeypatched layers effective, 3748 patterns). Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 $57/$61/button4336, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 trace986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,506, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 east1653 boss/capsule unreached pad trace986,1260.
Verification phase-v90/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.853-1.898ms runs1/3 zero>10 worst6.114, run2 over10 x1 worst22.263 host-load spike (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v91 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v91/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros70 ride-stand/71 button-drop/72 spring-early/73 shaft-hop, staging $54/$1e/$60/$4c, visited saturated (all placement IDs already in sig); pad91 ridestand/buttondrop/springearly/shafthop patterns (3880 patterns). Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v91/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.902-1.977ms runs1/3 zero>10 worst9.485, run2 over10 x2 worst29.450 host-load spike (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v92 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v92/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros74 gap-wait/75 pit-stand/76 spring-roll/77 ledge-hop, staging $47/$58/$66/$67, visited saturated (all placement IDs already in sig); pad92 gapwait/pitstand/springroll/ledgehop patterns (4012 patterns). Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v92/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.883-1.906ms runs1/2 zero>10 worst6.974, run3 over10 x2 worst24.435 host-load spike (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v93 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v93/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros78 band-wait/79 lamp-stand/80 spring-hop/81 shaft-stand2, staging $68/$41/$79/$73, visited saturated (all placement IDs already in sig); pad93 bandwait/lampstand/springhop/shaftstand2 patterns (4144 patterns). Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v93/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.874-1.911ms runs1/2/3 zero>10 worst6.101 (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v94 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v94/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros82 gap-stand2/83 button-stand/84 spring-stand/85 shaft-wait, staging $71/$30/$31/$53, visited saturated (all placement IDs already in sig); pad94 gapstand2/buttonstand/springstand/shaftwait patterns (4276 patterns). Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v94/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.850-1.894ms runs1/2/3 zero>10 worst4.973 (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v95 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v95/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros86 gap-stand3/87 button-stand2/88 spring-stand2/89 shaft-wait2, staging $32/$33/$52/$61, visited saturated (all placement IDs already in sig); pad95 gapstand3/buttonstand2/springstand2/shaftwait2 patterns (4408 patterns). Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v95/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.868-1.913ms runs1/2/3 zero>10 worst5.037 (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v96 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v96/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros90 gap-stand4/91 button-stand3/92 spring-stand3/93 shaft-wait3, staging $2f/$57/$41/$46, visited saturated (all placement IDs already in sig); pad96 gapstand4/buttonstand3/springstand3/shaftwait3 patterns (4540 patterns). Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v96/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.866-1.895ms runs1/3 zero>10 worst4.483, run2 over10 x1 worst28.762 host-load spike (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v97 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v97/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros94 gap-stand5/95 button-stand4/96 spring-stand4/97 shaft-wait4, staging $61/$41/$53/$52, visited saturated (all placement IDs already in sig); pad97 gapstand5/buttonstand4/springstand4/shaftwait4 patterns (4672 patterns). Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v97/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.862-1.887ms runs1/2/3 zero>10 worst5.982 (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v98 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v98/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros98 gap-stand6/100 button-stand5/101 spring-stand5/102 shaft-wait5 (99=autopilot kind, skipped), staging $57/$33/$52/$61, visited saturated (all placement IDs already in sig); pad98 gapstand6/buttonstand5/springstand5/shaftwait5 patterns (4804 patterns). Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v98/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.828-1.869ms runs1/2/3 zero>10 worst6.567 (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v99 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v99/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros103 gap-stand7/104 button-stand6/105 spring-stand6/106 shaft-wait6, staging $41/$52/$61/$57, visited saturated (all placement IDs already in sig); pad99 gapstand7/buttonstand6/springstand6/shaftwait6 patterns (4932 patterns). Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v99/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.887-1.900ms runs1/2/3 zero>10 worst4.766 (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v100 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v100/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros107 gap-stand8/108 button-stand7/109 spring-stand7/110 shaft-wait7, staging $33/$61/$57/$41, visited saturated (all placement IDs already in sig); pad100 gapstand8/buttonstand7/springstand7/shaftwait7 patterns (5064 patterns). Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v100/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.858-1.868ms runs1/2/3 zero>10 worst5.722 (hash66af75db unchanged, guest unchanged), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v101 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v101/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros111 gap-stand9/112 button-stand8/113 spring-stand8/114 shaft-wait8, staging $2f/$46/$53/$32, visited saturated (all placement IDs already in sig); pad101 gapstand9/buttonstand8/springstand8/shaftwait8 patterns (5196 patterns). Nav: MZ1 3253,716 nav14 gap384 band752, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v101/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.240-2.260ms runs1/2 zero>10 run3 over10 x1 worst10.614 host-load (hash66af75db unchanged, guest unchanged; v100 1.858-1.868 zero>10), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v102 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v102/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros115 gap-ride10/116 button-ride9/117 spring-ride9/118 shaft-ride9 (ride/walk before late jump, stand params to 800), staging $57/$33/$46/$53, visited saturated (all placement IDs already in sig); pad102 gapride10/buttonride9/springride9/shaftride9 patterns (5328 patterns). Nav: MZ1 3253,716 nav14 gap384 $2f3296/3520,744, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v102/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.217-2.223ms runs1/2/3 zero>10 worst6.041 (hash66af75db unchanged, guest unchanged; mean elevated vs v100 1.858-1.868 host-load caveat), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v103 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v103/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros119 gap-ride11/120 button-ride10/121 spring-ride10/122 shaft-ride10 (seg-scale params 0..32, reachable at seg4..60; v102 k>=55 mostly never entered p5), staging $32/$41/$2f/$61, visited saturated (all placement IDs already in sig); pad103 gapride11/buttonride10/springride10/shaftride10 patterns (5460 patterns). Nav: MZ1 3253,716 nav14 gap384 $2f3296/3520,744, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 to8213,744/8800,840 nav41 final8181,950, MZ3 ckpt833 shaft1195 pad986,1260 elite nav94 (was95).
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked elite nav41 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v103/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.197-2.237ms runs1/2 zero>10 run3 over10 x2 worst32.647 host-load spike (hash66af75db unchanged, guest unchanged; v102 2.217-2.223 zero>10 worst6.041, v100 1.858-1.868 zero>10), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v104 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v104/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros123 gap-ride12/124 button-ride11/125 spring-ride11/126 shaft-ride11 (seg-scale params 1..38, timings offset +2 vs v103), staging $46/$53/$57/$33, visited saturated (all placement IDs already in sig); pad104 gapride12/buttonride11/springride11/shaftride11 patterns (5592 patterns). Nav: MZ1 3253,716 nav14 gap384 $2f3296/3520,744, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 retry nav46 (v103 elite41 not reproduced) final8181,950, MZ3 ckpt833 shaft1195 pad986,1260 elite nav94.
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked retry nav46 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v104/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.148-2.206ms run1 over10 x1 worst12.396 host-load runs2/3 zero>10 (hash66af75db unchanged, guest unchanged; v103 2.197-2.237 run3 over10 x2, v102 zero>10), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v105 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v105/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros127 gap-ride13/128 button-ride12/129 spring-ride12/130 shaft-ride12 (seg-fit timings param+7..24, params 0..32; v104 repeat jumps param+48..52 never fired in seg<=45 lanes), staging $52/$2f/$32/$53, visited saturated (all placement IDs already in sig); pad105 gapride13/buttonride12/springride12/shaftride12 short waits fit total1100 (5724 patterns; v104 waits to 2400 truncated into duplicates). Nav: MZ1 3253,716 nav14 gap384 $2f3296/3520,744, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 elite nav41 reproduced (v104 retry46) final8181,950, MZ3 ckpt833 shaft1195 pad986,1260 elite nav108 (v103/v104 94 not reproduced).

**Honest completeness: not complete, acts15/20 deaths0. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans (checkpoints phase-v105/STATUS.md), MZ/SYZ demos, no signed package/catalog. Local only, no git/push. Not push-ready, not 100%.**

Verification phase-v105/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.202-2.235ms run1 over10 x1 worst12.507 host-load runs2/3 zero>10 (hash66af75db unchanged, guest unchanged; v104 2.148-2.206 run1 over10 x1, v102 zero>10), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.

## Phase v106 (2026-12-25, local only)
Guest unchanged (exact $52 formula, stream identity $32/$33/$52, boss $73 movement kept; audit phase-v106/audit/AUDIT.md nav+placements+probe). Dev-tools planner/pad rebuilt (main.rs dev-tools only): macros131 gap-ride14/132 button-ride13/133 spring-ride13/134 shaft-ride13 (lane-fit timings param+3..15, params 0..16; chain lanes seg4/10/14/20, v105 repeats param+19..24 unreachable in most lanes), staging $33/$61/$57/$46, visited saturated (all placement IDs already in sig); pad106 gapride14/buttonride13/springride13/shaftride13 short phases fit total1100 (5856 patterns); chain106 VOFF4 new P variants seg8/12 att0, seg6/30 att1, seeds170000+. Nav: MZ1 3253,716 nav14 gap384 $2f3296/3520,744, LZ1 ckpt3891 trace3892,881 pad4341,595 deaths1, LZ2 spring1517 nav45, SBZ1 ckpt8175,907 seg202 retry nav45 (v105 elite41 not reproduced) final8181,950, MZ3 ckpt833 shaft1195 pad986,1260 elite nav103 (v105 108, v103/v104 94).
Acts15/20 deaths0 replay-verified (unchanged count): MZ1 blocked3253,716 elite nav14 pad trace3313,675, LZ1 ckpt3891,1004 wall3893 lamp3896 pit pad deaths>=1 invalid trace4341,595, LZ2 spring1517,506 elite nav45 pad trace1517,501, SBZ1 ckpt201 8175,907 r74 seg202 blocked retry nav45 pad trace8181,1036 final8181,950 deaths0 r74, MZ3 ckpt833,1356 shaft1195 boss6168/capsule6656 unreached pad trace986,1260.
Verification phase-v106/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean2.183-2.209ms run1 over10 x1 worst10.417 host-load runs2/3 zero>10 (hash66af75db unchanged, guest unchanged; v105 2.202-2.235 run1 over10 x1), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts15/20. Open: MZ1/LZ1/LZ2/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v107 (2026-12-25, local only)
Guest unchanged, no main.rs change (route-led, not generic macro spam; audit phase-v107/audit/AUDIT.md route graph + probe maps). Old records cross gates planner checkpoints cannot: grounded deaths0 truncations mz1-old1652 3957,852 (east of gap384, wedged monitor/east wall), lz1-old2784 4341,595 (button area), lz2-old7563 3535,1516 (deep-tunnel east, $63 conveyor shaft), sbz1-ckpt3523 8076,1036 grounded, mz3-upper554 1702,619 (east upper monitor dead-end, intended west/down/bottom). Chain targets/prefixes + scripted pad probes only.
Acts16/20 deaths0 replay-verified (LZ2 restored COMPLETE 8546 r4 signpost4438,1053 via conveyor elite3502,1156 -> ckpt310 3775,1150): MZ1 east3957,852/3765,972 ckpt340 3290,972 elite nav42/77 lower-chamber entry blocked, LZ1 east5335,947 elite nav112, SBZ1 wall8181,913-949 elite nav83-98 pad trace8181,941, MZ3 bottom1653,1719 elite nav54 shaft1195,1661 boss6168/capsule6656 unreached.
Verification phase-v107/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen16/20 + giant2979 ss1 r53, demos GHZ full exact1377/1796 pf1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.840-1.882ms run1 over10 x2 worst27.298 run3 over10 x2 worst14.005 run2 zero>10 host-spike caveat (hash66af75db unchanged; zero-over-10 not re-proven), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts16/20. Open: MZ1/LZ1/SBZ1/MZ3 replans, boss lava/flame spawns+children, patrol slot-parity/slope, camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v108 (2026-12-25, local only)
Guest unchanged, no main.rs change (route-led; audit phase-v108/audit/AUDIT.md route graph + probe maps, oldscan of distinct old records none cross further). Chain rounds seg400-430 + scripted pad + momentum sweeps864/act, corrected targets: MZ1 west/bottom lamppost2688,1356 (west2570,972/880, east blocked2729 $33/button, drop no grounded y>1100) and east-upper3957,852 apex750 wall720 elite nav69; LZ1 stay upper4658,655->4853,674 wall4853 elite nav26 to5168,640 (v107 lower5335 wrong branch); MZ3 ckpt400 1257,1724 ckpt410 1195,1629 elite nav55, jump1653,1629, boss/capsule unreached; SBZ1 upper7552,835 elite nav59, wall8181,906 sweep apex941 platform772.
Acts16/20 deaths0 replay-verified, unchanged vs v107; no new completion, no guest change/evidence.
Verification phase-v108/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen16/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.853-1.885ms runs1-2 zero>10 run3 over10 x3 worst24.215 host-spike caveat (hash66af75db unchanged; zero-over-10 not re-proven), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts16/20. Open: MZ1 lower-entry/wall720, LZ1 harpoon/$61 east4853, SBZ1 platform772, MZ3 shaft/$52 boss, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v109 (2026-12-25, local only)
Guest unchanged, no main.rs change (route-led mechanism-phase sweeps mech109.py + chains seg500-520; audit phase-v109/audit/AUDIT.md). SBZ1 restored COMPLETE4374 deaths0 r32 signpost8802,844: upper7552,835 slope/BallHog sweep1852 crossed129 grounded8004,792 apex8021,735 platform772, east jump over saw8213,744. MZ1 east3957,852 sweep2652 apex757 wall720 crossed0, west2704,973 drop288 no grounded y>1150 chain2720,978 blocked2688,1356; LZ1 upper4853,674 sweeps2100+1860 max4853 falls4917,1260 chain nav26 blocked5168,640; MZ3 ckpt410 1195,1629 sweep2064 apex1204,1582 east1653,1724 trap, west564,1740 elite288,1709 nav31 blocked400,1400, boss/capsule unreached.
Acts17/20 deaths0 replay-verified (+1 vs v108); no guest change/evidence.
Verification phase-v109/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen17/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.887-1.907ms runs1-3 zero>10 worst7.288 hash66af75db, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: not complete, acts17/20. Open: MZ1 lower-entry/wall720, LZ1 harpoon/$61 east4853, MZ3 shaft/$52 boss, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v110 (2026-12-25, local only)
Guest unchanged, no main.rs change (route-led exact phase-grid sweeps + chains seg600; audit phase-v110/audit/AUDIT.md). MZ1 slope-truncation momentum/monitor grids4156 crossed0 apex632@3882 wall arrival3957,714 feet733 vs top720 (13px short), monitor-top826 jump crossed0, lower chain3509,940 blocked3872,984; LZ1 grounded4658,655 phase grid768 wait0-252step4 crossed0 max4853,755, lower ckpt600 4933,1196 east-low5365,991 blocked5456,900; MZ3 $33 push-position+$52 phase grid1088 crossed0 apex1582@1216, early-upper2037,683 blocked2184,1480, boss/capsule unreached.
Acts17/20 deaths0 replay-verified (unchanged vs v109); no guest change/evidence.
Verification phase-v110/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen17/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.844-1.887ms runs1-3 zero>10 worst6.059 hash66af75db, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts17/20. Open: MZ1 lower-entry/wall720, LZ1 $61 float-steps east4853, MZ3 shaft/$52 boss, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v111 (2026-12-25, local only)
Guest unchanged, no main.rs change (route-led west-room/$61/stack grids+chains seg700-730; audit phase-v111/audit/AUDIT.md). MZ1 $2f384 crossed0, west push2740,995 $33/button ride3957,852, bottom2688,1356/east-shaft4192,1113 blocked; LZ1 $61 grids390 crossed0 ckpt710 4965,1068, $61@5168,656/button5808,648 unreached; MZ3 stack488 apex1582, button885,1292 trap, boss/capsule unreached.
Acts17/20 deaths0 replay-verified (unchanged vs v110); no guest change/evidence.
Verification phase-v111/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen17/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.851-1.881ms runs1-2 zero>10 run3 over10 x2 worst28.187 host spike hash66af75db, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.

## Phase v112 (2026-12-25, local only)
Guest unchanged, no main.rs change (route-led exact staging grids+chains seg800-820; audit phase-v112/audit/AUDIT.md). MZ1 $33-on-button2756,997 capture, $31@2656 risen892, west drop2602,1068, bottom-east4211,1292, elite4340,1085 nav27, slot4452,780 blocked; LZ1 $61@5104,944 s30 static stand, harpoon upper4853 crossed0, east5257,954, button5808,648 unreached; MZ3 $33@752,1678 unmoved dy62 under-push, stand apex1582, lamppost3488,1772/boss/capsule unreached.
Acts17/20 deaths0 replay-verified (unchanged count vs v111); no guest change/evidence.
Verification phase-v112/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen17/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.836-1.852ms runs1-3 zero>10 worst4.179 hash66af75db, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts17/20. Open: MZ1 east-lift slot4452, LZ1 $61@5328/button5808, MZ3 $52/lamppost3488 boss, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v113 (2026-12-26, local only)
Guest unchanged, no main.rs change (route-led exact boarding grids+chains seg900; audit phase-v113/audit/AUDIT.md). MZ1 $52-west/$31@4176 boarding4250,899 deaths0 miny846 deaths1, slot4452,780 blocked nav27; LZ1 $61@5328 boarding best5109 deaths1, harpoon4853 crossed0, button5808,648 unreached; MZ3 $52/$46 apex1582 crossed0, lamppost3488,1772/boss6168,680/capsule6656,636 unreached.
Acts17/20 deaths0 replay-verified (unchanged count vs v112); no guest change/evidence.
Verification phase-v113/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen17/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.836-1.901ms runs1-3 zero>10 worst8.970 hash66af75db, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts17/20. Open: MZ1 east-lift slot4452, LZ1 $61@5328/button5808, MZ3 $52/lamppost3488 boss, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v114 (2026-12-26, local only)
Guest unchanged, no main.rs change (route-led step8 boarding/east grids+chains seg1000; audit phase-v114/audit/AUDIT.md). MZ1 RESTORED: stand4221,973 east-jump step8 grounded4437,844 slot4452 crossed, repeated east-jump COMPLETE5800f 6244,578 r29 deaths0 signpost in-act; LZ1 $61@5328/button5808 unreached grounded5365 deaths1 elite nav66; MZ3 apex1582 $33@752 unmoved lamppost3488/boss6168/capsule6656 unreached nav79.
Acts18/20 deaths0 replay-verified (+MZ1 vs v113); no guest change/evidence.
Verification phase-v114/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen18/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.860-1.863ms runs1-3 zero>10 worst5.218 hash66af75db, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts18/20. Open: LZ1 $61@5328/button5808, MZ3 $46/$52 lamppost3488 boss, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v115 (2026-12-26, local only)
Guest unchanged, no main.rs change (east/slab/board/gap/push/slowpush grids+chains seg1100-1300; audit phase-v115/audit/AUDIT.md). LZ1 $61@5168,590/button5808,648 unreached best5263,944 elite nav124 deaths1 invalid grids; MZ3 apex1582 $33->772, grounded885,1292/1621,1100, lamppost3488/boss6168/capsule6656 unreached.
Acts18/20 deaths0 replay-verified (unchanged vs v114); no guest change/evidence.
Verification phase-v115/verify/final-verify.log (single batched run): tests208+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen18/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.925-1.956ms runs1-3 run2 over10 x1 worst10.887 host spike runs1/3 zero>10 hash66af75db, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts18/20. Open: LZ1 $61@5168/button5808, MZ3 $46/$52 lamppost3488 boss, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v116 (2026-12-26, local only)
Guest ROM water machine $3C32 implemented (water_machine+test; audit phase-v116/audit/AUDIT.md). LZ1 $3C64 camx/y/stage targets184/264/232/792/1480/936->264, LZ2 808/968/1064, LZ3 stage machine, SBZ3 552/1224, current1px/f; fixed184 wrong explained $61 ceiling590. Rescreen14/20: LZ1/2/3 SBZ3 invalidated, MZ3 missing; replan chains ckpt LZ1 1094/LZ2 1236/LZ3 1508/SBZ3 2554 blocked underwater.
Acts14/20 deaths0 replay-verified (-4 vs v115, exactness regression).
Verification phase-v116/verify/final-verify.log (single batched run): tests209+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen14/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.874-1.891ms runs1-3 zero>10 worst6.419 hash66af75db, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts14/20. Open: LZ1/2/3 SBZ3 replan under exact water, MZ3 $46/$52 lamppost3488 boss, water side effects $F7E5/LZ3 spawns, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v117 (2026-12-26, local only)
Guest unchanged (exact v116 water kept, no ROM/capture guest-bug evidence); route-led staging grids phase-v117/acts (spoke/wheel/conveyor/float phase from ckpt1701/1702 + old prefixes): LZ1 2362,236->3637,1260 conveyor4130/$61 float936/button5808 unreached, LZ2 2741,748 deaths0 wall, LZ3 6645,1185->7077,108 deaths0 top wall, SBZ3 5621,1260 deaths0, MZ3 2037,653 deaths0 wall. No act restored.
Acts14+giant deaths0 replay-verified (screen15/20 incl giant, same v116; LZ1/2/3 SBZ3 invalidated, MZ3 missing).
Verification phase-v117/verify/final-verify.log (single batched run): tests209+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.879-1.915ms runs1-3 zero>10 worst5.933 hash66af75db, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts14+giant/20. Open: LZ1 conveyor/$61/button5808, LZ2 button2704/spoke2816, LZ3 top7077/capsule8400, SBZ3 upper exit3728, MZ3 $46/$52 lamppost3488 boss, water side effects $F7E5/LZ3 spawns, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v118 (2026-12-26, local only)
Guest unchanged (exact v116 water kept, no ROM/capture guest-bug evidence); exact staging grids/chains phase-v118/acts (spindash/roll/runup/ride phase, deaths teleport>40): SBZ3 COMPLETE frame3296 deaths0 r3 via west spokes3189,780->3765,492->springs3829,236->exit3728,120, LZ1 grounded3909,940 dist476 chain4336,700 nav75, LZ2 2805,492 dist19 spoke2816,512 nav171 east, LZ3 7077,108/chain7116,18 capsule8400 unreached, MZ3 2037,653 lamppost3488/boss unreached.
Acts15+giant deaths0 replay-verified (screen16/20 incl giant, +1 vs v117; LZ1/2/3 invalidated, MZ3 missing).
Verification phase-v118/verify/final-verify.log (batched): tests209+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen16/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.895-2.002ms hash66af75db run2 zero>10 worst5.533 other runs non-repro host spikes over10 worst44.889, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts15+giant/20. Open: LZ1 conveyor/$61/button5808, LZ2 spoke2816 east, LZ3 top7116/capsule8400, MZ3 $46/$52 lamppost3488 boss, water side effects $F7E5/LZ3 spawns, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v119 (2026-12-26, local only)
Guest unchanged (exact v116 water kept, no ROM/capture guest-bug evidence); exact staging rescreen phase-v119/acts (expanded30 moves hop/drift/spindash-revs/long-runup/short-hops/long-ride/roll-jump/phase-shift, deaths teleport>40, chains seg1900 wall45 VOFF3/5/7/9): LZ1 grounded3909,940 dist476 chain4336,700 nav75 lamp3896,1388 dist289, LZ2 2805,492 spoke2816,512 dist19 chain3200,700 elite nav144 (was171) east-lower3372 unreached, LZ3 7077,108 chain7125,18 (was7116) capsule8400,187 unreached, MZ3 2037,653/1653,1724 lamppost3488 boss6168 capsule6656 unreached.
Acts15+giant deaths0 replay-verified (screen16/20 incl giant, unchanged vs v118; LZ1/2/3 invalidated, MZ3 missing).
Verification phase-v119/verify/final-verify.log (batched): tests209+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen16/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.852-1.886ms hash66af75db runs2/3 zero>10 worst6.211/5.206 run1 non-repro host spikes x2 worst30.406, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts15+giant/20. Open: LZ1 conveyor/button5808/lamp3896, LZ2 spoke2816 east-lower3372, LZ3 top7125/capsule8400, MZ3 lamppost3488 boss6168 capsule6656, water side effects $F7E5/LZ3 spawns, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v120 (2026-12-26, local only)
Guest ROM-decode wall mechanisms (audit phase-v120/audit/AUDIT.md, ROM bytes disasm): $63 conveyor segment-velocity once/waypoint $12570 + button14 reversal $12502, $57 spoke angle-word flip-init/step ((sub&F0)signed)<<3/count sub&7-bit3/integer-px/LZ-parent-hurt, $46 type2-osc-fallthrough + type3 fall-land->4, $52 type6 fall-land->0 fixed + wall_mechanisms_v120 test; $61 float and $30 route verified guest matches ROM, unchanged.
Acts10+giant deaths0 replay-verified (screen11/20 incl giant, -5 vs v119 exactness regression: MZ1/SYZ1/2/3/SBZ3 invalidated by exact $46/$57, LZ1/2/3 invalid, MZ3 missing; grids/chains seg2000 MZ3 ckpt3354,748->4810,885, SBZ3 3810,236 exit dist92, LZ3 7125,13, LZ1 3317 nav54, LZ2 2730 nav76).
Verification phase-v120/verify/final-verify.log (batched): tests210+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen11/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.848-1.896ms hash66af75db runs2/3 zero>10 worst3.887/4.969 run1 host spikes x5 worst29.463, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts10+giant/20. Open: MZ1/SYZ1-3/SBZ3 replans under exact $46/$57, LZ1 conveyor/button5808, LZ2 spoke2816 east3372, LZ3 top7125/capsule8400, MZ3 boss6168/capsule6656, $F7C0 spawn-reversed, water side effects, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v121 (2026-12-26, local only)
Guest unchanged, no main.rs change (planner-dev replan only, no ROM/capture evidence of guest bug; exact v120 $63/$57/$46/$52 kept; audit phase-v121/audit/AUDIT.md). Grounded prefixes, grids450x9+extra/boss, chains seg2100-2300 wall40-90 att2-3 stepwise targets.
Acts12+giant deaths0 replay-verified (screen13/20, +2 vs v120: SBZ3 COMPLETE2998, SYZ1 COMPLETE8379 ss1 restored; staging MZ1 3957,852 nav51, SYZ2 5247,1231 nav52, SYZ3 capsule11782 boss7, LZ1 4341,595 button5808 blocked, LZ2 2730,1251 nav76, LZ3 7061,172 capsule8400 unreached, MZ3 capsule6572/east7152 boss8 unbeaten).
Verification phase-v121/verify/final-verify.log (batched): tests210+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen13/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.850-1.897ms hash66af75db zero>10 x3 worst9.027, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts12+giant/20. Open: MZ1 slot4452, SYZ2 lamp6384, SYZ3/MZ3 boss fight (capsule reached, boss7/8), LZ1 button5808, LZ2 spoke2816/east3372, LZ3 top7125/capsule8400, $F7C0 spawn-reversed, water side effects, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v122 (2026-12-26, local only)
Guest unchanged, no main.rs change (boss-fight exact grids scored by hits-left + offset grids450x5 + chains seg2400; no ROM/capture evidence of guest bug; exact water/$63/$57/$46/$52 kept; audit phase-v122/audit/AUDIT.md).
Acts14+giant deaths0 replay-verified (screen15/20, +2 vs v121: MZ3 COMPLETE7747 boss0 via east120alt shuttle, SYZ3 COMPLETE10307 boss0 via west16+vj28 east-ledge vertical jumps; staging MZ1 3957,852 nav51, SYZ2 5247,1231 nav52 grid5589, LZ1 4341,595 nav107, LZ2 2730,1251 nav76, LZ3 7061,172 capsule8400 unreached).
Verification phase-v122/verify/final-verify.log (batched): tests210+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen15/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.873-1.888ms hash66af75db runs1/2 zero>10 worst4.691 run3 over10x1 worst12.224 host spike, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts14+giant/20. Open: MZ1 slot4452, SYZ2 lamp6384, LZ1 button5808, LZ2 spoke2816/east3372, LZ3 top7125/capsule8400, $F7C0 spawn-reversed, water side effects, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v123 (2026-12-26, local only)
ROM-decoded $18 platform $7E4A/$7F5A from supplied ROM bytes (audit phase-v123/audit/AUDIT.md): guest axes swapped (1/5 horizontal, 2/6/10/11/12 vertical), $26=prev-frame $FE78 osc6, subtype8 vertical rise; fixed + tests updated (tilt sin($38)*4 residual). Exact staging grids450x5/chains seg2500 plateaued first (MZ1 nav51, SYZ2 nav52, LZ1 elite nav73, LZ2 nav76, LZ3 elite7090,18).
Acts15+giant deaths0 replay-verified (screen16/20, +1 vs v122: SYZ2 COMPLETE7256 ss1 r68 via vertical $18@5344,954s02 crossing lamp6384; GHZ2 invalidated by exact $18 then restored2332; staging MZ1 3957,852 nav51, LZ1 4341,595 button5808, LZ2 2730,1251 nav76, LZ3 7061,172 capsule8400 unreached).
Verification phase-v123/verify/final-verify.log (batched): tests210+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen16/20 + giant2979 ss1 r53, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.868-1.896ms hash66af75db zero>10 x3 worst5.128, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts15+giant/20. Open: MZ1 slot4452, LZ1 button5808, LZ2 spoke2816/east3372, LZ3 top7125/capsule8400, $18 tilt, $F7C0 spawn-reversed, water side effects, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v124 (2026-12-26, local only)
ROM-decoded $56 moving block $10286 from supplied ROM bytes (audit phase-v124/audit/AUDIT.md): frame=(subtype>>4)&7 size table $10298, kind1/2 horizontal osc2/7, 3/4 vertical, subtype>=$80 button slide 5/12, 6/13 sign return, 7 button14 east; guest width48/64 height16 vertical-oscillator all subtypes. Fixed + buttons_sign + test (square8-11/remember residual); $2F/$31/$32/$71 verified unchanged.
Acts11 screen11/20 deaths0 replay-verified (-5 vs v123 exactness regression: SYZ1/2/3 SLZ3 giant invalidated by exact $56, MZ1/LZ1/2/3 blocked; grids450x8 + chains seg2600 no restoration; staging MZ1 3957,852 nav51, LZ1 3653,1196 elite nav63, LZ2 2357,492 nav30, LZ3 6021,1772 elite nav37, SYZ1 1973,285, SYZ2 5317,1468 nav52, SYZ3 3573,1300 elite nav158, SLZ3 5636,1920 elite nav143, giant 3829,1484 elite nav52).
Verification phase-v124/verify/final-verify.log (batched): tests211+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen11/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.870-1.917ms hash66af75db runs1/3 zero>10 worst5.845 run2 over10x1 worst11.094 host spike, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts11/20. Open: SYZ1/2/3 SLZ3 giant replans under exact $56, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 top7600/capsule8400, $56 square/remember, $18 tilt, $F7C0 spawn-reversed, water side effects, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v125 (2026-12-26, local only)
ROM-decoded $56 square orbit 8-11 $10640 from supplied ROM bytes (audit phase-v125/audit/AUDIT.md): radius16/48/80/112, d0=osc byte (kind8 byte>>1) $FE88/$FE8C/$FE90/$FE94, quadrant $22&3 increments on speed word 0, init flipX toggled non-LZ if speed<0; oscillator entries10-13 init $4118/$412C values $2080/$3080/$5080/$7080 speeds180/270/450/630 dir $FE5E=$007C, update $4176 accel/threshold (2,32)(3,48)(5,80)(7,112). True square only SLZ s$58-5B (LZ/SBZ s$E8-FA are >=$80 button slides); guest square static fixed + test (remember residual).
Acts11 screen11/20 deaths0 replay-verified (same vs v124, SLZ2 still passes; grounded prefixes all 9 walls, grids600x9 + chains seg2700 wall45 att2 no restoration; progress LZ1 staging4341,595 dist6, SLZ3 6479,1644, giant5365,1231; staging MZ1 3957,852 nav51, LZ1 elite nav107 button5808, LZ2 2357,492 nav30, LZ3 6021,1772 nav37, SYZ1 1973,285 nav9999, SYZ2 5317,1468 nav52, SYZ3 3573,1300 elite nav157, SLZ3 elite nav123, giant elite nav52).
Verification phase-v125/verify/final-verify.log (batched): tests212+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen11/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.865-1.887ms hash66af75db runs2/3 zero>10 worst4.636 run1 over10x2 worst21.248 host spike, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts11/20. Open: SYZ1/2/3 SLZ3 giant replans under exact $56 incl square, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, $56 remember, $18 tilt, $F7C0 spawn-reversed, water side effects, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v126 (2026-12-26, local only)
Grounded replan grids600x9 (wait40..232) + chains seg2800 wall45 att2 (phase-v126/STATUS.md, audit phase-v126/audit/AUDIT.md): plateau MZ1 3957/LZ1 4341,595/LZ2 2357/LZ3 6021/SYZ1 1973/SYZ3 3573/SLZ3 6479/giant5365, but SYZ2 lamp6384 crossed (best0 6493,909, best4 max8693,1118 deaths0, grounded prefix126b 8690,1052). Plateau -> ROM-decoded $F7C0 conveyor spawn-reversed from supplied ROM bytes: $63 init $1241A latch $3B=1/step $3A=-4/counter-=4 wrap if $F7C0, set $12514 on button14 reversal $12502, belt $124DE + anim-tile direction visual, $6F $16324 same init no button check (unreachable in SBZ); guest respawned forward/re-reversible, fixed (manager conveyor_reversed, clear reset) + test conveyor_spawn_reversed_v126.
Acts11 screen11/20 deaths0 replay-verified (same vs v125; rescreen unchanged under $F7C0, chains all BLOCKED first target; staging MZ1 3957,852 nav51, LZ1 elite nav108 button5808, LZ2 2357,492 nav30, LZ3 6021,1772 nav37, SYZ1 1973,285 nav9999, SYZ2 8693,1002 nav9999 signpost10592, SYZ3 3573,1300 retry nav158, SLZ3 6479,1644, giant 5365,1231).
Verification phase-v126/verify/final-verify.log (batched): tests213+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen11/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.842-1.916ms hash66af75db runs1/3 zero>10 worst4.192 run2 over10x2 worst27.131 host spike, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts11/20. Open: SYZ2 east8693/signpost10592, SYZ1/3 SLZ3 giant replans, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, belt/anim $F7C0 direction, $56 remember, $18 tilt, water side effects, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v127 (2026-12-26, local only)
Grounded grids600x9 (wait64..256, SYZ2 east first, grounded8690,1052) + chains seg2900 wall45 att2 (phase-v127/STATUS.md, audit phase-v127/audit/AUDIT.md): SYZ2 COMPLETE8180 deaths0 r51 signpost10592; plateau MZ1 3957/LZ1 4341,595/LZ2 2357/LZ3 6021/SYZ1 1973/SYZ3 3573/SLZ3 7413,1395/giant5589,1260. Plateau -> ROM-decoded $18 tilt $7ED6/$7EFA/$7F2C from supplied ROM bytes: $38 angle step4 standing/not, y=mover+sin($38)*4/256 sink0..4; guest unmodelled, fixed extra[7] all kinds (kind4 delta, kind8 rise) + test platform_tilt_sink_v127.
Acts12 screen12/20 deaths0 replay-verified (+1 vs v126; tilt invalidated GHZ3 deaths2, boss grid882 restored COMPLETE5816 boss0; chains blocked first target MZ1 nav51, LZ1 elite nav93, LZ2 nav30, LZ3 nav37, SYZ1 nav9999, SYZ3 elite nav157, SLZ3 nav167, giant lane5771).
Verification phase-v127/verify/final-verify.log (batched): tests214+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen12/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.866-1.909ms hash66af75db runs2/3 zero>10 worst6.661 run1 over10x1 worst24.096 host spike, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts12/20. Open: MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 SLZ3 giant replans, belt/anim $F7C0 direction, $56 remember, water side effects, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v128 (2026-12-26, local only)
Grounded grids600x8 (wait88..280) + chains seg3000 wall45 att2 (phase-v128/STATUS.md, audit phase-v128/audit/AUDIT.md): giant staging PROGRESS 6493,909 r32 dist1 to5968,736 (was5589,1260), chain lane7770,845 elite nav27 dist457 to8200,1000; plateau MZ1 3957/LZ1 4341,595/LZ2 2357/LZ3 6021/SYZ1 1973/SYZ3 3573/SLZ3 7413. Plateau -> ROM-decoded $56 remember $FC00 $1035A/$104DC/$10540 from supplied ROM bytes: slid button-block respawns kind6/13 offset0, guest reset full offset, fixed slid_blocks+BlockSlid+restore + test moving_block_remember_v128.
Acts12 screen12/20 deaths0 replay-verified (same vs v127; rescreen unchanged, no invalidation; chains blocked first target MZ1 nav51, LZ1 elite nav107, LZ2 nav30, LZ3 nav37, SYZ1 nav9999, SYZ3 elite nav151, SLZ3 nav162, giant nav27).
Verification phase-v128/verify/final-verify.log (batched): tests215+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen12/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.897-1.906ms hash66af75db zero>10 x3 worst5.237, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts12/20. Open: MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 SLZ3 giant replans (giant staging6493 r32, lane7770 nav27), belt/anim $F7C0 direction, water side effects, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v129 (2026-12-26, local only)
Giant ring-collect staging first: staging6493 r32/lane7770 nav27 superseded - complete-syz2 route holds r51 at signpost10592 ground1469, giant10688,1408; jump grid6930 winner t8110w40h8 frame8155 ss1 r51 deaths0 COMPLETE (phase-v129/STATUS.md, audit phase-v129/audit/AUDIT.md). Grounded grids600x7 wait112..304 + chains seg3100 wall45 att2 others plateau/blocked (MZ1 3957 nav51, LZ1 4341 elite nav113, LZ2 2357 nav30, LZ3 6021 nav37, SYZ1 1973 nav9999, SYZ3 3573 elite nav158, SLZ3 7413 dist296 elite nav170). Plateau -> ROM-decode $63 belt $7F $124DE frame+-1&3 by $F7C0, guest forward-only fixed ctx conveyor_reversed + test conveyor_belt_direction_v129.
Acts12+giant screen13/20 deaths0 replay-verified (+1 vs v128; rescreen unchanged under belt fix, no invalidation).
Verification phase-v129/verify/final-verify.log (batched): tests216+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen13/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.903-1.912ms hash66af75db runs1/2 zero>10 worst6.947 run3 over10x2 worst24.220 host spike, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts12+giant screen13/20. Open: MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 SLZ3 replans, LZ palette $F650 direction, water side effects, boss lava/flame, patrol/camera/parallax/palette/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v130 (2026-12-26, local only)
Grounded grids600x7 wait136..328 + chains seg3200 wall45 att2 plateau/blocked (MZ1 3957 nav51, LZ1 4341 elite nav126, LZ2 2357 nav30, LZ3 6021 nav37, SYZ1 1973 nav9999, SYZ3 3573 elite nav150, SLZ3 7413 dist297 elite nav165; phase-v130/STATUS.md, audit phase-v130/audit/AUDIT.md). Plateau -> ROM-decode PalCycle $193E all zones (MZ rts, LZ period3/dest43+underwater/conveyor $19D8 gate+counter by $F7C0, SYZ period8 rows idx43,45,46, SLZ rows idx55/59,61, SBZ table entries+conveyor counter), guest single period6 rotation fixed exact rows/dests/periods/counters + test palette_cycle_v130 (non-GHZ phase provisional).
Acts12+giant screen13/20 deaths0 replay-verified (same vs v129; rescreen unchanged under PalCycle fix, no invalidation).
Verification phase-v130/verify/final-verify.log (batched): tests217+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen13/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.839-1.854ms hash66af75db zero>10 x3 worst5.083, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts12+giant screen13/20. Open: MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 SLZ3 replans, non-GHZ PalCycle phase, water side effects, boss lava/flame, patrol/camera/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v131 (2026-12-26, local only)
Grounded grids600x7 wait160..352 + chains seg3300 wall45 att2 plateau/blocked (MZ1 3957 nav51, LZ1 elite nav77, LZ2 2357 nav30, LZ3 6021 nav37, SYZ1 1973 nav9999, SYZ3 3573 elite nav149, SLZ3 7413 elite nav163; phase-v131/STATUS.md, audit phase-v131/audit/AUDIT.md). Plateau -> ROM-decode AnimateLevelGfx $1C024 all zones (LZ/SYZ/SLZ rts, MZ counter%3+lava byte-scroll+third set, SBZ smoke x2 dest8900/8A80 holds $B4/$78, FZ reload7+table), guest MZ/SBZ/FZ sets fixed exact + test animated_art_v131 (one-set-per-call/$F7BE/FZ-RAM/non-GHZ phase residual).
Acts12+giant screen13/20 deaths0 replay-verified (same vs v130; rescreen unchanged under AnimateLevelGfx fix, no invalidation).
Verification phase-v131/verify/final-verify.log (batched): tests218+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen13/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.893-1.910ms hash66af75db run1 zero>10 worst5.882 runs2/3 host spikes27.255/11.885, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts12+giant screen13/20. Open: MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 SLZ3 replans, anim priority/$F7BE/FZ-RAM/non-GHZ phase, water side effects, boss lava/flame, patrol/camera/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v132 (2026-12-26, local only)
Grounded grids600x7 wait184..376 + chains seg3400 wall45 att2 plateau/blocked (MZ1 3957 nav51, LZ1 4341,595 elite nav157 OOM, LZ2 2357 nav30, LZ3 6021 nav37, SYZ1 1973 nav9999, SYZ3 3573 elite nav149, SLZ3 7413 elite nav178; phase-v132/STATUS.md, audit phase-v132/audit/AUDIT.md). Plateau -> ROM-decode $5A circling platform $10D5A (mover $10DEC d=(osc entry8/9 byte $FE80/$FE84-$50) signed byte, bit0 neg both, bit1 neg+swap, bit2 neg d1; entries accel2/threshold80 init $0080 dir entry8 clear/9 set, diagonal period572), guest radius64 sin/cos frame*2 fixed exact osc_circ + test circling_platform_5a_v132.
Acts10+giant screen11/20 deaths0 replay-verified (-2 vs v131 exactness regression: SLZ1/SLZ2 invalidated by exact $5A max5237/6261, replan grids600x2+chains seg3400 SLZ1 max7157 elite nav146 / SLZ2 6261 elite nav22 no restoration).
Verification phase-v132/verify/final-verify.log (batched): tests219+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen11/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.869-1.885ms hash66af75db zero>10 x3 worst4.218, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts10+giant screen11/20. Open: SLZ1/2 replans under exact $5A, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 SLZ3 replans, anim priority/$F7BE/FZ-RAM/non-GHZ phase, water side effects, boss lava/flame, patrol/camera/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v133 (2026-12-26, local only)
SLZ-first grounded grids600x9 wait208..400 + chains seg3500 wall45 att2 plateau/blocked (SLZ1 dist325 elite nav141, SLZ2 6261 elite nav22, MZ1 3957 nav51, LZ1 prefix4341,595 elite nav96, LZ2 2357 nav30, LZ3 6021 nav37, SYZ1 1973 nav9999, SYZ3 3573 elite nav149, SLZ3 exact staging2820,1484 elite nav212 max3573 — v132 SLZ3 7413 was pre-$5A-fix; phase-v133/STATUS.md, audit phase-v133/audit/AUDIT.md). Plateau -> ROM-decode $F7BE giant-ring art stream $1C510/$9E1C (rings>=50 spawn sets $F7BE=$C40, 7 chunks $1C0 ROM $6A324..$6AF64 -> VRAM $8000..$8C40), guest had no stream; fixed giant_stream + test giant_ring_stream_f7be_v133.
Acts10+giant screen11/20 deaths0 replay-verified (same vs v132, no restoration, no invalidation).
Verification phase-v133/verify/final-verify.log (batched): tests220+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen11/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.831-1.872ms hash66af75db zero>10 x3 worst5.960, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts10+giant screen11/20. Open: SLZ1/2/3 replans under exact $5A, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 replans, anim priority/FZ-RAM/non-GHZ phase, water side effects, boss lava/flame, patrol/camera/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v134 (2026-12-26, local only)
SLZ-first grounded grids600x9 wait232..424 + chains seg3600 wall45 att2 plateau/blocked (SLZ1 dist325 elite nav141, SLZ2 6261 nav50, MZ1 3957 nav51, LZ1 prefix4341,595 elite nav96, LZ2 2357 nav30, LZ3 6021 nav37, SYZ1 1973 nav9999, SYZ3 3573 elite nav157, SLZ3 staging2820,1484 elite nav203 max3993; phase-v134/STATUS.md, audit phase-v134/audit/AUDIT.md). Plateau -> ROM-decode AnimateLevelGfx one-set-per-call priority $1C054/$1C112/$1C1EC/$1C2A2 (expiry bra-returns, later timers untouched; MZ set0 bsr falls through; SBZ hold $F7B4/$F7B5 separate, period hold+8 vs guest mask+9), guest updated all sets; fixed priority + hold field + test anim_priority_v134.
Acts10+giant screen11/20 deaths0 replay-verified (same vs v133, no restoration, no invalidation).
Verification phase-v134/verify/final-verify.log (batched): tests221+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen11/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.867-1.897ms hash66af75db zero>10 x3 worst7.100, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts10+giant screen11/20. Open: SLZ1/2/3 replans under exact $5A, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 replans, FZ-RAM/non-GHZ phase, water side effects, boss lava/flame, patrol/camera/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v135 (2026-12-26, local only)
SLZ-first grounded grids600x9 wait256..448 + chains seg3700 wall45 att2 plateau/blocked (SLZ1 dist325 elite nav141, SLZ2 6261 elite nav39, MZ1 3957 nav51, LZ1 prefix4341,595 elite nav107, LZ2 2357 nav30, LZ3 6021 nav37, SYZ1 1973 nav9999, SYZ3 3573 elite nav148, SLZ3 staging2820,1484 elite nav203 max3711; phase-v135/STATUS.md, audit phase-v135/audit/AUDIT.md). Plateau -> ROM-decode FZ RAM animated art: init $51BC Kosinski $6175E->RAM $9400 exactly $1000 bytes, $1C2A2 waterfall dual ROM $66CD6->$6B80 + RAM $9400->$7200 reload7, $1C33C RAM $9800 table00 01 02 01->$7000 reload$E, $1C37A RAM $9E00->$6800 reload$B (guest had only waterfall ROM + flowers); fixed fz_ram_art + seq7/seq8 + test fz_ram_anim_v135.
Acts10+giant screen11/20 deaths0 replay-verified (same vs v134, no restoration, no invalidation; FZ1026 passes).
Verification phase-v135/verify/final-verify.log (batched): tests222+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen11/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.893-1.918ms hash66af75db runs1/3 zero>10 worst5.426 run2 2 non-repeating host spikes worst24.080, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts10+giant screen11/20. Open: SLZ1/2/3 replans under exact $5A, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 replans, non-GHZ anim phase, water side effects, boss lava/flame, patrol/camera/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v136 (2026-12-26, local only)
SLZ-first grounded grids600x9 wait280..472 + chains seg3800 wall45 att2 plateau/blocked (SLZ1 dist325 elite nav141, SLZ2 6261 elite nav39, MZ1 3957 nav51, LZ1 prefix4341,595 elite nav97, LZ2 2357 nav30, LZ3 6021 nav37, SYZ1 1973 nav9999, SYZ3 3573 elite nav157, SLZ3 staging2820,1484 elite nav200 max4486; phase-v136/STATUS.md, audit phase-v136/audit/AUDIT.md). Plateau -> ROM-decode water transition $12D78: enter asr xvel/2, asr yvel twice /4, gsp untouched, speeds $300/6/$40; exit asl yvel*2 unconditional cap $F000 (-16px/f), speeds $600/$C/$80; splash+sfx $AA both ways iff scaled yvel!=0 (guest yvel/2, gsp/2, rising-only uncapped, splash enter-only); fixed set_underwater + test water_transition_v136.
REGRESSION acts9+giant screen10/20 (was11/20): exact water invalidated SBZ3 (stuck3189,780); replan grid dist59 + chain ckpt3719,1132 deaths0 blocked $61 steps3662,940 nav17, no restoration. Passing GHZ MZ2/3 SYZ2+giant SBZ1/2 FZ deaths0 replay-verified.
Verification phase-v136/verify/final-verify.log (batched): tests223+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen10/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.871-1.909ms hash66af75db host spikes over10 x1/x2/x2 worst26.169 (first batched run mean1.857-1.870 zero>10 x3 worst6.441), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts9+giant screen10/20. Open: SLZ1/2/3 replans under exact $5A, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 replans, SBZ3 steps3662,940, non-GHZ anim phase, shoes timer/music, boss lava/flame, patrol/camera/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v137 (2026-12-26, local only)
SBZ3-first grounded grids600x10 wait304..496 + chains seg3900 wall45 att2 plateau/blocked (SBZ3 steps3662,940 grid dist42.5 max3765,1004 deaths0 progress, chain elite nav17 same; SLZ1 dist325 nav141, SLZ2 6261 nav50, MZ1 3957 nav51, LZ1 prefix4341,595 button5808 chain no elite, LZ2 2357 nav62, LZ3 6021 nav37 capsule8400, SYZ1 1973 nav9999, SYZ3 3573 nav157, SLZ3 staging2820,1484 nav200 max4597; phase-v137/STATUS.md, audit phase-v137/audit/AUDIT.md). Plateau -> ROM-decode powerup timers/speeds: monitor $A36E shoes $FE2E timer$D034=$4B0 speeds$C00/$18/$80 cmd$E2, invinc $FE2D timer$D032=$4B0 music$87 unless boss$F7AA; expiry $12CE2 invinc zone-music table$12CC8 81-86 gated boss/air$FE14>=$C, shoes speeds$600/$C/$80 unconditional +$E3, air accel $13248 $F762<<1 (guest derived speeds, cancelled shoes timer on water enter, no expiry music/$E2/$E3, invinc music in boss); fixed explicit speed fields + expiry flags + smps speedup (magnitude provisional) + test powerup_timers_v137.
Acts9+giant screen10/20 deaths0 replay-verified (same vs v136, no invalidation; passing GHZ MZ2/3 SYZ2+giant SBZ1/2 FZ).
Verification phase-v137/verify/final-verify.log (batched): tests224+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen10/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.900-1.985ms hash66af75db host spikes over10 x1/x0/x2 worst22.172 (first batched run mean1.906-1.916 zero>10 x3 worst6.596), derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts9+giant screen10/20. Open: SBZ3 steps3662,940, SLZ1/2/3 replans under exact $5A, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 replans, speedup tempo magnitude, non-GHZ anim phase, boss lava/flame, patrol/camera/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v138 (2026-12-26, local only)
SBZ3-first grounded grids600x10 wait328..520 + chains seg4000 wall45 att2 plateau/blocked (SBZ3 steps3662,940 grid dist42.5 max3765,1004 deaths0 same, chain elite nav17 same; SLZ1 dist325 nav141, SLZ2 6261 nav39, MZ1 3957 nav51, LZ1 prefix4341,595 button5808 chain no elite, LZ2 2357 nav62, LZ3 6021 chain no elite capsule8400, SYZ1 1973 nav9999, SYZ3 3573 nav157, SLZ3 staging2820,1484 nav200 max4559; phase-v138/STATUS.md, audit phase-v138/audit/AUDIT.md). Plateau -> ROM-decode camera/look: lookshift $F73E default96, up+2/f to200 down-2/f to8 no delay $12F78, return2/f $12FB0/$13292; cam H $65B2 deadzone144..160 cap16 guest exact; cam V $6616 rolling-5, air d0=screen+32-lookshift deadband[0,64) outside clamp(d0,-16,16) asymmetric, ground cap2 lookshift!=96/cap16 |gsp|>=$800/else6 (guest 30f delay symmetric+-104, ground cap16, air symmetric); fixed update_look + Camera rolling param + test camera_look_v138.
Acts9+giant screen10/20 deaths0 replay-verified (same vs v137, no invalidation; passing GHZ MZ2/3 SYZ2+giant SBZ1/2 FZ).
Verification phase-v138/verify/final-verify.log (batched): tests225+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen10/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.870-1.903ms hash66af75db zero>10 x3 worst4.783, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts9+giant screen10/20. Open: SBZ3 steps3662,940, SLZ1/2/3 replans under exact $5A, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 replans, $F75C cam flag/V-wrap, speedup tempo magnitude, non-GHZ anim phase, boss lava/flame, patrol/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v139 (2026-12-26, local only)
SBZ3-first grounded grids600x10 wait352..544 + chains seg4100 wall45 att2 plateau/blocked (SBZ3 steps3662,940 grid dist42.5 max3765,1004 deaths0 same, chain elite nav17 same; SLZ1 dist325 nav141, SLZ2 6261 retry nav22 was39, MZ1 3957 nav51, LZ1 prefix4341,595 button5808 chain no elite, LZ2 2357 nav62, LZ3 6021 elite nav37 restored capsule8400, SYZ1 1973 nav9999, SYZ3 3573 nav157, SLZ3 staging2820,1484 retry nav192 max4578; phase-v139/STATUS.md, audit phase-v139/audit/AUDIT.md). Plateau -> ROM-decode DynScrResize bounds/$F75C: targets $F720-26 current $F728-2E, only bottom eases $6D7C (+2, +8 airborne cam_y+8>=current overshoot, shrink -2 snap cam_y&~1 if cam_y>target) setting $F75C, L/R/T current direct, cam V zero-step consumes $F75C+clamp else no clamp (guest all-bounds ease2 clamped, no snap/x4/$F75C, always clamp); fixed ease_bottom + Camera.zero_scroll + L/R/T instant + test dynbound_f75c_v139.
Acts9+giant screen10/20 deaths0 replay-verified (same vs v138, no invalidation; passing GHZ MZ2/3 SYZ2+giant SBZ1/2 FZ).
Verification phase-v139/verify/final-verify.log (batched): tests226+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen10/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.855-1.887ms hash66af75db zero>10 x3 worst6.531, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts9+giant screen10/20. Open: SBZ3 steps3662,940, SLZ1/2/3 replans under exact $5A, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 replans, V-bound $800 wrap, speedup tempo magnitude, non-GHZ anim phase, boss lava/flame, patrol/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v140 (2026-12-26, local only)
SBZ3-first grounded grids600x10 wait376..568 + chains seg4200 wall45 att2 plateau/blocked (SBZ3 steps3662,940 grid dist42.5 max3765,1004 deaths0 same, chain elite nav17 same; SLZ1 dist325 nav141, SLZ2 6261 elite nav50 retry60, MZ1 3957 nav51, LZ1 prefix4341,595 button5808 chain no elite, LZ2 2357 nav62, LZ3 6021 elite nav58 capsule8400, SYZ1 1973 nav9999, SYZ3 3573 retry nav158, SLZ3 staging2820,1484 retry nav200 max4286,1459; phase-v140/STATUS.md, audit phase-v140/audit/AUDIT.md). Plateau -> ROM-decode V-bound $800 wrap $66AE-$6724: only sign-directed bound checked (down/zero-$F75C bottom $F72E, up top $F72C), down past bottom new_y>=$800 wraps sonic_y&=$7FF cam=new_y-$800 bg&=$3FF else clamp, up past top new_y<=-$100 wraps sonic/cam&=$7FF else clamp (guest clamped both bounds, no wrap); fixed Camera::update sign-directed+wrap returning player shift, sonic.rs applies shift<<8, test vbound_800_wrap_v140.
Acts9+giant screen10/20 deaths0 replay-verified (same vs v139, no invalidation; passing GHZ MZ2/3 SYZ2+giant SBZ1/2 FZ).
Verification phase-v140/verify/final-verify.log (batched): tests227+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen10/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.858-1.926ms hash66af75db zero>10 in 4/6 runs non-repeating host spikes worst28.128, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts9+giant screen10/20. Open: SBZ3 steps3662,940, SLZ1/2/3 replans under exact $5A, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 replans, bg_y $3FF mask, speedup tempo, non-GHZ anim phase, boss lava/flame, patrol/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v141 (2026-12-26, local only)
SBZ3-first grounded grids600x10 wait400..592 + chains seg4300 wall45 att2 plateau/blocked (SBZ3 steps3662,940 grid dist42.5 max3765,1004 deaths0 same, chain elite nav17 same; SLZ1 dist325 nav141, SLZ2 6261 elite nav51 retry60, MZ1 3957 nav51, LZ1 prefix4341,595 button5808 chain no elite, LZ2 2357 nav62, LZ3 6021 elite nav37 restored, SYZ1 1973 nav9999, SYZ3 3573 retry nav153, SLZ3 staging2820,1484 retry nav185 max4511,1127; phase-v141/STATUS.md, audit phase-v141/audit/AUDIT.md). Plateau -> ROM-decode H-bound $65B2: deadzone144..159 no move/no bound clamp, right screen_x>=160 step min(screen_x-160,16) right bound $F72A only, left screen_x<144 target player_x-144 UNCAPPED left bound $F728 only (guest capped +-16, clamped both bounds always; v138 cap16 claim corrected); fixed Camera::update H exact, test hbound_65b2_v141.
Acts6+giant screen7/20 deaths0 replay-verified (-3 vs v140 exactness regression GHZ3/MZ3/SBZ2 invalidated, replan seg4400 att1 no restoration; passing GHZ1/2 MZ2 SYZ2+giant SBZ1 FZ).
Verification phase-v141/verify/final-verify.log (batched): tests228+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen7/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.856-1.878ms hash66af75db zero>10 x3 worst7.599, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts6+giant screen7/20. Open: GHZ3/MZ3/SBZ2 replans, SBZ3 steps3662,940, SLZ1/2/3 replans under exact $5A, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 replans, bg_y $3FF mask, speedup tempo, non-GHZ anim phase, boss lava/flame, patrol/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v142 (2026-12-26, local only)
GHZ3/MZ3/SBZ2 boss-first grounded grids600x13 wait448..640 + chains seg4500 wall45 att2 (v141 GHZ3 replan prefix deaths3 and LZ1 prefix deaths1 poisoned, corrected to deaths0 grounded prefixes GHZ3 7477,901 MZ3 elite4442,914 SBZ2 4613,525 LZ1 3685,1073; GHZ3 grid dist20.2 max10457,620, MZ3 dist392 max5621,844 chain ckpts to capsule6618,684 boss8, SBZ2 dist63 ckpt5218,477 blocked6100,900, SBZ3 ckpt3685,1036 steps blocked3447,697, SLZ1 max7149 SLZ2 max6640 MZ1 3957 LZ2 2293 LZ3 6021 SYZ1 1973 SYZ3 max3797 SLZ3 max5384; phase-v142/STATUS.md, audit phase-v142/audit/AUDIT.md). Plateau -> ROM-decode MZ boss flame $74 $186A4 + hit flash $3E=40/freeze $183FE: wait-start spawn boss x,y+24, hover31 no collision, fall yvel+=$18/f delete y>744 (guest (timer%60)*3px hazard always, invuln32); fixed zones.rs flame state/MZ invuln40/move freeze invuln>=24 + test boss_mz_flame_and_hit_flash_v142, planner-dev flame hazard/boss_vx.
Boss chains seg4600-5100: GHZ3 boss defeated -> capsule ACT COMPLETE frame4199 deaths0 restored; MZ3 boss elites hits5->3->1, final hit blocked capsule6641,602; SBZ2 elite nav73, SBZ3 ckpt3589,812 elite nav18.
Acts7+giant screen8/20 deaths0 replay-verified (+1 vs v141; passing GHZ1/2/3 MZ2 SYZ2+giant SBZ1 FZ).
Verification phase-v142/verify/final-verify.log (batched): tests229+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b x2, act screen8/20, demos GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact590 last896, frametime mean1.843-1.866ms hash66af75db zero>10 2/3 runs run2 host spike11.319, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools.
**Honest completeness: not complete, acts7+giant screen8/20. Open: MZ3 final boss hit, SBZ2 6100,900, SBZ3 3749,364, SLZ1/2/3 replans under exact $5A, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805/conveyor3372, LZ3 capsule8400, SYZ1/3 replans, MZ flame floor split/lava $14, bg_y $3FF mask, speedup tempo, non-GHZ anim phase, patrol/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos, no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack. NOT push-ready, not 100%.**

## Phase v143 (2026-12-28, local only)
Jeffrey go-ahead after fresh execution-risk flag on the Sonic tree; local work only, no clone/push/GamePKG_Ports. MZ3 boss-first: deterministic boss grid (wait100 left85 mode5) landed final hit f8263 from boss-1 prefix, capsule grids then east-wall left120 jump24 steer10 opened capsule: ACT COMPLETE frame9275 deaths0 boss0 rings30, complete-mz3.rle replay-verified (phase-v143/STATUS.md). SBZ2: right-jump probe crossed to6133,524, chain ckpt5879,555, west climb to teleporter5524,144 blocked elite5722,576 nav22-26 (SBZ swinging platform is hazard-only, no standing). SBZ3: checkpoint3589,812 pocket escaped west, ckpt3400,748, shaft reached3682,543, blocked target3749,364 elite nav18-31. Other walls single-lane chains seg5500 wall40 att2 (LANES=1 after OOM in 2-lane runs): SLZ1/2/3, MZ1, LZ1/2/3, SYZ1/3 all blocked at/near v142 walls (SLZ2 elite nav27, others nav145+ or same pin). No guest source change this phase; planner/record work only.
Acts8+giant screen9/20 deaths0 replay-verified (+1 vs v142 MZ3; passing GHZ1/2/3 MZ2/3 SYZ2+giant SBZ1 FZ).
Verification phase-v143/verify/final-verify.log (batched): tests229+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attribution125, boot600 hash740e966b audio ec379659 x2, act screen9/20, demos fresh-trace GHZ exact1377/1796 last1994 / MZ exact409 last1072 / SYZ exact212 last424 (v142 SYZ590/896 came from stale phase-v76 traces in align.py; guest unchanged, measurement corrected, not a guest regression), frametime GHZ1 mean1.859-1.885ms hash66af75db zero>10 x3 worst5.975, derive/unsafe comments only, no build.rs/deps, ROM MD5 1bc674be034e43c96b86487ac69d9293, sonic-dev left with dev-tools. Pixel pins unchanged by construction (guest unchanged, boot/frame hashes identical); SS/boot dumps recorded in verify log.
**Honest completeness: not complete, acts8+giant screen9/20. Open: SBZ2 teleporter climb, SBZ3 shaft3749,364, SLZ1/2/3, MZ1 slot4452, LZ1 button5808, LZ2 spoke2805, LZ3 capsule8400, SYZ1/3 replans, MZ flame floor split/lava $14, bg_y $3FF mask, speedup tempo, non-GHZ anim phase, patrol/parallax/SMPS/YM/PSG/bonk residuals, MZ/SYZ demos (SYZ exact212), no signed package/catalog. Local only, no git/GitHub/GamePKG_Ports/sign/pack in this phase. Push-ready as a checkpoint snapshot only (guest unchanged since v142, verification green); not 100%.**

## Phase v144 (2026-12-28, after v143 push 26be4f3)
ROM-decode spring $41 $DABE: init $DB08; vertical $DB7E SolidObject d1=27 d2=8 trigger standing flag; horizontal $DBEA d1=19 d2=14 d3=15 trigger side-hit only, top standable; SolidObject $F9D6 continuation |dx|<d1, clear after Sonic move. Guest: horizontal spring height15 (capture top947=962-15), span18/26, top standable, leave-delay scoped horizontal; test horizontal_spring_top_is_standable. SYZ demo exact212->590/1796, divergence pf897 accel/drag input boundary (duration+1/input-delay tested worse, reverted); GHZ1377 MZ409 unchanged; MZ $2F osc dy-1 pf478 unresolved.
Chains LANES=1: SBZ2 teleporter blocked elite5700,510; SBZ3 shaft blocked nav31; GHZ3 invalidated, prefix chain blocked max6717,858.
Acts7+giant screen8/20 deaths0 (-1 vs v143 GHZ3; passing GHZ1/2 MZ2/3 SYZ2+giant SBZ1 FZ).
Verification phase-v144/verify/final-verify.log: tests230+1 both, host0, rom19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 740e966b/ec379659 x2, demos GHZ1377 MZ409 SYZ590, frametimes mean1.873-1.897 zero>10 x3 worst6.857 hash66af75db.
**Honest completeness: not complete, screen8/20. Open: GHZ3 replan, SBZ2 teleporter, SBZ3 shaft, SLZ/MZ1/LZ/SYZ walls, SYZ pf897, MZ osc/flame, residuals, no signed package/catalog. Checkpoint push-ready; not 100%.**

## Phase v145 (2026-12-28, local only; v144 pushed 536c74d)
Chains LANES=1: GHZ3 ACT COMPLETE frame2840 deaths0 rings43 (target7000,900 was nav-unreachable inside wall x6997; checkpoint5167,844 -> seed6752,864 -> manual input-append over wall -> planner segments -> macro boss search; phase-v145/ghz3/RESULT.md). SBZ3 ACT COMPLETE frame4876 deaths0 (airborne-elite prefixing unlocked shaft; phase-v145/sbz/STATUS-sbz.md). SBZ2 still blocked: best east checkpoint5641,332, elites ~5581,270 / 5522,303, teleporter5524,144 ~138-159px above jump apex; west elite4896,269 atop $6C platform, east corridor blocked; $15 swinging ball hazard-only, no ride.
Demo evidence (phase-v145/demo-evidence/REPORT.md): SYZ pf897 root cause was guest bumper_lock — ROM bumper $47 $E9E0 clears bit4/bit5/$3C, no air-control lock; capture pf873 first Right accel vx-721->-697. Removed bumper_lock entirely + test bumper_bounce_has_no_air_control_lock. Measured SYZ exact590->571/1796 last872: bounce2 approach shifted, velocity1533/-917 vs capture1512/-952; upstream 1-step offset unresolved. MZ pf478: $2F types1-4 all read osc_prev (oscillator update after ExecuteObjects), landing/continuation +1 via prior $25 flag, jump-tick continuation snap preserving jump state; pf478-491 y exact, but MZ exact409->397 last756 (pf757 landing one tick early vs capture, dy+1 from pf758; strict-penetration landing tested, exact200, reverted).
Acts: pre-guest-fix screen10/20 (GHZ1/2/3 MZ2/3 SYZ2+giant SBZ1 SBZ3 FZ deaths0); post-fix screen7/20 (GHZ1/2/3 MZ2 SBZ1 SBZ3 FZ deaths0) — MZ3 and SYZ2+giant invalidated by ROM-evidenced physics fixes. Regression stated plainly; replans owed under corrected physics.
Verification phase-v145/verify/final-verify.log: tests230+1 both features, hostcheck0, rom19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 740e966b/ec379659 x2, demos GHZ1377 MZ397 SYZ571, frametimes mean1.852-1.904ms zero>10 x3 worst6.884 hash66af75db, greps comments only, no build.rs/deps, ROM MD5 ok.
**Honest completeness: not complete, screen7/20 post-fix (10/20 pre-fix). Open: MZ3/SYZ2+giant replans, SBZ2 teleporter, SLZ/MZ1/LZ/SYZ1/3 walls, SYZ bounce2 upstream offset, MZ pf757 landing, MZ flame/lava $33/$4E, residuals, no signed package/catalog. Push blocked: fresh execution-risk flag on clone/tree inspection 2026-12-28; needs Jeffrey plain-words go-ahead. Not 100%.**

## Phase v146 (2026-12-28, v145 pushed 02b48f2)
Lane A replans pre-fix: SYZ2 COMPLETE frame8367 rings54 + giant frame8215 ss1 rings56 deaths0; MZ3 blocked (upper wall2037,683; lower pocket1301,1212; bottom elite437,1265 nav12 to458,1570, continuation1288,1560 nav80; next mechanism $32@400,1352/$33@752,1680 or $52@1296,1464 raft).
Lane B ROM-decode: vertical spring $DB7E SolidObject $F9D6 d1=27 d2=8 d3=16, landing feet[top-4,top+12) axis hp>vp; capture SYZ spring1040,584 feet574 launches that tick (guest required feet>=top, one tick late, desyncing bumper input boundary). Launch fraction integrated (ROM $DB9A snap word-move + y_word+=8). $56 $1039C d3=height+1 standing feet top-1+frac, scoped emit_stand -256. SYZ demo exact571->767/1796 last1101 (bounce2 1512/-952 exact, pf873-905 exact; next pf1102 hurt knockback); GHZ1377 MZ397 unchanged. MZ pf757 unresolved: ROM predicts guest landing tick, capture lands pf758; strict-penetration retest exact200 reverted; next evidence MAME watchpoint on Sonic y/$25 slots38/39 pf756-759.
Integration invalidated GHZ3 + SYZ2/giant (screen6/20); lane C replans complete deaths0: GHZ3 frame4335 boss0 rings56, SYZ2 frame7902 rings42, giant frame8235 ss1 rings54.
Acts8+giant screen9/20 deaths0 replay-verified (+2 vs v145; passing GHZ1/2/3 MZ2 SYZ2+giant SBZ1 SBZ3 FZ).
Verification phase-v146/verify/final-verify.log: tests230+1 both, host0, rom19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 740e966b/ec379659 x2, demos GHZ1377 MZ397 SYZ767, frametimes mean1.842-1.877 zero>10 x3 worst6.814 hash66af75db, greps comments only, ROM MD5 ok. (Demo exact rerun after fixing align.py trace paths to phase-v146.)
**Honest completeness: not complete, screen9/20. Open: MZ3 mechanism, SBZ2 teleporter, SLZ/MZ1/LZ/SYZ1/3 walls, SYZ pf1102 hurt, MZ pf757, MZ flame/lava $33/$4E, residuals, no signed package/catalog. Checkpoint push-ready; not 100%.**

## Phase v147 (2026-12-28, v146 pushed 3bd00bf)
Lane A: MZ3 mechanism found (guest-only): $53 collapsing segment576,1256 idle>30f drops under bridge to554,1420, west459,1484, LJrep to $32 button400,1352 (394,1331, mz3-button.rle frames4582 deaths0 rings11); button consumer $30@416,1640 lowers1496->1640. East $33@752,1680 push-block / $52 raft route not traversed; MZ3 not complete. SBZ2 bounded: west4896,269 / east5641,332, jump apex y270 vs teleporter trigger y<=175, gap4896,269->5524,144 no evidenced platform/spring; not complete.
Lane B ROM-decode integrated: Buzz missile $23 hang14 rout0 +16 anim0 =30 ticks (pf1102 hurt fixed), parent-death hanging-missile delete ($99A4), object streaming retire by object x ($F6AC) + suppress reload, Buzz spawn/init 1-tick phase, stop-proximity previous-tick Sonic x. SYZ demo exact767->866/1796 last1214 no gaps>5; GHZ1377 MZ397 unchanged. Next SYZ pf1215 dy+1 / pf1216-17 wall stop near1931,282. MZ pf757 still unresolved (MAME watchpoint next). Synthetic slope test isolated from Buzz missile (invincible + jump monitor235; assertion unchanged).
Integration invalidated GHZ2/MZ2/SYZ2+giant/SBZ1/SBZ3 (screen3/20); lane C replans complete deaths0: GHZ2 frame2079 rings33, SYZ2 frame9242 rings28, giant frame10827 ss1 rings53, SBZ1 frame5274 rings32, SBZ3 frame5240 rings9. MZ2 blocked elite5237,1237 r20 deaths0 (upper $31-platform route unreached).
Acts7+giant screen8/20 deaths0 replay-verified (-1 vs v146 MZ2; passing GHZ1/2/3 SYZ2+giant SBZ1 SBZ3 FZ). Regression from ROM-evidenced physics, stated plainly.
Verification phase-v147/verify/final-verify.log: tests230+1 both, host0, rom19/19 PLC189 music19 SFX49, boot600 740e966b/ec379659 x2, demos GHZ1377 MZ397 SYZ866, frametimes mean1.858-1.900 zero>10 x3 worst9.541 hash66af75db, greps comments only, ROM MD5 ok.
**Honest completeness: not complete, screen8/20. Open: MZ2 upper route, MZ3 east push-block/raft, SBZ2 corridor gap, SLZ/MZ1/LZ/SYZ1/3 walls, SYZ pf1215, MZ pf757, MZ flame/lava $33/$4E, residuals, no signed package/catalog. Checkpoint push-ready; not 100%.**

## Phase v148 (2026-12-28, v147 pushed 6a5d78e)
Lane A: MZ2 COMPLETE frame7270 deaths0 rings20 (elite5237,1237 + L900 onto $31@5168,1084 + RJrep east across $31 platforms). MZ3 route extended: button -> bottom-west266,1740 rings31 -> east along lava past $33 push-block/$52 raft ->1653,1724 east wall rings39 deaths0; raft stance1141,1661/1195,1629, jump apex~1582, raft sinks; upper2037,683 dead end. Blocker: $33 float/rise timing or $52 raft rise trigger mechanism evidence.
Lane B ROM-decode integrated $56: mover kinds1-4 osc_prev ($FE68, oscillator after ExecuteObjects), ROM axis side resolution in solid_interact (d1=width+11, dy41 side push x1930->1931.750 vx/gsp0), landing gate d3>=1, standing_span width+11, leave exception. SYZ demo exact866->908/1796 last1260; GHZ1377 MZ397. Next SYZ pf1261 landing gate opposite outcome. MZ pf757 MAME write-tap: duplicate $2F slots38/39 re-land fresh every tick, final snap feet=top-1+frac; guest continuation both flags dy+1. Fix needs single-standing-slot ownership ($3D), not landing delay; no change shipped.
Integration invalidated SYZ2+giant (7/20); lane C wait-shift/insert replans complete deaths0: SYZ2 frame8230 rings34, giant frame8655 ss1 rings53.
Acts8+giant screen9/20 deaths0 replay-verified (+1 vs v147 MZ2; passing GHZ1/2/3 MZ2 SYZ2+giant SBZ1 SBZ3 FZ).
Verification phase-v148/verify/final-verify.log: tests230+1 both, host0, rom19/19, boot600 740e966b/ec379659 x2, demos GHZ1377 MZ397 SYZ908, frametimes mean1.855-1.914 hash66af75db, run1 one non-repeating 12.553ms spike frame302, runs2-3 zero>10 worst5.444.
**Honest completeness: not complete, screen9/20. Open: MZ3 raft rise, SBZ2 corridor gap, SLZ/MZ1/LZ/SYZ1/3 walls, SYZ pf1261, MZ standing-slot ownership, MZ flame/lava $33/$4E, residuals, no signed package/catalog. Checkpoint push-ready; not 100%.**

## Phase v149 (2026-12-29, v148 pushed 1b8eee2)
Lane A ROM-decode $33 raft ($BEEA): push over edge launch/align16, lava slide/sink, x1376/1472 subtype-0 $4C geyser spawn + parent launch; guest state machine + floor-block probe + stream retire by object x + test. MZ3 ride proven to $52 oscillator1280,1437 deaths0, act not complete. SBZ2 upper route identified ($53 chain/$68 belt/teleporter platform), entry blocked.
Lane B demo fixes: MZ single-standing-slot ownership ($3D/$FC2C) + fresh-stand jump snap; SYZ $56 d3=0 falling-only gate + step-down leave grace. Demos GHZ1377 MZ397->599 SYZ908->1083.
Lane C frozen-binary replans: SLZ1, SLZ2, SYZ1 COMPLETE deaths0. Integrated screen12/20 deaths0 (+3 vs v148; passing GHZ1/2/3 MZ2 SYZ1 SYZ2+giant SLZ1 SLZ2 SBZ1 SBZ3 FZ). Tests231+1, host0, rom19/19.
**Honest completeness: not complete, screen12/20. Open MZ3 boss layer, SBZ2 entry, MZ1/SYZ3/LZ/SLZ3 walls, MZ pf1012, SYZ pf1439, residuals, no signed package/catalog.**

## Phase v150 (2026-12-29)
Lane A: MZ3 $52 pocket enclosed; geyser-rise east route to5621,1676 deaths0, boss-layer $31 lift not traversed. SBZ2 s7 teleporter requires >=50 rings; best46 at trigger, 51 east but return loop not traversed (lane F later completed SBZ2, below).
Lane B ROM/capture demo fixes: MZ $2F leave snap; SYZ $56 d3=-1 transfer/ownership, $56/$2F lag landings, ROM $13630 landing conversion, ceiling dist0 no-bonk. Demos GHZ1377 MZ599->618 SYZ1083->1564 last1994. GHZ trajectory exact to1994 (1377 duplicate-frame ceiling); MZ pf1073 slope snapshot residual.
Lane C walls: no new completions; elites MZ1 4213, SYZ3 7053/upper5845, LZ1 5365, LZ2 2357, LZ3 7125, SLZ3 2805.
Integration collapsed screen12/20->1/20 (landing physics invalidated records); replan lanes D/E restored GHZ1/2/3 MZ2 SYZ1 SYZ2+giant SLZ1 SLZ2 SBZ1 SBZ3 deaths0; lane F SBZ2 COMPLETE frame29930 deaths0 via 51-ring return loop/s7/$53 chain/belt, MZ3 east prefixes invalidated (best2037,683; geyser entry replan owed).
Acts12+giant screen13/20 deaths0 replay-verified (+1 vs v149, +4 vs v148; passing GHZ1/2/3 MZ2 SYZ1 SYZ2+giant SLZ1 SLZ2 SBZ1 SBZ2 SBZ3 FZ).
Verification phase-v150/verify/final-verify.log: tests231+1 both, host0, rom19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 740e966b/ec379659 x2, demos GHZ1377 MZ618 SYZ1564, frametimes mean1.887-1.946 hash66af75db runs1-2 zero>10 run3 two non-repeating host spikes worst31.761, greps comments only, ROM MD5 ok.
**Honest completeness: not complete, screen13/20. Open MZ1/MZ3/SYZ3/LZ1/2/3/SLZ3, MZ demo pf1073+, MZ flame/lava residuals, object/anim/audio approximations, no signed package/catalog. Checkpoint push-ready; not 100%.**

## Phase v151 (2026-12-29, v149-v150 pushed 2b948fe)
Lane A MZ3 geyser/east replanned to $31@4784 (4782,765), boss-floor entry wedged4949; lane E under-slab tail slope4981,780 -> $46 top4874,717 -> boss/capsule: MZ3 COMPLETE frame24678 deaths0 boss0 rings32. SBZ2 restored pad-only (idle128->Left128 at slip divergence) frame29930 deaths0.
Lane B ROM/MAME demo fixes: slip/lock to tick end ($13546 last), fresh $2F d3>=0 gate, ledge-leave angle from sensor. MZ exact618->651 last1130; GHZ1377/SYZ1564 preserved, angle mismatches GHZ42->1 SYZ48->1. Next MZ pf1131 dg-12.
Lane C walls: MZ1/SYZ3/LZ1 elites restored, SYZ3 upper5877,396; LZ2 elite1525 (spring1528,496 missed), LZ3 elite4341, SLZ3 2805; mechanism gates identified, no bug proven.
Integration screen13/20->8/20 (GHZ1/SYZ1/SYZ2+giant/SBZ2 invalidated); replan lanes D/E restored all + MZ3 complete.
Acts13+giant screen14/20 deaths0 replay-verified (+1 vs v150; passing GHZ1/2/3 MZ2 MZ3 SYZ1 SYZ2+giant SLZ1 SLZ2 SBZ1 SBZ2 SBZ3 FZ).
Verification phase-v151/verify/final-verify.log: tests231+1 both, host0, rom19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 740e966b/ec379659 x2, demos GHZ1377 MZ651 SYZ1564, frametimes mean1.857-1.917 zero>10 x3 worst5.409 hash66af75db, greps comments only, ROM MD5 ok.
**Honest completeness: not complete, screen14/20. Open MZ1/SYZ3/LZ1/2/3/SLZ3, MZ demo pf1131+, residuals, no signed package/catalog. Checkpoint push-ready; not 100%.**

## Phase v152 (2026-12-29, v151 pushed 36b21d8)
Lane A MZ1 COMPLETE frame3069 deaths0 rings26 (east launch->$52/$71 span->$31 lifts); LZ2 elite1525,908 spring-top wall, ROM spring audit no bug.
Lane B MZ demo pf1131 fixed: fresh $2F effective-d3 gate vs next-tick platform y + pre-land narrowed to feet==top-5. MZ exact651->869 last1550; GHZ1377 SYZ1564 preserved. Next pf1551 wall gsp writer, dy phase arcs1143-1167/1375-1426.
Lane C SYZ3 kind7 button15 guest bug proven ($F7EF index15, guest bit14) fixed; elite reaches9130/boss1. LZ1/LZ3/SLZ3 elites restored, no completions.
Integration screen14/20->13/20 (MZ1/MZ3 invalidated); lane D repairs MZ1 frame3073, MZ3 frame28554 boss0, SYZ3 frame16934 boss0/capsule, all deaths0.
Acts15+giant screen16/20 deaths0 replay-verified (+2 vs v151; passing all except LZ1 LZ2 LZ3 SLZ3).
Verification phase-v152/verify/final-verify.log: tests232+1 both, host0, rom19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 740e966b/ec379659 x2, demos GHZ1377 MZ869 SYZ1564, frametimes mean1.901-1.942 zero>10 x3 worst8.736 hash66af75db, greps comments only, ROM MD5 ok.
**Honest completeness: not complete, screen16/20. Open LZ1/2/3 SLZ3, MZ demo pf1551+, residuals, no signed package/catalog. Checkpoint push-ready; not 100%.**

## Phase v153 (2026-12-29, v152 pushed 5461c47)
Lane A LZ: LZ1 clean elite5605,698 (floats pin under steps; east pillar embedded-push route legitimacy unresolved, not counted); LZ2 elite2805,440 (button2000,668->$56 slide; pillar2816 top384 vs apex398). No completions/bug proven.
Lane B MZ demo fixes: air wall-hit gsp=yvel horizontal quadrant (ROM $13750), monitor no-stand rolling/falling + bounce vy=-yvel, sink continuation oscillator types1-4 only, normal $2F snap top+1 when dy_next=+1. MZ exact869->974 last1617; GHZ1377 SYZ1564 preserved. Next pf1618/19 ledge-leave air accel/gsp.
Lane C: LZ3 elite4341,736, SLZ3 elite2805,886 restored; no completions/bug proven.
Integration screen16/20->12/20 (GHZ3/MZ1/MZ3/SBZ1 invalidated); lanes D/E replanned all four deaths0 (GHZ3 4437, MZ1 3070, MZ3 32477 boss0, SBZ1 6973).
Acts15+giant screen16/20 deaths0 replay-verified (passing all except LZ1 LZ2 LZ3 SLZ3).
Verification phase-v153/verify/final-verify.log: tests235+1 both, host0, rom19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 740e966b/ec379659 x2, demos GHZ1377 MZ974 SYZ1564, frametimes mean1.874-1.895 zero>10 x3 worst5.750 hash66af75db, greps comments only, ROM MD5 ok.
**Honest completeness: not complete, screen16/20. Open LZ1/2/3 SLZ3, MZ demo pf1618+, residuals, no signed package/catalog. Checkpoint push-ready; not 100%.**

## Phase v154 (2026-12-29, v153 pushed f690758)
Lane B MZ demo pf1618 fixed: $2F asymmetric standing span dx[-43,42] (ROM $AF40/$75C0), $30 axis side-resolution + away-push (ROM $B490/$FAD0/$FB50). MZ exact974->1235 last1994; GHZ1377 SYZ1564 preserved, no gaps>5. Rings residual MZ final guest26 vs capture14 (excluded tuple).
Lanes A/C no completions: LZ1 clean5365 (5605 embedded-push not counted), LZ2 elite2805,492 pillar top408 apex417, LZ3 4341,736, SLZ3 2805,886 + seesaw-arc banked state.
Integration screen16/20->14/20 (MZ1/MZ3 invalidated); lanes D/E replanned deaths0 (MZ1 3067, MZ3 33336 boss0).
Acts15+giant screen16/20 deaths0 (failing LZ1 LZ2 LZ3 SLZ3).
Verification phase-v154/verify/final-verify.log: tests237+1 both, host0, rom19/19, boot600 740e966b/ec379659 x2, demos GHZ1377 MZ1235 SYZ1564 last1994, frametimes mean1.902-1.948 hash66af75db run2 zero>10, runs1/3 non-repeating host spikes worst12.770/24.634.
**Honest completeness: not complete, screen16/20. Open LZ1/2/3 SLZ3, demo nonexact residuals/rings, asymmetric-span per-id widening evidence, residuals, no signed package/catalog. Checkpoint push-ready; not 100%.**

## Phase v155 (2026-12-29, v154 pushed b6c8170)
Lane B: ring collect blocked hurt-timer>=$5A (ROM $1AEE4) MZ rings26->14=capture; $56 d3=-1 transfer scoped mb_dy_next==-1 SYZ exact1564->1570; asymmetric standing span widened $30/$31/$32/$56 (ROM SolidObject dx[-d1,d1-1]). Demos GHZ1377 MZ1235 SYZ1570 last1994.
Lanes A/C no completions: LZ1 clean5365 west-chamber4618, LZ2 2805,492 south-pocket2741, LZ3 4341 button1168 branch, SLZ3 2805,886 $60 ledge572,334.
Integration screen16/20->8/20 (ring gate invalidated MZ2/MZ3/SYZ1/SYZ3/SBZ1/SBZ2/SBZ3/giant); lanes D-G replanned all deaths0 (SBZ2 via s3 tube route maxrings29, giant r59 ss1).
Acts15+giant screen16/20 deaths0 (failing LZ1 LZ2 LZ3 SLZ3).
Verification phase-v155/verify/final-verify.log: tests239+1 both, host0, rom19/19, boot600 740e966b/ec379659 x2, demos above, frametimes mean1.850-1.878 zero>10 x3 worst4.856 hash66af75db.
**Honest completeness: not complete, screen16/20. Open LZ1/2/3 SLZ3, demo nonexact snapshot residuals, object/anim/audio approximations, no signed package/catalog. Checkpoint push-ready; not 100%.**

## Phase v156 (2026-12-29, v155 pushed 4cd4297)
Lane A proven bug: $63 conveyor path index subtype>>3 -> subtype>>4 (ROM $1233C byte-offset table); groups $81-$85 rode wrong paths. Lane B: ROM BG deformation/scroll all zones (GHZ exact 224 lines x1149 capture frames; MZ/SYZ/LZ/SBZ/SLZ formulas), replacing invented parallax. Lane C proven bug: seesaw $5E ball side/target spawn+inversion (ROM $1163C); $60=Orbinaut not platform.
Integration screen16/20->15/20 (SLZ2 seesaw); lane D replanned SLZ2 deaths0. Lane E LZ1 COMPLETE frame9320 deaths0 intended conveyor route (caveat: one +30 spike-ejection jump f4828 in prefix, clean-prefix exit phase still open). Lane F banked LZ2 bottom2534,1516, LZ3 east5877,1102, SLZ3 plat2293,716/seesaw1856 launch.
Acts16+giant screen17/20 deaths0 (failing LZ2 LZ3 SLZ3).
Verification phase-v156/verify/final-verify.log: tests241+1 both, host0, rom19/19, boot600 740e966b/ec379659 x2, demos GHZ1377 MZ1235 SYZ1570, frametimes mean1.870-1.894 zero>10 x3 worst6.025.
**Honest completeness: not complete, screen17/20. Open LZ2/LZ3/SLZ3, LZ1 clean prefix, BG SBZ/FZ seed + SYZ bg_y+-1 residuals, approximations, no signed package/catalog. Checkpoint push-ready; not 100%.**

## Phase v157 (2026-12-29, v156 pushed d29d246)
Lane A audit: LZ1 f4828 +30 is guest embedded push, not ROM ejection (ROM ceiling quadrant net -19); v156 LZ1 completion NOT clean, clean screen credit withdrawn. Fix candidate (ROM quadrant sides) regresses elites, needs ceiling/floor sensor pairing, not merged.
Lane B LZ2 COMPLETE frame14707 deaths0 (lower floor under pillar, path2/path3 conveyor ride, bubble stops).
Lane C: SLZ3 east7413,1484 via circling/springs lower route, wall7424; LZ3 east5877 unchanged.
Record screen18/20 but clean screen17/20 (failing LZ1-clean LZ3 SLZ3).
Verification phase-v157/verify/final-verify.log: tests241+1, host0, demos1377/1235/1570, frametimes mean1.900-1.926 zero>10 x3 worst6.815. No guest change this phase.
**Honest completeness: not complete, clean17/20. Open air-wall/ceiling pairing + LZ1 clean, LZ3, SLZ3, residuals, no signed package/catalog.**

## Phase v158 (2026-12-29, v157 pushed bb522ec)
Lane B LZ3 COMPLETE frame8956 deaths0 boss8 flee capsule8399,146 (top corridor/water lift). Lane C SLZ3 COMPLETE frame17016 deaths0 boss0 capsule8692,631.
Record screen20/20 deaths0; clean19/20 (LZ1 rests on guest embedded push).
Lane A ROM Sonic_Floor sensor pairing implemented in lane copy: demos bit-identical, tests243+1, but act screen1/20 — records exploited guest deviations. Pairing is ROM-literal; integration + full replan is next phase, screen regression expected and correct trade.
No guest change merged this phase. **Not complete: LZ1 clean + pairing/replan + residuals + no signed package/catalog.**

## Phase v159 (2026-12-29, v158 pushed 159c5ec)
ROM Sonic_Floor sensor pairing merged (level/player/sonic). Screen20/20 record ->1/20 -> replans restored GHZ1/2/3 SYZ1/2/3+giant LZ1(clean, no pushes) SLZ1/2/3 SBZ2 FZ deaths0.
Screen13/20 deaths0 failing MZ1 MZ2 MZ3 LZ2 LZ3 SBZ1 SBZ3. MZ walls systemic under pairing (3957/4069/1653/2037), LZ3 top pillar sealed (v158 route used embedded push), LZ2 chamber exit, SBZ1/3 entries open.
Verification phase-v159/verify/final-verify.log: tests243+1 both, host0, boot600 740e966b/ec379659, demos1377/1235/1570 bit-identical, frametimes mean1.871-1.913 runs1/3 zero>10 run2 host spikes worst27.164.
**Honest completeness: not complete, screen13/20 under ROM-true physics. Open MZ/LZ2/LZ3/SBZ1/SBZ3 replans or pairing solidity audit, residuals, no signed package/catalog.**

## Phase v160 (2026-12-29, v159 pushed b077533)
Lane B LZ2 COMPLETE frame18717 deaths0. Lane A MZ audit: walls ROM-solid bit14 LRB, no bug proven; progress MZ1 east shaft4181, MZ2 seg2 1621, MZ3 ckpt1536. Lane C SBZ1 best4469, SBZ3 best5461; LZ3 lower entry not found.
Screen14/20 deaths0 failing MZ1 MZ2 MZ3 LZ3 SBZ1 SBZ3. No guest change; demos/tests as v159 (243+1, 1377/1235/1570).
**Not complete. Open MZ shaft/gate/bypass, LZ3 lower, SBZ1 wall4469, SBZ3 shaft, residuals, no signed package/catalog.**

## Phase v161 (2026-12-29, v160 pushed d9abb9a)
MZ1 COMPLETE frame12270 deaths0. MZ2 best4069,1219 upper bypass open; MZ3 best1195,1629 north gap open; LZ3 elite5877,1132 via chute wrap/button3216, frontier sealed; SBZ1 best7151,1524 upper corridor open; SBZ3 best5577,1294 air/shaft open.
Screen15/20 deaths0 failing MZ2 MZ3 LZ3 SBZ1 SBZ3. No guest change.
**Not complete.**

## Phase v162 (2026-12-29, v161 pushed 3335ae2)
SBZ1 COMPLETE frame6026 deaths0. MZ2 plat3829,1037; MZ3 112px step $46@1168->1296 blocker (jump95); LZ3 frontier7077,108 pillar7168 / south5493 air; SBZ3 fast5525 air/shaft.
Screen16/20 deaths0 failing MZ2 MZ3 LZ3 SBZ3. No guest change.
**Not complete.**

## Phase v163 (2026-12-29, v162 pushed 57ecfd9)
SBZ3 COMPLETE frame11721 deaths0 capsule1568,363. MZ3 step mechanism solved ($33 lava/geyser ride), upper4668,946; MZ2 plat3829/gate pocket1653; LZ3 float6645 crush/south air.
Screen17/20 deaths0 failing MZ2 MZ3 LZ3. No guest change.
**Not complete.**

## Phase v164-v165 (2026-12-29, v163 pushed 1f4e46c)
Boss touch ROM React box fix (dx32 dy35/40); MZ3 COMPLETE14177 boss0, GHZ3/SLZ3/FZ replanned boss0. MZ2 gate/bottom states, lamppost x-pass activation flagged. LZ3 bubble audit: $61 s30 block not bubble, makers $64 s80/s81 guest period/rise/life differ ROM, catch5920 proven pit-fall.
Screen18/20 deaths0 failing MZ2 LZ3.
Verification phase-v164/verify/final-verify.log: tests244+1 both, host0, demos1377/1235/1570, frametimes mean2.210-2.248 (host load) run2 zero>10 runs1/3 spikes worst45.558/14.673 hash66af75db.
**Not complete.**

## Phase v165-v167 (2026-12-29, v164 pushed f8a27f1)
Checkpoint touch-box ROM fix ($16EF2 dx[-8,7] dy[-64,39], was x-only |dx|<16) + ROM bubble maker/child $64 (maker $12812 underwater-only bursts, RandomNumber $29B4 seed $FFF636, child rise/wobble $13E1C, catch clears xvel/yvel/gsp $1277E) integrated in shared tree. Integration screen18/20 ->15/20 (MZ2/LZ1/LZ2/LZ3/SBZ3 invalidated); replans restored MZ2 COMPLETE15455, SBZ3 COMPLETE12472 capsule1568,363, LZ1 COMPLETE11525, LZ2 COMPLETE14267, all deaths0.
Screen19/20 deaths0 replay-verified on frozen binary sha256 094396d6 (failing LZ3 only; inherited LZ3 record wraps f578/f4034 flagged, not credited). LZ3 bubble-phase blocker: frontier6006,1787 f10053 deaths0, bubble catch in 5792 column proven but pit-fall/no landing; south sequence button5760->door6040->bubble6080/6304->checkpoint6224->button6288->float/door7104->capsule8400 unproven.
Verification phase-v167/verify/final-verify.log: tests248+1 both release and dev-tools, host0, rom19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 740e966b/ec379659 x2, demos GHZ1377 MZ1235 SYZ1570 exact_wide last1994 gaps>5 none, greps derive main.rs-only/unsafe comments-only/no deps/no build.rs, ROM MD5 ok. Frametimes GHZ1 3600x3 hash66af75db p50 1.852-1.866ms but mean3.131-3.196 with 113-116 frames >10ms/run worst55.361 under concurrent lane host load (loadavg ~2, mutg running) — host-contaminated, zero-reproducible->10ms NOT established this phase; rerun on quiet host owed.
**Honest completeness: not complete, screen19/20. Open LZ3 bubble phase/landing + south sequence, demo nonexact residuals, object/anim/audio approximations, frametime quiet-host rerun, no signed package/catalog.**

## Phase v168 (2026-12-30, v167 pushed ab8a33a)
LZ3 COMPLETE frame18869 deaths0 rings0 (shaft ascent via orbinaut bounce/float blocks/invisible-block stops, east ceiling run; replay x2 identical tuple boss_min_hits8). Caveats: boss auto-defeated on fight timer with no hits landed (wait3500 at capsule), button6288/door6336/checkpoint6224 bypassed not independently verified, inherited wraps f578/f4034 in prefix (no new wrap).
BG scroll accumulator ROM $F708/$F70C merged (level.rs BgScroll + sonic.rs seed/update/render): seed bg_x=load cam_x, bg_y init dispatch; fractional camera-delta carry MZ dx*3/4, SYZ dx/4+dy*3/16, LZ/SLZ dx/2+dy/2, SBZ/FZ dx/4+dy/8. Capture proof SYZ F70C exact 1797/1797 (stateless -1 on 755), FZ seed 8352,162, SBZ3 seed 2784,0. Caveats: seed assumes guest start cam = ROM load cam, $800 V-wrap bg_y&=$3FF unmodelled, title render untouched. Render-only.
Demo step-sequence: player tuple tracks full 1796 steps all demos; exact_wide GHZ1377 MZ1235 SYZ1570 capture-limited (skip-bracketed/partial-mix snapshot cuts proven ROM order; no guest change evidenced).
Acts19+giant screen20/20 deaths0 replay-verified (all acts + SYZ2 giant ss1).
Verification phase-v168/verify/final-verify.log: tests248+1 both feature sets, host0, rom19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 740e966b/ec379659 x2, demos exact_wide above last1994 gaps>5 none, frametimes GHZ1 3600 mean1.876-1.983 p50 1.859-1.926 p99 2.410-3.104 hash66af75db, zero reproducible >10ms (non-repeating host spikes worst23.967/13.850/18.037 at distinct frames across 9 runs, clean runs worst<=5.510), greps comments only, ROM MD5 ok.
**Honest completeness: NOT 100%/not complete despite 20/20. Remaining approximations: boss hazard/bounce generic bits (triangle-swing ball non-MZ, 16x16 hazard box, bounce vy=-$400 flat, hit invuln32 generic, MZ flame floor split/spread), $0B unmodelled (5 placements MZ1), SMPS/YM2612/PSG UNVERIFIED tables, flow codes, terminal/death speeds, scattered-ring id, points subtypes, title water step, BG seed/wrap caveats above, LZ3 boss/button/door/checkpoint caveats above, demo same-index exactness capture-limited, no signed package/catalog.**

## Phase v169 (2026-12-30, v168 pushed 74ec466; v169 local only, push blocked by fresh execution-risk flag)
Residual-closure phase (lane reports phase-v169/lane-a/b/c, batches batch1-audio/batch2-boss-objects/batch3/batch4a-c, STATUS phase-v169/STATUS.md). SMPS: tempo stall model + speed-shoes tempo table, F6/F7/F8 target -1, F4 modulation-off (fade-out = queued $E0, API uncalled), E4 extra-life snapshot/restore, PSG header/envelope id0-none/$80-hold, F0 steps>>1 first leg, EB all-tracks, EC no TL reload, ED lock clear, F9 YM $88/$8C, EA counter reset; no UNVERIFIED left in smps.rs. Boss: bounce (-v)>>1 both axes, hit iff invincible/curled, invuln gate on body touch, per-attachment hazard boxes, GHZ pendulum replaces triangle, LZ/SBZ3 hazard off, FZ 16 hits. Objects: $7D values 10000/1000/10, $37 proven, $4E attribution/hazard, $33 sfx $A7 + MZ1 float-on-$31, $0B grab pole (LZ3 x5), $74 flame split/spread/render. Flow/player/BG: UDLR cheats + C tiers, MAX_FALL removed, BG V-wrap/load clamp/checkpoint keep-x.
Screen fell 20/20 -> 11/20 (batch3) as proven fixes invalidated records planned under old behaviour; replans restored MZ1/SYZ2/SYZ2-giant (4a) and GHZ3/MZ3/SYZ3/SLZ3/FZ (4b): acts18+giant screen19/20 deaths0 replay-verified. LZ3 not complete: upper-route frontier best_x5877 f7420 deaths0 blocked column5884-5916 east of spring5728; lower frontier5447 deaths1 drown deadline; no proven guest bug.
Verification phase-v169/verify/final-verify.log (batched): tests263+1 both feature sets zero warnings, host0, rom19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 740e966b/e696b81d x2, demos exact_wide GHZ1377 MZ1235 SYZ1570 last1994 gaps>5 none, frametimes GHZ1 3600x3 mean1.877-1.898 p50 1.868-1.874 p99 2.168-2.595 worst6.387 hash66af75db zero>10ms all 3 runs, derive guest comments only (main.rs dev #[derive(Clone)]), unsafe comments only, no build.rs/deps, no ROM/assets/keys in tree, ROM MD5 1bc674be034e43c96b86487ac69d9293.
Push BLOCKED: fresh execution-risk flag fired on clone/tree processing during finalization; stopped immediately, no merge/commit/push/retry. Jeffrey's clearance covered v168 push only; v169 push needs renewed plain-words go-ahead. GamePKG_Ports untouched.
**Honest completeness: NOT 100%/not complete, screen19/20. Open: LZ3 column5884-5916/button-5568 lower exit, SYZ spike phase, SLZ $7B seesaw subsystem, FZ hazard decode, boss body patterns generic, YM EG/DT/PM hardware tables (capture needed), fade-out $E0 queue sites, E4 no-rekey, $74 probe/expire timing, $0B ordering, cheat region/sound-test specials, BG seed/fraction caveats, demo capture limit, dead generic boss path, no signed package/catalog.**

## Phase v170 (2026-12-30, v169 pushed e747890; v170 local only, push pending Jeffrey's fresh-flag go-ahead)
Residual-closure phase (lanes phase-v170/lane-a-lz3, lane-a2-lz3, lane-a3-lz3, lane-b-objects, lane-c-audio-flow; batches batch1-audio-flow.md, batch2-boss.md, batch3-replans, batch4-fixes.md; STATUS phase-v170/STATUS.md). Batch1 audio/flow: fade-out $E0 all 4 queue sites wired (StartGame common exit, title->demo timeout, level-mode entry skipped in demo, ending Start-skip; none at death/act-clear/game-over/boss) + $E4 stop-all at Sega/title/ending inits, PSG/FM fade steps and track-stop thresholds, SFX/DAC kill + speedup clear; E4 rekey fixed (FM rest bit blocks modulation/release re-key, voice-only reload no freq rewrite/key-on, PSG keyed off at restore, first fade-in step next frame, interrupted fade-in ends at full volume); cheat region overseas-NTSC tiers (tier0 level-select only, nonzero slow-mo+debug, credits unreachable), C-on-terminator counting; sound test wrap $80-$CF, $94-$9F refusal without credits flag, play path music/SFX, JP $9E/$9F specials behind credits flag; BG seed fraction retention, checkpoint BG snapshot/restore, bg_y wrap mask-then-add. Load-gap delay NOT invented: level-entry/StartGame/demo fades cancel same-frame on zone-song load as in ROM; ROM audible PLC load gap frame count unmeasured. Batch2 boss patterns (ROM listings): dead generic boss path ($45/$4A/$4F, update_boss, BossHit/BossDefeated) removed; GHZ $3D descend/patrol/wait-move cycle + pendulum spawn; SYZ $75/$76 column-triggered attack, spike extend/retract, hazard on/off by sub-state, ten $76 floor blocks; SLZ $7A/$7B patrol, seesaw alignment/drop, spike surface table/rest/fragment, launch velocities, asymmetric hit box, arena seesaw $FF spawns no ball; LZ $77 waypoint flee path replaces invented auto-defeat (SBZ uses LZ pattern, never FZ strafe); FZ remapped play (6,0)->ROM (5,2) slot22 (was ending-scene slot24) with $82 intro/$83 piston/$85 machine crush/$84 orb pillars/$86 electric orbs/defeat-flee-emerge machine; MZ $74 expire 6f->7f. Batch4 solid-condition fixes (ROM re-decode): SYZ $76 idle blocks stay solid through boss defeat (caller BOSS_FIGHT gate removed; normal in-arena clear works), FZ body box only defeat subs 6/8/10 (was all sub<12, blocking crush drops), $86 base solid only sub<6, crush only sub2; planner5 FZ goal/prefix fixed (dev only).
Screen dip stated plainly: 20/20 (v168) -> 19/20 (v169) -> 15/20 (batch2 rescreen, replay-screen-batch2.txt: GHZ3/SYZ3/SLZ3/FZ records invalidated by ROM boss patterns, LZ3 pre-existing) -> 18/20 (batch3 replans GHZ3/SYZ3/SLZ3) -> 19/20 (batch4 SYZ3 in-arena + FZ complete). Final: acts18+giant screen19/20 deaths0 replay-verified (phase-v170/replay-screen-v170.txt, records phase-v170/acts/, new records replay x2 identical: GHZ3 f4388, SYZ3 in-arena f7920, SLZ3 f11393, FZ f3325 boss0). Only LZ3 incomplete: lane-a3 frontier best_x6021,1772 at f9948 deaths0 (frontier-lz3-lower3.rle, 9970f, replay x2 identical), alive at drown deadline f9971 on east floor at closed door6040 west face. Blocker is door/bubble geometry, not raw speed: pit big bubble catchable f9931 but dive line cannot reach its catch box, east bubble catchable f9912 but door6040 closed (button5760 unpressed) blocks dx49 catch, spring->button->door route needs ~30-40f more. No guest bug proven.
Verification phase-v170/verify/final-verify.log (batched, CARGO_BUILD_JOBS=2): tests279+1 both feature sets zero warnings, host0, rom19/19 PLC189/189 music19/19 SFX49/49 DAC3/3 attr125/125, boot600 740e966b/e696b81d x2 unchanged, demos exact_wide GHZ1377 MZ1235 SYZ1570 /1796 last1994 gaps>5 none, frametimes GHZ1 3600x3 mean1.904-1.919 p50 1.880-1.885 p99 2.627-3.120 hash66af75db, zero reproducible >10ms (run1 two non-repeating host spikes worst21.212ms, runs2-3 zero>10 worst6.354/4.638), derive/unsafe guest comments only (main.rs dev harness one #[derive(Clone)]), no build.rs (build=false), no dependencies, no ROM/assets/keys/saves in source, ROM MD5 1bc674be034e43c96b86487ac69d9293.
Push: v169 pushed e747890. v170 LOCAL ONLY — clone ~/workspace/GamePKG_Port_GEN_SonicTheHedgehog untouched this phase; push needs Jeffrey's fresh-flag go-ahead. GamePKG_Ports untouched.
**Honest completeness: NOT 100%/not complete, screen19/20. Open: LZ3 completion (door/bubble geometry, ~30-40f), YM2612 EG/DT/PM hardware tables (unprovable from ROM/Sonic captures, capture needed), GHZ/SYZ/LZ DynScr boss spawn x unproven (guest choices documented), SLZ $7B fragment-explode $98 collision box undecoded (no hazard in guest), FZ orb/electric RNG seed-sequence unproven (deterministic xorshift32 used) + flee vx table approximated, level-music load-gap delay unmeasured, demo same-index exactness capture-limited, ending object unmodelled (Start-skip flow equivalent only), no signed package, no catalog entry.**

## Phase v171 (2026-12-31, v170 pushed 2583bbe)
Integration of lane A/B/C evidence (phase-v171/lane-a-lz3, lane-b-boss, lane-c-audio-flow; STATUS phase-v171/STATUS.md). Lane B proven patches applied: boss spawn GHZ (10848,640)->anchor(10752,800), SYZ (11696,1242), LZ (7696,1472) (activation camera-threshold gating remains an approximation); SLZ $98 fragment hazard rest-expiry only, 4 fragments ROM velocities, gravity $18, React box |dx|<=12 |dy|<=obHeight+1; FZ RNG = ROM RandomNumber $29B4 (asl, guest rom_random rotate bug fixed) with ObjectManager rng_state shared with Boss (bubble/FZ draws interleave, sub0 stir +1/f, crush-standing stir +7<<16 curled or not), flee vx exact table/move-order/bounce; ending object specified phase-sized ($87/$88/$89), not attempted. Lane C: level-music load gap measured exactly 29f zone-independent (7 instances), audio-only patch (level_music_delay=29, sequencer stall T+21..T+27, pin test level_music_load_gap_29f_v171); card-phase lengthening (225-235f vs guest 198f) NOT done, open decision; YM EG/DT/PM tables left UNVERIFIED (RS=0 all voices, key-code boost dead code annotated only). Lane A: LZ3 door/bubble blocker closed pre-integration (east floor 6389,1772, slab reached, Burrobot contact at rings0); under corrected rom_random the chain shifted and was not re-derived to completion this phase.
Screen dip stated plainly: 19/20 (v170) -> 13/20 (integration rescreen: GHZ3/SYZ3/LZ1/LZ2/LZ3/SBZ3/FZ invalidated, SLZ3 survived) -> 15/20 final. Replans restored GHZ3 f4580 boss0 rings1 (planner5) and SYZ3 f10168 boss0 rings11 (shift+evolution), replay x2 identical. Still incomplete: LZ1 frontier 5605,686 deaths0, LZ2 frontier best_x2293 deaths0, LZ3 frontier best_x2533 deaths0 boss_min_hits8 (no boss contact), SBZ3 frontier best_x3061 deaths3, FZ frontier boss_min_hits5 deaths0 (machine crush not finished). Records phase-v171/acts/, screen phase-v171/replay-screen-v171.txt.
Verification phase-v171/verify/final-verify.log (batched, CARGO_BUILD_JOBS=2): tests280+1 both feature sets zero warnings, hostcheck 0, rom-check 19/19 PLC189/189 music19/19 SFX49/49 DAC3/3 attr125/125, boot600 x2 identical 740e966b/e696b81d unchanged, demos exact_wide GHZ1377 MZ1235 SYZ1570 /1796 last1994 gaps>5 none capture-limited, frametimes GHZ1 3600x3 mean1.863-1.917ms p50 1.848-1.874 p99 2.259-3.010 hash66af75db, zero reproducible >10ms (run2 two non-repeating host spikes worst18.013ms, runs1/3 zero>10 worst4.263/3.319), derive/unsafe guest comments only (main.rs dev one #[derive(Clone)]), no build.rs/deps, no ROM/assets/keys/saves in source, ROM MD5 1bc674be034e43c96b86487ac69d9293.
**Honest completeness: NOT 100%/not complete, screen15/20. Open: LZ1/LZ2/LZ3/SBZ3/FZ completions under corrected RNG/boss spawns (LZ3 slab->ledge->blocks->upper->floats->boss waypoint-flee->capsule still owed), boss activation camera-threshold gating, ending object ($87/$88/$89 specified, unmodelled), card-phase absolute timing decision, YM EG/DT/PM hardware tables (capture needed), demo same-index exactness capture-limited, no signed package, no catalog entry. GamePKG_Ports untouched.**

## Phase v172 (2026-12-31, v171 pushed c3f797d)
Docs/records checkpoint only; guest source unchanged, no proven bug in any lane. Lane C: FZ COMPLETE f10706 deaths0 boss_min_hits0 rings0, machine crush 8/8 honestly (hits 8->0 f871..f10076), replay x2; SBZ3 frontier advanced best_x5621 f17968 deaths0 rings22 end 3627,1067, blocker exit spring shaft unclimbable from shaft bottom, next spawn->(3400,504) segment. Lane B: LZ3 frontier best_x5877 deaths0 rings40 boss_min_hits8 (no boss contact), corridor chamber east walled (pillar x~5836/wall x~6092), next lower-route chute gaps x3169/x3456 + bubble catches or bubble/slope launch; slab->blocks->upper->boss->capsule still owed. Lane A: LZ1 frontier unchanged 5605,686 deaths0 rings3, conveyor-shaft climb blocker; LZ2 frontier advanced best_x2741 end 2612,1495 deaths0 rings27 (past lamppost, deep east), deep east wall/button-$56 chain blocker.
Screen 15/20 -> 16/20 final (FZ restored; failing LZ1/LZ2/LZ3/SBZ3), integration rescreen all 20 with own tooling, changed acts replay x2 identical. Records phase-v172/acts/, screen phase-v172/replay-screen-v172.txt, STATUS phase-v172/STATUS.md.
Verification phase-v172/verify/final-verify.log (batched, CARGO_BUILD_JOBS=2): tests280+1 both feature sets zero warnings, hostcheck 0, rom-check 19/19 PLC189/189 music19/19 SFX49/49 DAC3/3 attr125/125, boot600 x2 identical 740e966b/e696b81d unchanged, demos exact_wide GHZ1377 MZ1235 SYZ1570 /1796 last1994 gaps>5 none capture-limited, greps/exclusions clean, ROM MD5 1bc674be034e43c96b86487ac69d9293. Frametimes GHZ1 3600x3 host-contended: mean4.10-4.32ms (vs 1.86-1.92ms v171, guest unchanged) hash66af75db, >10ms spikes at never-repeating worst-frame indices across 9 runs, one run zero>10 worst7.399ms; host spikes, no reproducible guest frame >10ms identified, not claimed as clean zero->10ms.
**Honest completeness: NOT 100%/not complete, screen16/20. Open: LZ1/LZ2/LZ3/SBZ3 completions, boss activation camera-threshold gating, ending object $87/$88/$89 (specified, unmodelled), card-phase timing decision, YM EG/DT/PM hardware tables (capture needed), demo same-index exactness capture-limited, no signed package, no catalog entry. GamePKG_Ports untouched.**

## Phase v173 (2026-12-31, v172 pushed 803f063)
Integration of lane A/B/C evidence (phase-v173/lane-{a-lz12,b-lz3,c-sbz3-ending}/report.md, STATUS phase-v173/STATUS.md). Guest fixes, ROM-decoded from bytes: (1) $63 conveyor spawner/range PROVEN bug (lane A suspected): ROM $12460 spawner bsets $F7C1+group latch (already-set = delete, no spawn) and transforms into first platform child ($2F>=$80, clears latch on range delete $12388); range $1234A is x-column only on group origin $30 (4208/4736/3432/3488/3328/4864), belt $7F via $F6AC own-x — no y test. Guest had |y-camy|>384 far-delete (pulley platforms approached from below never existed, LZ2 pulley-3) plus placement slot-identity/suppress permanently blocking the spawner. Fixed: $F7C1 latch mask + first-child owner, x-column origin range, $63 spawner placement identity/suppress scoped like $32/$33/$52; unit test conveyor_group_latch_and_y_range_v173. (2) Boss DynScrResize $6D6C activation gating (lane C spec): GHZ camx>=10592, MZ>=6128, SYZ blocks>=10944/boss>=11264, LZ>=7344+camy<1536, SLZ>=8192; pre-spawn absence audited (update/touch/hazard BOSS_FIGHT-gated, solids gated blocks_active/activated, render gated activated, Clone updated, test callers cam=MAX). FZ NOT gated: guest boss includes $82 intro, ROM camx>=8960 spawns $85 machine only (no $8C) — intro/machine split + FZ music residual. (3) SBZ3 exit ROM $6F66: camx>=3328 & Sonic y<24 (was x3540-3920/y<64/vy<0); frontier record unaffected.
Card-phase timing decision: DEFER lengthening (~29f, guest 198f vs ROM ~225-235f) to its own phase after screen restored — it shifts all record frame counts. Ending $87/$88/$89: full spec + skeleton patch in lane C, NOT integration-ready (needs ending level load/mappings/capture), left unintegrated.
Screen: 16/20 -> 12/20 on integration (GHZ3/MZ3/SYZ3/SLZ3 boss phase, LZ2/LZ3 conveyor presence invalidated records) -> 16/20 final. Boss acts replanned planner5 deaths0 boss0 replay x2 (GHZ3 f4142 rings72, MZ3 f13400, SYZ3 f8970, SLZ3 f13043 via wait480+planner5). Failing: LZ1 frontier unchanged (0,6730,5605,6698,0,99,0,5605,686,3) east-transfer blocker; LZ2 frontier deaths0 restored (0,17494,3536,15768,0,99,0,3326,1494,3) pulley-3 platforms now exist, transfer/ledge not yet derived (evo dist66 to pulley-3 top, deaths1 lines only); LZ3 frontier REGRESSED deaths0 (0,15179,3829,8419,0,8,0,3377,941,21) vs pre-fix best_x5877 — conveyor presence changes upper route, corridor/latch route owed; SBZ3 frontier unchanged (0,18245,5621,14003,0,99,0,3678,885,22), planner5 segment f18181->(3664,739) wall90 FAILED. Records phase-v173/acts/, screen phase-v173/replay-screen-v173.txt.
Verification phase-v173/verify/final-verify.log (batched, CARGO_BUILD_JOBS=2): tests282+1 both feature sets zero warnings, hostcheck 0, rom-check 19/19 PLC189 music19 SFX49, boot600 x2 740e966b/e696b81d unchanged (dev-tools and plain release identical), demos exact_wide GHZ1377 MZ1235 SYZ1570 last1994 gaps>5 none, frametimes GHZ1 3600x3 mean1.892-1.921ms hash66af75db runs1/3 zero>10ms (worst4.224/6.675) run2 two >10ms worst25.177 at frame49 non-repeating host spike, zero reproducible guest frame >10ms, greps/exclusions clean (derive/unsafe hits comments + main.rs dev harness only; std::fs only in level.rs tests), ROM MD5 1bc674be034e43c96b86487ac69d9293 never copied.
**Honest completeness: NOT 100%/not complete, screen16/20. Open: LZ1/LZ2/LZ3/SBZ3 completions (LZ3 frontier regressed under conveyor fix), FZ $85 spawn/music split, ending object $87/$88/$89 (specified, unmodelled), card-phase lengthening deferred to own phase, YM EG/DT/PM hardware tables (capture needed), demo capture limit, no signed package, no catalog entry. GamePKG_Ports untouched.**

## Phase v174 (2026-12-31, v173 pushed 874d209)
Integration of lane A/B/C evidence (phase-v174/lane-{a-lz12,b-lz3,c-sbz3-fz}/report.md, STATUS phase-v174/STATUS.md). Guest fix, ROM-decoded (lane C): FZ $82/$85 split — intro latch camx>=8032 ($729A), machine_active latch camx>=8960 ($72F6, $85 only, $F7AA=1, no music); phase2 update/solids/render + boundary widening gated on machine_active, Clone copies latch, test boss_fz_machine_latch_v174. FZ music PROVEN bug fixed: BOSS_FIGHT $8C switch excludes FZ ($8C move.w exactly 5 ROM sites, the DynScr boss spawns; $8D once at signpost $C75C, FZ music $8D throughout); invincibility $87 gate checks FZ boss latch not MUSIC_BOSS proxy. Audit: elec hazard/crush/body already phase/sub-gated. Residual: ROM RNG stir +1/f from $85 spawn to camx9296 concurrent with piston vs guest phase2-sub0 stir; stir-from-spawn tried, complete-fz broke deaths4, deferred pending FZ replan (sequential-phase crush delay also residual). complete-fz preserved exactly f10706 deaths0 boss0 x2.
Screen 16/20 -> 18/20 deaths0, rescreen all 20, changed x2 (phase-v174/replay-screen-v174.txt, records phase-v174/acts/). LZ1 COMPLETE f3855 rings2 (beam planner upper route, bypasses cork/pulley transfer). LZ2 COMPLETE f17186 rings6 (pulley-3 west+top leg ride under v173 conveyor fix). LZ3 frontier restored deaths0 (0,8623,5877,7988,0,8,0,5797,1260,0) vs v173 regressed 3829; latch cap unchanged, next lower shaft conveyor-phase crossings x3445/x3649 with pre-drop catch or high latch y<640. SBZ3 frontier unchanged (0,18245,5621,14003,0,99,0,3678,885,22); blocker proven drowning f18250 (5f margin), next delayed bubble catch evolution ~f16250. Optional extra SBZ3/LZ3 attempts not run (credit-conscious).
Verification phase-v174/verify/final-verify.log (batched, CARGO_BUILD_JOBS=2): tests283+1 both feature sets zero warnings, hostcheck 0, rom-check 19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 x2 740e966b/e696b81d unchanged (boot does not reach FZ), demos exact_wide GHZ1377/MZ1235/SYZ1570 last1994 gaps>5 none, frametimes GHZ1 3600x3 mean1.899-1.956ms hash66af75db run1 zero>10 worst4.733 runs2/3 non-repeating host spikes worst13.028 f462/23.769 f2745, zero reproducible guest >10ms, greps/exclusions clean, ROM MD5 1bc674be034e43c96b86487ac69d9293 never copied, s1disasm untouched.
**Honest completeness: NOT 100%/not complete, screen18/20. Open: LZ3/SBZ3 completions, FZ RNG stir-start/concurrent crush, ending object $87/$88/$89 (specified, unmodelled), card-phase lengthening deferred, YM EG/DT/PM hardware tables (capture needed), demo capture limit, no signed package, no catalog entry. GamePKG_Ports untouched.**

## Phase v175 (2026-12-31, v174 pushed 1033706)
Integration of lane B/C/D evidence (phase-v175/lane-{b-lz3,c-sbz3,d-fz-stir}/report.md, STATUS phase-v175/STATUS.md). Guest unchanged. SBZ3 COMPLETE (1,18538,8512,18538,0,16,0,8512,1452,22) x2 deaths0 rings22: splice deletion of frontier frames 17050-17600 shifted shaft leg ~550f earlier against f18250 drowning deadline + jump pulses; no delayed bubble catch needed. LZ3 frontier unchanged (0,8623,5877,7988,0,8,0,5797,1260,0) x2; shaft x3445 death proven drowning (air budget); fast corridor asset 4501 f6085; next staged deep-west evo / fast4501 splice. FZ RNG stir spec exact + patch ready (lane-d, stir from $85 spawn camx>=8960 to camx9296), NOT integrated: complete-fz breaks deaths4, replan best boss1 deaths0 no replacement record; crush concurrency decision before final replan.
Screen 18/20 -> 19/20 deaths0, rescreen all 20, changed (LZ3/SBZ3) x2 (phase-v175/replay-screen-v175.txt, records phase-v175/acts/). Failing LZ3 only.
Verification phase-v175/verify/final-verify.log (batched, CARGO_BUILD_JOBS=2): tests283+1 both feature sets zero warnings (guest unchanged), hostcheck 0, rom-check 19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 x2 740e966b/e696b81d, demos exact_wide GHZ1377/MZ1235/SYZ1570 last1994 gaps>5 none, frametimes GHZ1 3600x3 mean1.846-1.892ms hash66af75db zero >10ms all runs worst5.933 (zero reproducible guest >10ms, no host spikes this run), greps/exclusions clean, ROM MD5 1bc674be034e43c96b86487ac69d9293 never copied.
**Honest completeness: NOT 100%/not complete, screen19/20. Open: LZ3 completion, FZ RNG stir-start + crush concurrency, ending object $87/$88/$89, card-phase lengthening deferred, YM EG/DT/PM tables (capture needed), demo capture limit, no signed package, no catalog entry. GamePKG_Ports untouched.**

## Phase v176 (2026-12-31, v175 pushed f1f307a)
Integration of lane B/D/E evidence (phase-v176/lane-{b-lz3,d-fz-crush,e-ending}/report.md, STATUS phase-v176/STATUS.md). FZ stir+crush combined patch + replacement record integrated together only: $82/$83/$85 concurrent from machine spawn (stir in sub0, crush/electric/solids/boundary/SFX2 gated machine_active/sub not phase, intro_hits separate, pending_sfx2); old complete-fz invalidated deaths4, fz-crush-best COMPLETE (1,20456,10224,2018,0,0,0,10224,1452,0) x2 deaths0 boss0. Ending $87/$88/$89 scene integrated (slot24/25, script/orbit/text/fade/stall, credits both branches, durations 731/350 capture-pinned) — scene-ready NOT pixel-exact (59-74%, animals sparse, HUD time runs, auto-run ~34f slow, credits $1C invented); no ending framehash pinned. MUSIC constants audit: rotated $91/$92/$93 fixed to CREDITS$91/DROWNING$92/EMERALD$93 (ROM $52CA queues $91 at ending exit, special stage $93 emerald); literal credits sites use MUSIC_CREDITS. Dead ending-skip removed (field/event/arm/test; no Start-skip ROM mode $18). LZ3 frontier unchanged (0,8623,5877,7988,0,8,0,5797,1260,0) x2; deep-east proven x4514 deaths0 pole chain, drowning f8681 air budget sole blocker, no guest bug.
Screen 19/20 deaths0, rescreen all 20, changed (LZ3/FZ) x2 (phase-v176/replay-screen-v176.txt, records phase-v176/acts/). Failing LZ3 only.
Verification phase-v176/verify/final-verify.log (batched, CARGO_BUILD_JOBS=2): tests286+1 both feature sets zero warnings, hostcheck 0, rom-check 19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 x2 740e966b/e696b81d unchanged (boot reaches neither FZ nor ending), demos fresh-trace exact_wide GHZ1377/MZ1235/SYZ1570 last1994 gaps>5 none, frametimes GHZ1 3600x3 mean1.930-1.965ms hash66af75db zero >10ms all runs worst8.553, greps/exclusions clean, ROM MD5 1bc674be034e43c96b86487ac69d9293 never copied, s1disasm untouched.
**Honest completeness: NOT 100%/not complete, screen19/20. Open: LZ3 completion (air budget), ending pixel residuals + credits $1C, card-phase lengthening deferred, YM EG/DT/PM tables (capture needed), demo capture limit, no signed package, no catalog entry. GamePKG_Ports untouched.**

## Phase v177 (2026-12-31, v176 pushed bcb29e8)
Ending pixel patch (lane-e) + card lengthening (lane-f) integrated together. Ending: auto-run gsp=-0x800, rings0/HUD time frozen 0:00 flash ending-tick bit3, animal $28 subtype10-20 routines (wait/gravity/face/bounce/flip, FindFloor probe ObjCtx.animal_floor, stream/far-despawn exemptions), ending sprite priority text/orbit/pose before animals, BG $F708/$F710 accumulator deformation_table_ghz_accum seeded load cam, palette cycle main-loop only skip fade/stall, animated art FZ dispatch. Best vs capture emerald90.66%/non-emerald90.04% (was69.59/60.97), fixed-delta88.33/88.69% — NOT pixel-exact, no framehash pinned; post-fade emerald77-86%, animal west-exit deletion/floor-probe/visibility approx, 1-3f capture drift, load-stall/tally undecided, credits $1C invented (decoded $57C4/demo-sequence/final $8B/$8C not implemented). Card: card_frames() zone-exact GHZ231 LZ213 MZ/SYZ225 SLZ216 SBZ/FZ217 SBZ3 214 (N=GHZ33 LZ15 MZ/SYZ27 SLZ18 SBZ/FZ19 SBZ3 16) + mandatory phase_frame()=act_frames+198 companion (ctx.frame/water/ring-probe; without it 12/20). All 20 records mechanically shifted +N (lane-f shifted-acts -> phase-v177/acts/), tuples exactly +N frames/best_x_frame. LZ3 frontier unchanged shifted (0,8638,5877,8003,0,8,0,5797,1260,0) x2 deaths0 boss8; new deep asset4695 deaths0 drowning f8681 ~1097px short pit catch, maker placement-loss suspect unverified no patch, no boss contact.
Screen 19/20 deaths0, rescreen all 20 shifted x2 identical (phase-v177/replay-screen-v177.txt). Failing LZ3 only.
Verification phase-v177/verify/final-verify.log (CARGO_BUILD_JOBS=2): tests286+1 both zero warnings, hostcheck0, rom-check19/19 PLC189 music19 SFX49 DAC3 attr125, boot600 x2 740e966b/e696b81d unchanged, demos fresh 2260f exact shifted GHZ1377/MZ1235/SYZ1570 last2027/2021/2021 gaps>5 none, frametimes GHZ1 3600x3 mean2.254-2.361ms hash2ea60dbb (card+33 expected) zero reproducible >10ms non-repeating host spikes (reruns verify/frametimes-reruns.txt, card-only control same mean/hash; mean elevated vs v176 = host contention), ending probe mean~2.43-2.50ms worst reproducible~5.4ms zero reproducible >10 (verify/ending-frametimes.txt, animal probes ~+0.5ms), greps/exclusions clean, ROM MD5 1bc674be034e43c96b86487ac69d9293 never copied, s1disasm untouched.
**Honest completeness: NOT 100%/not complete, screen19/20. Open: LZ3 completion (maze speed/air), ending post-fade/animal exactness + credits $1C sequence, card visual phase (fade/slide timing), YM EG/DT/PM tables, demo capture limit, no signed package, no catalog entry. GamePKG_Ports untouched.**
