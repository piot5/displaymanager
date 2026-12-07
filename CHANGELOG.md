# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- CI/CD pipeline with GitHub Actions (check, test, clippy, fmt, build-release on Windows/Linux)
- 37 new unit tests for `df_displmgr` (types/serialization) and `df_displmgr_info` (EDID types/errors)
- `Default` implementation for `DebugBackend` in `df_ddc`
- `--format` global CLI flag for JSON output (text/json modes)
- `--dry-run` flag implementation for DDC commands with validation output
- Public accessor methods on `DisplayDevice` for encapsulated DDC operations

### Fixed
- **The Linux build was broken end-to-end and had never been verified**:
  `cargo check --workspace --all-targets` now compiles the whole workspace
  on Linux for the first time (MSRV-incompatible lockfile, a missing bin
  target and never-compiled Linux backends were stacked on top of each other,
  masked because only Windows builds ever ran)
- `Cargo.lock` was lock file format v4, which the declared MSRV Cargo 1.75
  cannot parse (`lock file version 4 was found, ...`). Converted to v3
  (one-line header change, content identical)
- `crates/df_ddc/src/bin/ddc_mgr.rs` was declared as `[[bin]]` but never
  committed, making every `cargo build --workspace --all-targets` fail at
  target resolution (`can't find bin ddc_mgr at path ...`). Restored from
  the pre-repo archive and ported to the canonical
  `df_core::DisplayManagerError` and the encapsulated `DisplayDevice` API
  (no `.inner` access)
- `df_ddc` default-feature build: `probe_i2c_buses` referenced the optional
  `indicatif` crate unconditionally (E0433). It now takes an abstract
  progress callback (`Option<&(dyn Fn() + Send + Sync)>`), and parallel
  probing via `rayon::par_iter` is restored (the `rayon::prelude` import
  had been dead)
- `df_ddc::ddc_linux`: module-scoped `#![allow(unsafe_code)]` for the
  `i2c-dev` `libc::ioctl` calls (the crate-level `#![deny(unsafe_code)]`
  made the module uncompilable), `Ok(mut file)` borrow fix, and
  `LinuxBackend::open_device` is now `pub(crate)` so the retry tests can
  exercise error paths
- `df_displmgr_info`: `LinuxDdcBackend::detect_connector_bus_map` and
  `query_hardware_stats` were called by `backends/linux.rs` but never
  implemented on any branch. Both are now implemented on top of `ddcutil`:
  connector↔bus matching by EDID against `/sys/class/drm/*/edid`, and
  `getvcp`-based telemetry mapped into `DeepDdcStats`
- `df_displmgr` DRM probing API: `DisplayManagerError<(...)>` was used as a
  generic *return type* in `probe_drm_hardware`, `probe_all_drm_devices`
  and `probe_single_drm_device` (E0107); the bodies already produced
  `Ok`/`Err`, so the signatures are now
  `Result<(...), DisplayManagerError>`
- `MonitorNotFound(DisplayId)` vs `MonitorNotFound(String)` type mismatch in
  the `find_{drm,kde,udev}_output!` macros and their direct call sites
  (27 error sites, E0308)
- `displmgr_udev`: `Vec::new()` needed an explicit `Vec<UdevOutputState>`
  annotation (E0282)
- `basic_topology_demo` example now compiles on Linux: the Windows-only
  `force_*` re-exports are `#[cfg(target_os = "windows")]`-gated
- CI: `ci.yml` triggered on `main`, which does not exist (default branch is
  `master`), so lint/test/MSRV/coverage never ran on pushes; triggers are
  now `[master, main]`. Linux runners now install `libdrm-dev` and
  `libwayland-dev` wherever the workspace is built (lint, test matrix, MSRV,
  coverage, and the scheduled `test.yml` matrix)
- `df_displmgr_info` Linux enumerator returned `Err(EdidError::NotFound)`
  when no monitors were found, so every CLI command on headless Linux
  (CI runners, servers) failed with "Hardware scan failed". It now returns
  an empty vector like the Windows backend; the CLI reports "No monitors
  detected" and unknown-monitor commands correctly report "not found"
- CLI integration tests: `test_list_with_scan` and `test_list_with_output`
  raced over the shared `edid_dump.txt` in the process CWD (parallel test
  execution). File-producing tests now run the binary in private scratch
  directories under the system temp dir
