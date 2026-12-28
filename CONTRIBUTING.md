# Contributing

Issues and pull requests are welcome. Contributions are licensed under
GPL-3.0-or-later.

Before opening a pull request, run what CI checks (Docker is needed for the
tests, and OpenSSL for the `webauthn` feature):

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo nextest run --all-features
cargo test --doc --all-features
```

- Add tests for new behaviour, including what another tenant must not be able to do.
- Never change a released migration; add a new one.
- Document public items and add a line to `CHANGELOG.md`.
