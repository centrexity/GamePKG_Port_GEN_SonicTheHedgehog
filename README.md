# GEN - Sonic the Hedgehog

**Development port — not complete, no signed package, no catalog entry.**

[GamePKG host](https://github.com/centrexity/GamePKG) · [All ports](https://github.com/centrexity/GamePKG_Ports) · [Package source](sonic-the-hedgehog/)

| Platform | Package ID |
| --- | --- |
| GEN | `com.gamepkg.sonic-the-hedgehog` |

100% Rust, native (no emulation) reimplementation of Sonic the
Hedgehog (Sega Genesis / Mega Drive, 1991) for GamePKG, using
only the compatibility/native-services layer. You supply your
own Sonic the Hedgehog (USA, Europe) REV00 ROM (512 KiB); no
original game data, code, or assets are included. The guest
reads game data from your ROM at runtime through the ROM grant.

## Status (2026-12-23)

Verified against reference emulator captures (MAME `genesis`
NTSC), ROM evidence, deterministic tests, and replay-verified
playthrough records — not by hashes alone:

- Sega screen, Sonic Team Presents, title, Green Hill, and
  special-stage pinned frames: **100.0000% pixel-exact**.
- Special-stage attract demo: capture-exact (GOAL frame 1365,
  44 rings, exit frame 1463).
- Real ROM data bound end-to-end: 19/19 levels, 189/189 PLC
  art entries, 19/19 songs, 49/49 SFX, DAC samples 3/3.
- **19/19 acts completed in-act** by the dev autopilot (pad
  bits only, deaths 0, no cheats/warps, replay-verified):
  GHZ1/2/3, MZ1/2/3, SYZ1/2/3, LZ1, LZ2, LZ3, SLZ1/2/3,
  SBZ1, SBZ2, SBZ3, Final Zone. Giant-ring special-stage entry
  with emerald won and the ending are proven in-act.
  Bosses hit to 0 in-act: GHZ3, MZ3, SYZ3, SLZ3, Final
  Zone; the LZ3 boss
  auto-defeats on its fight timer. (Phase v11 fixed the
  ROM SolidObject standing span d1 = width+11 for
  $30/$31/$32/$6B — capture-proven on the SBZ3 door,
  eliminating the disproven ceiling route — completed
  MZ1, and replanned SYZ3/LZ3/SBZ2; LZ1/LZ2 records were
  invalidated and not yet recovered.)
- Remaining object behaviours implemented with ROM evidence,
  including the SBZ wheel/orbit/conveyor/orb/door/flame/spark/
  waypoint platforms, lava geyser, shield/invincibility stars,
  MZ platform/block, and the ROM teleporter tube transport.
- Frame times on real levels are around 1.9 ms mean with zero
  reproducible frames over 10 ms in unloaded runs — solid
  60 fps. Host Vulkan `draw_image` present (scale 1–4) is the
  accelerated path; SIMD chant mixing is hash-identical. GPU
  shader ops were rejected: they need a signed shader pipeline
  and risk pixel identity for no benefit at this frame time.
- 182 lib + 1 bin tests pass; host check 0 errors.

**Not complete overall.** 19/19 acts are autopilot-completed
in-act on the current guest. Phase v13 fixed object
spawning to x-column only (capture-proven; the old
cam_y window kept LZ2 conveyor platforms from
spawning), which invalidated SYZ1/2/3, LZ1, SLZ3,
SBZ2 and SBZ3 records; SYZ1/2/3, LZ1 and LZ2 were
replanned and recovered, and phase v14 (dev-planner
only, no guest change) completed SLZ3 (boss to 0),
SBZ2 and SBZ3. Phase v15 fixed the $6F waypoint-platform
spawner group decode (every $80-$85 spawner had decoded as
group 0, so SBZ1 group-4/5 chains never spawned at the
gate) and implemented the $33 pushable block (ROM $BED2;
was static scenery), then completed SBZ1 in-act
(7718 frames, deaths 0, signpost, replay-verified).
Phase v17 audited the MZ2 intended route from scratch:
the gate-east search was the wrong direction — the route
heads west from the button shaft, pushes blocks into
lava, drops through the pit floor gap, and runs east
along the bottom corridor under the gate. It fixed the
$46/$51 side-hit width double-count (MAME pin dx27 vs
guest dx38) and the $33 pushing stall (1px/~9f instead
of ROM 1px/frame), then completed MZ2 in-act (4061
frames, deaths 0, signpost, replay-verified); the full
19-act + giant-ring screen passes deaths 0. The $33
lava-raft float/ride and $4E lava-wall chase remain
unmodelled. Level attract
demos do not yet sync full-length (first err>24: GHZ pf1911,
MZ pf1102, SYZ pf917 of pf1994). Some object details remain
approximations (exact React boxes for a few hazards, button
hold timing, $52 wall stop, $30 type-3 toggle, shield/star and
zone-art corners), and special-stage late background phase is
capture-lag-limited. No signed package has been built and
there is no catalog entry yet. See [PLAN.md](PLAN.md) for the
full phase record, exact blockers, and honest completeness
statement.

## Layout

- `sonic-the-hedgehog/` — the package recipe
  (`manifest.toml`, `source/` guest + `sonic-dev` harness).
- `PLAN.md` — architecture, phases, verification record.
- `WORKSPACE.md` / `AGENTS.md` — repository house rules.
- `LICENSE` — Apache-2.0 (port code). See
  `sonic-the-hedgehog/NOTICE` for trademark/reference notes.

## Build and test

```sh
cd sonic-the-hedgehog/source
cargo build --release
cargo test --release
./target/release/sonic-dev --frames 60
./target/release/sonic-dev --rom /path/to/sonic1.bin --frames 600 --framehash
./target/release/sonic-dev --rom /path/to/sonic1.bin --heavy --frametimes --frames 3600
```

Keyboard: arrows = D-pad, Z = A, X = B, C = C, Enter = Start.
Controller: D-pad/stick, A/B/X/Y, Start. Backtick toggles the
stats overlay. Alt+Enter fullscreen and Alt+F4 quit are host
window behavior in a package.

The repository's own documentation and original contributions
are Apache-2.0 unless otherwise specified. No rights to
third-party game code, assets, or trademarks are granted.
Sonic the Hedgehog is a trademark of SEGA.
