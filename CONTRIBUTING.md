# Contributing to Kage

Thanks for checking out **Kage**!

## Development setup

- Windows 10/11
- Rust stable toolchain (`rustup`)

```powershell
cargo test --workspace
cargo build --release
.\target\release\kage.exe
```

## Guidelines

- Keep PRs small and focused.
- Never commit personal data (`config.json`, IPs, tokens, SSH keys).
- Prefer zero unnecessary background CPU/RAM overhead (no Electron/WebView2 runtime).
- Run `cargo test --workspace` before opening a PR.