- MSRV dependency resolution: `clap` was required as `^4.6.1`, but clap
  4.6.x needs edition2024 (cargo >= 1.85), so the Rust 1.75 matrix jobs
  failed while downloading `clap_derive`. The workspace now requires
  `clap ~4.5` (MSRV 1.74) and `displaymanager_cli` inherits the workspace
  dependency instead of pinning its own version. `Cargo.lock` was
  regenerated with `CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=fallback`
  so every pinned crate supports Rust 1.75; the CLI's unused direct
  `wayland-client`/`wayland-protocols`/`wayland-protocols-wlr`/`drm`
  dependencies were dropped (leftovers of the removed wlr/DRM backends),
  which also removed the MSRV-incompatible `quick-xml 0.41` from the
  graph. Verified locally with `cargo +1.75 check --workspace
  --all-targets`
- CI lint job: `clippy::needless_late_init` (new in Clippy 1.100) in
  `df_core::timing` — `vsync_end` is now computed once after the CVT
  branches instead of late-initialized in both
- CI coverage job: `cargo llvm-cov` rejects `--output-dir` together with
  `--codecov`; switched to `--output-path coverage/lcov.info`
- Missing `DisplayDevice` struct in `df_ddc::ddc_trait` causing compilation error
- EDID parser: null-byte stripping for monitor descriptor strings (EDID null-padding)
- EDID parser tests: corrected byte values for video interface digital/analog test cases
- Doc-test in `df_displmgr_info` using non-existent field names
- Example `display_output_listing` using deprecated `OutputState.mode` field
- Benchmark `ddc_operations` calling methods directly on `DisplayDevice` instead of `inner`
- All Clippy warnings resolved (struct initializers, `is_none_or`, `.values()`, etc.)
- `DisplayDevice.inner` field encapsulation: made private, added delegating methods
- `info::scan()` and `info::monitor_info()` now accept optional `OutputFormat` parameter
- Removed direct `.inner` field access from all CLI code and tests
- Doctest in `df_displmgr::error` failed to compile (`E0433`: `DisplayManagerError` was not
  imported) and made `cargo test --workspace` exit non-zero — the doctests now use the
  canonical error type, so the whole workspace test run is green
- Unused imports (`windows_ffi_tests`, `ddc_types_test`, `df_displmgr::error`: `thiserror::Error`
  and `DisplayId` were imported but never used)
- An ignored `BOOL` return value in the EDID Windows backend and a redundant `unsafe` block
  in `displmgr_gdi_api` (writing a union field is a safe operation)
- CI steps that could never succeed: `ci.yml` ran `cargo +1.75.0 check` without installing
  the 1.75.0 toolchain, and installed `cargo-llvm-cov` without the `llvm-tools-preview`
  component
- `displaymanager_cli --version` reported a hardcoded `1.0` for a 0.1.1 crate; it now reports
  `CARGO_PKG_VERSION` (and the integration test asserts against `env!("CARGO_PKG_VERSION")`
  instead of a literal)
- CLI integration tests invoked the binary through `cargo run` per test, which made the suite
  slow and flaky (parallel `cargo run` processes contend on the build-directory lock —
  `test_set_unknown_monitor_returns_error` failed intermittently). They now call the
  Cargo-built binary directly via `CARGO_BIN_EXE_displaymanager_cli`; the dead `run_binary`
  helper was removed
- 17 intra-doc links that pointed at the deprecated aliases or at a non-existent
  `DisplayManagerError::NotFound` variant were corrected (rustdoc warnings)

### Changed
- **wlroots/Wayland and DRM/KMS backends of `df_displmgr` moved to
  `crates/df_displmgr/wip/`** (excluded from the published package via
  `exclude = ["/wip/"]`): both were written against *imagined*
  `wayland-client` and `drm` crate APIs and had never been compiled on a
  Linux host (66+ errors against the real APIs once the lockfile/bin
  blockers were gone). `LinuxTopology` and `LinuxBackendVariant` now cover
  the two working Linux backends (`KdeTopology`, `UdevTopology`); the
  rewrite against the real APIs is tracked in `.clinerules/todo.md` and
  belongs on a real Linux machine, not in a phone-proot
