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

## Status (2026-12-22)

Verified against reference emulator captures (MAME `genesis`
NTSC) and by deterministic tests — not by hashes alone:

- Sega screen, Sonic Team Presents, title, Green Hill, and
  special-stage pinned frames: **100.0000% pixel-exact**.
- Special-stage attract demo: capture-exact (GOAL frame, ring
  count, exit frame).
- Real ROM data bound end-to-end: 19/19 levels, 189/189 PLC
  art entries, 19/19 songs, 49/49 SFX.
- Acts completed in-act by the dev autopilot (no cheats,
  replay-verified): GHZ1/2/3, MZ1/3, SYZ1/2, SBZ3, Final Zone
  with ending; giant-ring special-stage entry with emerald won
  proven in-act (SYZ2). Bosses beaten in-act: GHZ3, MZ3, FZ
  (all six beaten in disclosed arena warp drives).
- Frame times on real levels: mean ~1.9 ms, zero reproducible
  frames over 10 ms — solid 60 fps. Host Vulkan `draw_image`
  present (scale 1–4) is the accelerated path; SIMD chant
  mixing is hash-identical.
- 166 lib + 1 bin tests pass; host check 0 errors.

**Not complete.** Level attract demos do not yet sync
full-length (GHZ divergence pf1974, MZ pf728, SYZ pf896 of
pf1994); several acts are not yet autopilot-completed in-act
and some earlier playthrough records no longer reproduce
after guest object-behaviour fixes (see PLAN.md); no signed
package has been built and there is no catalog entry yet.
See [PLAN.md](PLAN.md) for the full phase record, exact
blockers, and honest completeness statement.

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
