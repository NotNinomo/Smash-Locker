# Smash Locker

Smash Locker is a Windows mod manager for [OpenSmash-Ultimate](https://github.com/OpenSmash-Ultimate/OpenSmash-Ultimate). Review a batch of downloads, choose costume slots, inspect clashes and test mods in a match before playing.

## What you can do

- Drop multiple archives into the window or paste GameBanana links. Review the proposed installs together.
- Preview costumes in 3D, move or swap slots, and choose which parts of a mod to keep.
- See which mod wins a conflict, undo edits, save presets and share mod lists.
- Run hidden test matches and inspect screenshots. If a set fails repeatedly, narrow down which mods trigger the failure.

A file check can flag missing or damaged files. A passing match means the tested combination ran through that match. Visual glitches, other stages and untested costumes can still have problems.

## Getting started

Use a working Windows installation of OpenSmash-Ultimate and WebView2. Smash Locker reads portraits and models from your installation. This repository contains no game, saves or mod packs.

Close the game before changing mods. Back up your mods and saves before first use. Open **Smash Locker.exe** and select the OpenSmash folder if prompted. Check the proposed slots and conflicts before installing. **Play** applies the selected mods and starts OpenSmash with your normal account.

Smash Locker shares `mods/mods.json` with OpenSmash. Avoid editing mods in both managers at once. The hidden `mods/.locker` folder stores originals, undo history, downloads, test data and caches. Keep it with your installation. Test folders may contain junctions to game files, so avoid recursive cleanup tools.

## Build from source

Use a short checkout path on Windows. Install Rust stable with the MSVC toolchain, Visual Studio C++ Build Tools, Node.js 24, Python 3 and Git for Windows. Run these commands from the repository root in Git Bash.

```bash
npm --prefix ui ci
npm --prefix ui run check
cargo test --locked -p locker-core
bash dev/release.sh
```

The release script embeds the UI and writes `dist/Smash Locker.exe`. Debug builds use the Vite server on port 5199. The engine tests above require no game files.

For development, point `LOCKER_GAME_ROOT` at a disposable test installation before starting a debug build. Never run integration tests against your playing installation. The scripts in `dev/` use `LOCKER_REAL` as the source and `LOCKER_DEV` as the disposable destination. The end-to-end script rebuilds that destination and requires Pillow. Review `dev/devtree.py` before using it.

## Project layout

| Directory | Purpose |
| --- | --- |
| `core/` | Rust engine, archive handling, checks, test matches and command-line tools |
| `app/` | Tauri 2 desktop shell |
| `ui/` | Svelte 5, TypeScript and three.js interface |
| `helper/` | Python helper for reading local game files |
| `dev/` | Development, test and release scripts |

## License

Smash Locker is distributed under [GPL-3.0-or-later](LICENSE). It builds on OpenSmash-Ultimate and uses [GameBanana](https://gamebanana.com/games/6498) for mod discovery. This is an independent project.
