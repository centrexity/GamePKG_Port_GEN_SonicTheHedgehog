# GEN - Sonic the Hedgehog — package recipe

GamePKG native-services recipe for the Sonic the Hedgehog
(Genesis, 1991) port: `manifest.toml` (package ID
`com.gamepkg.sonic-the-hedgehog`, ROM entry
`sonic1_usa_europe`) and `source/`, the dependency-free Rust
guest plus the `sonic-dev` development harness.

Development status: not complete, no signed package, no
catalog entry. See the repository root `README.md` and
`PLAN.md` for the verified state and remaining blockers.
No original game data is included; the player supplies
their own REV00 ROM, read at runtime through the ROM grant.
