# Historical Bug Property Test Catalog

This document maps every testable historical bug class mined from Exo Launcher's git history (168 commits on `origin/main` through `cdeb63d9`), `apps/launcher/CHANGELOG.md` (v3.2.2 through v4.0.0), and recent UI handoff root-cause notes to executable, zero-dependency, deterministic shrinking property tests in C# (`ExoLauncher.Tests`) and Rust (`native-ui/`).

## Zero-Dependency Harness Architecture

- **C#:** `apps/launcher/ExoLauncher.Tests/PropertyTestHarness.cs` — deterministic SplitMix64 `PropRng` (seedable via `EXO_PROPTEST_SEED`), `PropShrink` (numbers, floats, strings, byte arrays, tuples), up to 128 greedy shrink iterations per failure, structured counterexample output citing commit SHA, subsystem, bug class, invariant, seed, and minimal counterexample. Zero new NuGet packages; zero prose comments (`tools/check-comments.mjs` compliant).
- **Rust:** `apps/launcher/native-ui/tests_common/proptest_harness.rs` — deterministic SplitMix64 `PropRng` (seedable via `EXO_PROPTEST_SEED`), `std::panic::catch_unwind` panic-to-counterexample shrinking, zero new crates (`Cargo.toml` and `Cargo.lock` untouched; `--locked` and offline safe).

## Summary of Results on `origin/main` (`cdeb63d9`)

| Suite | Property Tests | Passing | Live Bugs Caught on `origin/main` | Existing Suite Regressions |
| --- | ---: | ---: | ---: | ---: |
| C# (`ExoLauncher.Tests`) | 22 | 20 | **2** | 0 (`8,625 / 8,625` non-skipped pass) |
| Rust (`native-ui/`, 12 crates) | 37 | 32 | **5** | 0 (`820 / 820` non-ignored pass, 36 ignored) |
| **Total** | **59** | **52** | **7** | **0** |

---

## Live Bugs Discovered on `origin/main` (`cdeb63d9`)

The tables below retain only tests for features that still ship.

| # | Severity | Production Location | Property Test | Seed | Minimal Counterexample | Root Cause | Resolution |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 3 | High | `native-ui/crates/exo-delta/src/lib.rs:113` | `exo-delta::prop_delta_path_safety_rejects_traversal_drives_backslashes_and_device_names` | `0x44454C03` | `":"` (shrunk in 4 steps from `"file.dll:stream"`) | `is_safe_relative_path` only checks `path.as_bytes()[1] == b':'` (single-letter drive prefix), accepting Windows NTFS Alternate Data Streams (`file.dll:stream`, `CON:stream`, `:`). | Fixed in `verify/formal-invariants` (`86d74eca`) |
| 4 | High (Panic) | `native-ui/crates/exo-hid-devices/src/drivers/finalmouse.rs:108` | `exo-hid-devices::prop_hid_parsers_and_wooting_capabilities_safe_over_all_inputs` | `0x48494403` | `(5426, 31678, "pb\"é,")` (found on randomized `trial#181`) | `parse_hex_rgb` checks `clean.len() == 6` (UTF-8 byte length) and slices `&clean[0..2]`, `[2..4]`, `[4..6]` without checking ASCII/hex, panicking on non-ASCII char boundaries (`'é'` spans bytes 3..5). | **Fixed in Commit 2** (`clean.bytes().all(is_ascii_hexdigit)`) |
| 5 | Medium | `native-ui/crates/exo-kit/src/tokens.rs:28` | `exo-kit::prop_text_scale_stays_finite_clamped_and_thread_isolated` | `0x4B495401` | `NaN` | `set_text_scale(f32::NAN)` executes `f32::NAN.clamp(0.75, 1.5)` which preserves `NaN` in Rust, poisoning thread-local `TEXT_SCALE` and every subsequent `scaled(px)` layout calculation. | Fixed in `verify/formal-invariants` (`86d74eca`) |
| 6 | High (Panic) | `native-ui/crates/exo-rpc/src/local_time.rs:78` | `exo-rpc::prop_iso_to_epoch_secs_never_panics_on_malformed_stamps` | `0x52504304` | `"2026-03-00000000"` (shrunk in 4 steps from `"2026-03-00T00:00:00Z"`) | `iso_to_epoch_secs` calls `civil_to_days` without validating `month >= 1 && day >= 1`; `day == 0` triggers `attempt to subtract with overflow` in `doy = ... + day - 1`. | **Fixed in Commit 2** (ASCII-digit + range checks in `iso_to_epoch_secs` + bounds clamp in `civil_to_days`) |