- `LinuxBackendVariant::detect()` now delegates the KDE check to
  `displmgr_kde::is_kscreen_available` (KDE_FULL_SESSION or
  XDG_CURRENT_DESKTOP containing "KDE")
- `LinuxDdcBackend` is documented and its EDID/ddcutil delegation is
  part of the public API documentation
- **Deprecated alias migration (26. September 2026)**
  - All internal code now uses the canonical `df_core::DisplayManagerError`; the
    deprecated aliases `DdcError`, `DisplayError`, `DisplayResult`,
    `DdcErrorWithContext` and `DisplayErrorWithSource` remain exported (with
    `#[allow(deprecated)]` on the crate-root re-export) for backward compatibility
  - `DisplayResult<T>` call sites became `Result<T, DisplayManagerError>` across
    `df_core`, `df_ddc`, `df_displmgr`, `df_displmgr_info` and the CLI (375 lines,
    42 files), including 5 example/binary `main` signatures
  - Identity `.into()` calls in the error-path tests were removed (the alias and the
    canonical type are the same type, so the conversion was a no-op)
  - Result: `cargo clippy --workspace --all-targets --all-features -- -D warnings` is
    clean (was 57 errors / 293 warnings) and `cargo test --workspace` passes
    397 tests + doctests with 0 failures
- `cargo fmt --all` applied; `cargo fmt --all -- --check` now passes
- **CI/CD overhaul**: `ci.yml` split into `lint` (fmt, clippy, `cargo audit`), `test`
  (Windows + Ubuntu), `msrv` (explicit 1.75.0 install) and `coverage`
  (`llvm-tools-preview` + `cargo-llvm-cov` + Codecov) jobs. `test.yml` no longer
  duplicates the lint/coverage jobs and its broken `integration_tests` job (no such
  test target exists) was removed — it now only runs the stable/MSRV matrix and the
  weekly schedule
- **Release pipeline fixed**: every path dependency in `[workspace.dependencies]`
  declares a `version`, so `cargo package` works. `publish.yml` now publishes
  `df_core` first (`df_core` was never published, which blocked all other crates) and
  follows the dependency graph. See `CONTRIBUTING.md` for the release procedure
- `df_displmgr` dev-dependency pin `df_displmgr_info` aligned to `0.1.1`
- Removed the unreliable "92/100 score" claim from this changelog
- **Dependency Optimization (17. Juli 2026)**
  - Reduced Tokio features from `"full"` to `["rt-multi-thread", "macros", "sync", "time"]`
  - Removed unused dependencies: `proptest` and `tempfile`
  - Added feature flags for optional backends in `df_displmgr` (wayland, drm, windows)
  - Marked `zbus` as optional dependency in Linux backend
  - Updated `clap` with `derive` feature for CLI macros
  - Cleaned up dev-dependencies in multiple crates
- **Multi-GPU DRM Support (18. Juli 2026)**
  - `DrmTopology` now supports multiple GPUs with `HashMap<AdapterId, File>` for device tracking
  - Resource mapping updated to `(DisplayId, (AdapterId, DrmResourceIds))` for proper routing
  - `acquire()` uses `probe_all_drm_devices()` for comprehensive multi-GPU enumeration
  - `validate()` iterates across all detected GPU devices

### Documentation
- Updated all docs/ checklists to reflect implemented features (DRM, Wayland, DDC/CI, EDID, Windows API)
- Added comprehensive dependency optimization plan
- Added a "Release Process (crates.io)" section to `CONTRIBUTING.md` documenting the
  version-bump locations, the publish order and why `df_core` has to go first
- Replaced the unverified "expert evaluation via Ollama (92/100)" note with a measured
  code review (see `.clinerules/history.md`)

## [0.1.0] - 2026-06-12

### Added
- `df_ddc` — DDC/CI monitor control backend (Windows CCD + Linux I2C)
- `df_displmgr` — Cross-platform display configuration manager (Windows CCD + Linux Wayland/DRM)
- `df_displmgr_info` — Display management and hardware telemetry framework (EDID parsing, DDC stats)
- `displaymanager_cli` — Command-line frontend with display scan, DDC control, topology management
- `displaymanager_studio` — GUI (egui/eframe) with live wallpaper and animation editor
- Initial crates.io publication