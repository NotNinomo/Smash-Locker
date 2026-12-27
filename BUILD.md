# Build from source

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

