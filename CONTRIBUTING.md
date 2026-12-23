# Contributing to Pingcardia

**English** · [Bahasa Indonesia](CONTRIBUTING.id.md)

Thank you for helping. You do not need to be a Rust expert: bug reports, translations, and better wording matter as much as code.

## Ways to help

- **Report a bug.** Open an issue with what you did, what you expected, and what happened, plus your Windows version.
- **Test what we could not.** Wi-Fi signal reading and IPv6 on real networks still need testers.
- **Improve or add a language.** English and Indonesian texts sit side by side in the code, as in `t!("Save", "Simpan")`.
  Better wording is an easy first change. For a new language, open an issue first, since the macros need extending.
- **Improve the diagnosis.** If Pingcardia reached the wrong conclusion, describe the path and the loss per hop.

> **Protect your privacy.** Reports, screenshots, and `pingcardia.db` contain your addresses, device names, and ISP.
> Remove them first, or reproduce the problem with `--demo`.

## Set up

Follow [Build](README.md#build) once. If `cargo` cannot find `gcc` or `windres`, open a new terminal. Then, day to day:

| Command | Use |
|---|---|
| `cargo run -- --demo` | Open the app with sample data, no network traffic |
| `cargo run` | Open the app for real |
| `cargo test` | Run all tests |
| `cargo clippy --all-targets` | Check for common mistakes |
| `cargo run -- --demo --shot shot.png 6 0` | Save a screenshot after 6 seconds without showing a window |
| `cargo run -- --demo --lang id` | Force a language: `en`, `id`, or `ask` for the first-launch question |
| `cargo run -- --check example.com 20 --data test-data` | Measure for 20 seconds in the terminal |

Use `build.ps1` for any executable you share. A plain `cargo build --release` stores your Windows user name in the file.

## Where things are

| File | Contents |
|---|---|
| `src/probe/icmp.rs`, `src/probe/tcp.rs` | Sending probes and timing replies |
| `src/engine.rs` | Scheduling, route discovery, outage and route events |
| `src/stats.rs` | Statistics and in-memory storage |
| `src/diagnose.rs`, `src/view.rs` | Turning measurements into a verdict |
| `src/names.rs`, `src/link.rs` | Device names, network owners, this PC's connection |
| `src/store.rs`, `src/report.rs` | SQLite history, HTML and CSV export |
| `src/ui/` | Interface and charts |
| `src/ui/panels.rs` | Settings, About, and dialog windows |
| `src/install.rs`, `src/ui/remove.rs` | Installs, updates, and removes Pingcardia in Windows |
| `src/about.rs` | About window and update check (reads `version` in `Cargo.toml` on `main`, so raise it with each release) |
| `src/speed.rs`, `src/http.rs` | Speed test, and HTTPS through Windows |
| `src/lang.rs` | Languages and region detection |
| `src/demo.rs` | Sample data |

New to the code? Read `src/diagnose.rs` first. It is plain logic without Windows calls, and its tests read like examples.

## Sending a change

1. Fork the repository and create a branch.
2. Keep each pull request to one topic. For large changes, open an issue first.
3. Add a test when you change behaviour, especially in the diagnosis.
4. Make sure `cargo test` and `cargo clippy --all-targets` pass without warnings.
5. Describe what changed and why. Add a `--demo` screenshot for visual changes.

House rules:

- Every `unsafe` block needs a `// SAFETY:` comment.
- Use documentation addresses in tests and examples: `192.0.2.x`, `198.51.100.x`, `203.0.113.x`, `example.com`.
- Write every interface text in both languages with `t!` or `tf!`. Keep it short and free of jargon.
- Code comments are in Indonesian for now. English comments are fine too.
- When you change `README.md`, update `README.id.md` as well, or say in the pull request that it needs translating.

Please be kind and patient with each other. By contributing, you agree that your work is released under the [MIT License](LICENSE).
