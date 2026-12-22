# Dedicated port instructions

Read WORKSPACE.md before edits. Preserve unrelated work and private evidence. This is the dedicated Genesis port development repository, not the shared catalog checkout or GamePKG app.

Game code must be dependency-free and use GamePKG-owned system, window, graphics, controller, audio, filesystem and network services. Maintain source and object admission and confinement. Shared host implementations belong in GamePKG. Do not bypass enforcement or introduce proprietary code or assets.

Do not publish ROMs, extracted assets, private evidence, signing keys or player saves. Run relevant checks locally. Do not claim playable status before verified native builds and runtime tests. Push or release only when requested.

New commits use SirDorksAlot <3157739+SirDorksAlot@users.noreply.github.com>.