---

## Complete Historical Bug Class Coverage Matrix

### 1. Audio APO

| Historical Commit / Version | Bug Class | Property Test | Trials | Status |
| --- | --- | --- | ---: | --- |
| `dc328fb0` (#226) | APO parametric EQ NaN/Inf/Nyquist parameter clamping | Rust `exo-audio-apo::prop_parametric_band_clamping_absorbs_nan_inf_and_out_of_range` | 1,000 | PASS |
| `dc328fb0` (#226) | APO auto-preamp boost clipping prevention & hard limiter ceiling | Rust `exo-audio-apo::prop_apo_auto_preamp_prevents_boost_clipping_and_limiter_caps_output` | 500 | PASS |

### 2. C# Host, Telemetry, Logging & Account Sync

| Historical Commit / Version | Bug Class | Property Test | Trials | Status |
| --- | --- | --- | ---: | --- |
| `2b30e265` / `243c3d68` | `AppLog.Redact` token/secret/email scrubbing, linear time, SHA-256 preservation | C# `HistoricalBugHostIpcPropertyTests.AppLogRedactLinearAndSecretFreeProperty` | 400 | PASS |
| `2b30e265` / `3dd0992a` | `CrashReport.Build` & `FitExcerpt` length cap, Error header, PII scrubbing | C# `HistoricalBugHostIpcPropertyTests.CrashReportScrubAndExcerptProperty` | 400 | PASS |
| `4393619c` / `35faa81e` / `41e9f6fd` | `FailureReportRules` noisy/expected exception exclusion & `SafeUpdateUrl` secret stripping | C# `HistoricalBugHostIpcPropertyTests.FailureReportRulesAndSafeUpdateUrlProperty` | 400 | PASS |
| `b562bcd9` (#137) | `LeftoverScan.RecycleSteps` >260-char & quoted path chunking strictly under 7500-char limit | C# `HistoricalBugSafetyDomainPropertyTests.LeftoverScanRecycleStepsLineLimitAndLosslessProperty` | 400 | PASS |
| `54c65193` / `fc6d3ba5` / `3.17.0` / `021b878f` | `AppFiles` path traversal safety, zstd roundtrip, `Ranges` lossless merge, `VersionNumber` total order | C# `HistoricalBugSafetyDomainPropertyTests.AppFilesAndVersionNumberProperties` | 500 | PASS |

### 3. IPC, Wire Protocol & Bridge

| Historical Commit / Version | Bug Class | Property Test | Trials | Status |
| --- | --- | --- | ---: | --- |
| `dc328fb0` (#238) | `RuneHostSession.TryParse` malformed args & throwing env/FS probes | C# `HistoricalBugHostIpcPropertyTests.RuneHostSessionTryParseNeverThrowsProperty` | 500 | PASS |
| `dc328fb0` (#184) | C# `ExoWireFrameHeader` & `ExoWireHello` roundtrip & corrupt/oversized frame rejection | C# `HistoricalBugHostIpcPropertyTests.ExoWireCodecHeaderAndHelloProperty` | 500 | PASS |
| `dc328fb0` (#184) | Rust `exo-wire` `FrameHeader` roundtrip, magic/version/max-len bounds | Rust `exo-wire::prop_frame_header_roundtrip_and_bounds` | 2,000 | PASS |
| `dc328fb0` (#184) | Rust `exo-wire` corrupt/truncated/amplified wire buffers never panic | Rust `exo-wire::prop_corrupt_and_truncated_wire_buffers_never_panic` | 2,000 | PASS |
| `dc328fb0` (#184) | Rust `exo-wire` `WireWriter`/`WireReader` Unicode & primitive bijection | Rust `exo-wire::prop_wire_writer_reader_unicode_and_primitives_roundtrip` | 1,000 | PASS |
| `dc328fb0` (#184) | Rust `exo-wire` Hello handshake & schema tables invertibility | Rust `exo-wire::prop_hello_and_schema_tables_invertible` | 500 | PASS |
| `dc328fb0` (#211) | `exo-rpc` capture URL resolution traversal blocking | Rust `exo-rpc::prop_capture_url_resolution_blocks_traversal_across_adversarial_urls` | 1,500 | PASS |
| `dc328fb0` (#211) | `exo-rpc` remote art host allowlist against userinfo/ports/HTTP/bad schemes | Rust `exo-rpc::prop_remote_art_url_host_rejects_userinfo_ports_http_and_bad_schemes` | 1,500 | PASS |
| `dc328fb0` (#269) | `exo-rpc` UTC/civil calendar roundtrip & leap-year bounds | Rust `exo-rpc::prop_local_time_utc_civil_roundtrip_and_calendar_bounds` | 2,000 | PASS |
| `dc328fb0` (#269) | `exo-rpc` untrusted ISO-8601 timestamp parsing panic guard | Rust `exo-rpc::prop_iso_to_epoch_secs_never_panics_on_malformed_stamps` | 1,500 | **FAIL (Live Bug #6)** |

### 4. Mouse, Keyboard & HID

| Historical Commit / Version | Bug Class | Property Test | Trials | Status |
| --- | --- | --- | ---: | --- |
| `26a46538` (#157) | `HidWriteGuard` short/long rate windows & per-device isolation | C# `HistoricalBugSafetyDomainPropertyTests.HidWriteGuardRateLimitAndIsolationProperty` | 400 | PASS |
| `1759d4d9` / `26a46538` | Finalmouse packet checksum, bootloader command block, click-mode decode | Rust `exo-hid-devices::prop_finalmouse_packet_checksum_bootloader_block_and_click_mode` | 1,500 | PASS |
| `1759d4d9` / `26a46538` | Razer report CRC, bootloader command block, polling rate roundtrip | Rust `exo-hid-devices::prop_razer_report_crc_bootloader_block_and_polling_roundtrip` | 1,500 | PASS |
| `1759d4d9` / `26a46538` | Wooting PID capability bounds & Finalmouse `parse_hex_rgb` Unicode safety | Rust `exo-hid-devices::prop_hid_parsers_and_wooting_capabilities_safe_over_all_inputs` | 1,500 | **FAIL (Live Bug #4)** |

### 5. Native Rune UI, DPI, Windowing

| Historical Commit / Version | Bug Class | Property Test | Trials | Status |
| --- | --- | --- | ---: | --- |
| `ee712601` (#134) | `CaptionDragRegions` clear-first ordering & disjoint caption/maximize geometry | C# `HistoricalBugSafetyDomainPropertyTests.CaptionDragRegionsClearOrderAndDisjointGeometryProperty` | 400 | PASS |
| `dc328fb0` (#165) | `exo-kit` `set_text_scale` finiteness & clamping across NaN/Inf/extreme DPI | Rust `exo-kit::prop_text_scale_stays_finite_clamped_and_thread_isolated` | 1,000 | **FAIL (Live Bug #5)** |
| `dc328fb0` (#165) | `exo-kit` parallel thread-local `TEXT_SCALE` isolation (no cross-thread races) | Rust `exo-kit::prop_text_scale_parallel_threads_never_race` | 200 | PASS |
| `dc328fb0` (#165) | `exo-ui` `image_cache` scale & dimension bucketing across extreme DPI/0/NaN | Rust `exo-ui::prop_image_cache_scale_and_dim_bucketing_safe_across_extreme_dpi` | 1,000 | PASS |

### 6. Shaders, Anti-Cheat, Process Safety & Hardware Thermal/GPU/Capture

| Historical Commit / Version | Bug Class | Property Test | Trials | Status |
| --- | --- | --- | ---: | --- |
| `3.5.1` / `dc328fb0` | C# `ProcessTermination`, `AntiCheatClass`, `DeletionGate` hard-stops | C# `HistoricalBugSafetyDomainPropertyTests.CSharpSafetyHardStopsProperty` | 500 | PASS |
| `3.5.1` / `dc328fb0` (#204) | Rust `exo-policy` process tree anti-cheat kill refusal at root or any descendant | Rust `exo-policy::prop_process_termination_never_kills_anti_cheat_anywhere_in_tree` | 1,500 | PASS |
| `dc328fb0` (#161/#153/#204) | Rust `exo-policy` fail-closed DLL mod policy on Riot, Unknown, and Competitive PvP | Rust `exo-policy::prop_anti_cheat_fail_closed_for_riot_unknown_and_competitive` | 1,500 | PASS |
| `c04a718d` (#17) / `dc328fb0` | Rust `exo-policy` anti-cheat bypass launch switches never bypassed by casing | Rust `exo-policy::prop_anti_cheat_refused_arguments_never_bypassed_by_case_or_spacing` | 1,000 | PASS |
| `3.5.1` / `64af4e8b` / `dc328fb0` | Rust `exo-policy` `NetworkDestinations` SSRF, userinfo, HTTP, spoofed suffix blocking | Rust `exo-policy::prop_network_destinations_blocks_ssrf_userinfo_http_and_spoofed_hosts` | 2,000 | PASS |
| `3.15.1` / `dc328fb0` (#204) | Rust `exo-policy` `DeletionGate` backups, ancestors, saves, credentials, shader protection | Rust `exo-policy::prop_deletion_gate_protects_backups_ancestors_saves_and_traversal` | 1,200 | PASS |
| `dc328fb0` (#204) | Rust `exo-policy` PE binary audit never panics on corrupt/truncated executables | Rust `exo-policy::prop_pe_audit_never_panics_on_corrupt_binary_buffers` | 1,500 | PASS |
| `dc328fb0` (#289) | `exo-ui` `ShaderBoardCore` honest state machine (never claims compiling when disabled / 0 shaders) | Rust `exo-ui::prop_shader_board_honest_state_machine_never_lies_about_compiling` | 500 | PASS |
| `dc328fb0` (#289) | `exo-ui` shader formatting & whole-percent edge safety (0/0, >100%, NaN) | Rust `exo-ui::prop_shader_formatting_and_whole_percent_edge_safe` | 1,000 | PASS |
| `dc328fb0` (#180) | `exo-thermal` thermal floor safety & sensor-fault 100% failsafe | Rust `exo-thermal::prop_thermal_floor_safety_and_sensor_fault_failsafe` | 1,500 | PASS |
| `dc328fb0` (#180) | `exo-thermal` fan curve interpolation monotonicity & `[0, 100]` bounds | Rust `exo-thermal::prop_interpolate_curve_monotonic_and_bounded` | 1,500 | PASS |
| `dc328fb0` (#180) | `exo-thermal` multi-sensor mixing safety & max-dominance | Rust `exo-thermal::prop_mix_sensor_temps_never_panics_and_preserves_max_dominance` | 1,000 | PASS |
| `dc328fb0` (#180) | `exo-gpu` GPU tune limits strict hardware safety clamping | Rust `exo-gpu::prop_gpu_tune_limits_strict_hardware_bounds` | 1,500 | PASS |
| `dc328fb0` (#180) | `exo-gpu` undervolt crash-recovery journal roundtrip & newline sanitization | Rust `exo-gpu::prop_undervolt_journal_roundtrips_and_sanitizes_newlines` | 500 | PASS |
| `dc328fb0` (#211) | `exo-capture` replay ring RAM budget cap & video keyframe start invariant | Rust `exo-capture::prop_replay_ring_never_exceeds_ram_budget_and_starts_on_video_keyframe` | 400 | PASS |

### 7. Config, Updater, Delta Packs & Runtime Caches

| Historical Commit / Version | Bug Class | Property Test | Trials | Status |
| --- | --- | --- | ---: | --- |
| `282a992b` (#143) | `DependencyService.DotnetFile` JSON roundtrip & corrupt v3.29.1 cache rejection | C# `HistoricalBugSafetyDomainPropertyTests.DotnetReleaseCacheValidationProperty` | 400 | PASS |
| `dc328fb0` (#196) | `exo-delta` pack parser never panics on corrupt/truncated headers or bodies | Rust `exo-delta::prop_delta_pack_parser_never_panics_on_corrupt_or_truncated_packs` | 1,500 | PASS |
| `dc328fb0` (#196) | `exo-delta` Ed25519 signature verification rejects bit-flips, wrong key, all-zero key | Rust `exo-delta::prop_delta_signature_verification_rejects_tamper_wrong_key_and_zero_key` | 400 | PASS |
| `dc328fb0` (#196) | `exo-delta` manifest path safety (traversal, drives, backslashes, device names, NTFS ADS) | Rust `exo-delta::prop_delta_path_safety_rejects_traversal_drives_backslashes_and_device_names` | 2,000 | **FAIL (Live Bug #3)** |
