# K.40 preflight — 2026-12-27

## Installed state
- Install root: `C:\Program Files (x86)\GTA6.Xbox.v1.0.2.1-CYBERLEEK` (exists)
- Project root: `C:\Users\Admin\Desktop\Acontese_Fase_K2` (exists)
- Active source root: `C:\Users\Admin\Desktop\acontese-041-src\acontese-amd-legacy-v0.4.1-fontes\engine` (exists; no `.git`)
- `larp.exe`: 22,946,816 B, SHA-256 `9A54F9D8DB34A923801E57FE66BF997C5009AFE83616401865C1FD734619782B`
- Launcher: 6,107,136 B, SHA-256 `4B8D8F55966AC3E9485F73103E980B5E4B74D8971DC36B19024D6791C6F5FC33`
- `rx580_env.txt`: SHA-256 `7BCCB60926691B5AD77623EFA6B1292B31ED4D21386BD753143DF76853805651`

## Runtime and configuration findings
- `1664x936`, DittoSR Balanced, FG off, exposure `0.00` are in the active TOML/game settings.
- Active env values include `LARP_MESH_IB=2x64`, `LARP_MESH_BATCH=256`, `LARP_MESH_BANKS=2`, `LARP_DESCRIPTOR_STRIPES=1`, `LARP_ONE_QUEUE=1`, `LARP_BARRIER_ACCESS=1`, `LARP_KEPT_MIPS_MB=320`, `LARP_PIPELINE_COLD_THREADS=4`, `LARP_PRELOAD_THREADS=8`.
- `LARP_MESH_PULL_MDI` and `LARP_MESH_SOFT` are absent from the persistent env (default off). Runtime logs show `mdi_partes=0 mdi_chamadas=0`.
- The old live PID 12192 was launched during K.39.9 B; its log has `LARP_MESH_SOFT m=1 live=false`. It remains alive, so its in-memory value is still 1 even though the file is back at default 0.
- Static strings in K.40 `larp.exe`: no `LARP_AMBIENT_ALONE`, `LARP_AMBIENT_ROUGH`, or `LARP_MESH_BATCH_FORM`; these are present in the staged 0.5.0 binary. Do not test these variables on K.40 and do not compile against the incoherent source.
- `LARP_MESH_SOFT` and `LARP_MESH_PULL_MDI` strings exist in K.40; the current config/logs keep MDI at zero. `LARP_MESH_SOFT` was tested and rejected in K.39.9.
- `VICTORY_WIDE_WAKE` appears as a source comment and `wide_wake_all` branch in `shadow.rs`; it is not an env variable or separately logged runtime setting. Treat as source-level, not independently measured.
- Vulkan read-only report: API 1.3.260, AMD Radeon RX 580 2048SP, device ID `0x6fdf`, driverInfo `26.12.1`.

## Water protection and source recovery
- Original K.40 manifest SHA-256: `77156EB6C85FCACA3CBF76EE7A278F00A4D792D5ECC828015DAE084418613F15`.
- Before restoration, manifest was 11/12: only active `ambient.rs` differed (ALONE-modified hash `13A8A0A5...`). The validated K.40 backup copy was `9292136603FA0BE7562456B5FC9EE7270949C0B6566AF880D2CCC20BC96E8FA1` and contains `float low = min(ambient_floor, 0.5 * dot(mean, LUMA));`.
- Restored only active `ambient.rs` from that exact K.40 backup. Recheck: 12/12 manifest matches, 0 missing, 0 mismatches. No water shader or installed binary changed.
- Active `by_hash.rs`, `emit/mod.rs`, and `lower.rs` remain the ALONE-era source copies (hashes `CD3B7CD4...`, `F0E499F1...`, `050D6AA5...`). No exact K.40 copies were found in Desktop, Downloads, Documents, attachments, K.39/K.40 snapshots, or local Git history.
- Available alternatives are not exact K.40: v0.4.0/K.32 Git baseline, v0.4.1 source ZIP/tree, and official v0.5.0. Do not substitute whole files from these versions. The v0.4.1 engine target Release executable hashes to rejected ALONE build `A78FC0BF...`, not installed K.40.
- Git inspection found no reachable/unreachable K.40 source objects in the local v0.4.0 repo; active v0.4.1 source root is not a Git repository.

## Checkpoint and actions
- Independent checkpoint: `checkpoints\K40_preflight_20261227\` (22 copied artifacts; manifest in `evidence\CHECKPOINT_SHA256.txt`). It retains the pre-restoration active `ambient.rs` as well as the exact K.40 copy.
- `evidence\POST_RESTORE_AMBIENT.txt` records the targeted restore and 12/12 validation.
- No build, test suite, MESH_BATCH_FORM port, ALONE/ROUGH config test, or installed binary replacement was performed.
- No Git commit was created: the active source tree has no `.git`; the available repository is the older v0.4.0/K.32 tree.
