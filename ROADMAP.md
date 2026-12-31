# Roadmap

This file tracks the checks that ECHO 2.1.1 still needs. Each open check needs a person or a physical device, so CI cannot run it. When a check is done, record the date, the device and the result under it, then move it to the verified list.

## Verified

| Area | Evidence |
|:---|:---|
| Tests on Linux, Windows and macOS | Unit, integration, concurrency, regression and browser tests pass on Ubuntu 24.04, Windows 2025 and macOS 15 in the [CI run of 2.1.0](https://github.com/BFG508/ECHO/actions/runs/52864666040) |
| Reproducible client | The three systems build byte-identical client files in the same run |
| Code quality | Formatting, Clippy and `cargo doc` give no warnings, and `tsc` gives no errors |
| Dependencies | `cargo deny`, `cargo machete` and `npm audit` report no findings. `cargo geiger` finds no `unsafe` code in `echo-server` |
| Browsers | Every browser test passes in Chromium, Firefox and WebKit, and fails on any console error, warning or security policy violation. The served JavaScript uses no syntax newer than the browsers in the README |
| Automated accessibility | axe finds no WCAG 2.2 AA violation on any screen, in light and dark, at 320 and 1280 pixels |
| Performance | Lighthouse gives 99 for performance and 100 for the other three categories on mobile, and 100 for all four on desktop |
| Container on x86-64 and ARM64 | CI builds the image natively on x86-64 and ARM64 runners, first in [this run](https://github.com/BFG508/ECHO/actions/runs/52943813605). On both, the container passes its health check and cleanup, keeps echoes across a restart, burns a one-time echo once and serves the same client as a local build |

## Open

### Screen reader pass

Automated checks confirm that every control has a name. They cannot confirm that a person hears the right thing in the right order.

Follow the [manual accessibility pass](docs/TESTING.md#manual-accessibility-pass) through the create, share and reveal flows, including a wrong passphrase. Use NVDA with Firefox or Narrator with Edge on Windows, VoiceOver with Safari on an iPhone or a Mac, and TalkBack with Chrome on Android.

The check is done when at least one Windows and one mobile screen reader announce every step of the checklist correctly. Each problem found gets its own issue.

### Argon2id on a low-end phone

The browser hashes a passphrase with Argon2id, using 64 MiB of memory and 3 passes. On a desktop this takes about one second. CPU throttling in a desktop browser does not reproduce the memory and heat limits of a cheap phone.

On a physical Android phone with 2 GB of RAM or less, open an echo that has a passphrase. Time from pressing "Reveal echo" to seeing the message, three times.

The check is done when the device, the browser and the three times are recorded here, and the tab did not crash or reload.

### ARM64 single-board computer

CI covers ARM64 Linux on server hardware. A Raspberry Pi 4 or 5 has less memory and slower storage, and people are likely to self-host ECHO on one.

Run `docker compose up --build` on the device, then the checks of the "Container image" job in [.github/workflows/ci.yml](.github/workflows/ci.yml).

The check is done when the model, its memory, the build time and the results are recorded here.
