---
name: handoff
description: >-
  Hand off or resume Desktop_pet Rust development across machines. On handoff
  out, updates this skill with current status/WIP, commits cleanly, and
  automatically pushes to origin. On handoff in (after pulling
  codebase_inspection_and_architecture_review), finishes pending work,
  verifies tests/smoke-tests/RAM, and automatically commits and pushes.
---

# Desktop Pet — Handoff Runbook (Auto-Push Cross-Machine Workflow)

Use this skill in **two modes**:
- **Mode A — Handoff Out** (when leaving the current machine): snapshot progress, commit everything (including `.agents/skills/handoff/SKILL.md`), **auto-push to `origin`**, and output the resume prompt.
- **Mode B — Handoff In** (after `git pull` on the new machine): compile, test, smoke-test, benchmark RAM/CPU, fix if needed, and **auto-commit + auto-push** verified updates.

---

## Mode A — Handoff Out (Trước khi chuyển máy)

Run these steps whenever the user invokes `handoff` before switching machines:

1. **Snapshot State**: Update Section 1 ("Current Workspace Snapshot") below with the current commit hash, modified files, verified checks, and any OS/env blockers.
2. **Audit Changed Files**: Run `git status --short` and verify there are no secrets, temporary target artifacts, or unintended edits to legacy Python files.
3. **Commit & Auto-Push**:
   ```powershell
   git add -A
   git commit -m "wip: handoff snapshot (<brief summary>)" # or "feat: ..." if fully verified
   git push -u origin codebase_inspection_and_architecture_review
   ```
4. **Confirm & Provide Prompt**: Verify `git status --short` is clean and output the resume prompt from Section 4 in Vietnamese.

---

## 1. Current Workspace Snapshot

- **Repository / Branch**: `quang1997nd/Desktop_pet` — branch `codebase_inspection_and_architecture_review`
- **Previous baseline commit (`fd22636`)**: Full Rust workspace (**Shared Native Core + Data-Driven Species + Thin Windows Shell**):
  - `crates/pet-core`: physics, behaviors, `Weak<LoadedSkin>` cache, tight-cropped sprite blitter, zero-copy `bob`/`pounce`, lazy `ab_glyph` text, data-driven `species.toml`, pure-Rust WAV synth (`purr_wav`, `bark_wav`), **flat `PetVariant` catalog** (`cat/meo_01` → *Mèo 01*, `cat/master_sheet` → *Mèo Cam*, `corgi/classic` → *Corgi Vàng*, `corgi/tricolor` → *Corgi 3 Màu*) + **in-place pet morphing** (`WorldState::switch_pet_variant`).
  - `crates/pet-platform`: OS abstraction traits & `PlatformEvent` (`SwitchPetVariant`, `SpawnVariant`, etc.).
  - `crates/pet-win`: Per-Monitor DPI v2, `UpdateLayeredWindow`, background `BitBlt` UI-ledge capture, Fluent 2 Flyout Menu & Settings UI, `build.rs` COFF `.rsrc` Corgi icon embedding, live App Icon switcher.
  - `crates/pet-app`: CLI (`--species`, `--skin`, `--pet <variant_id>`, `--assets`, `--smoke-test`) + `windows_subsystem = "windows"` release binary.
  - `tools/atlas-packer`: packs raw magenta-keyed cat sheets, generates pixel-art Corgi & multi-size `.ico`/`.png` icons.
- **Pending Verification (pushed as WIP in the Hybrid crate refactor commit)**:
  Implemented the **"Hybrid có chọn lọc"** upgrade (replacing OS/2D boilerplate with lightweight community crates while keeping `pet-core` & Win32 pet overlay custom):
  1. [Cargo.toml](../../../Cargo.toml) & [Cargo.lock](../../../Cargo.lock): added `tray-icon = "=0.21.3"`, `global-hotkey = "0.11"`, `rodio = "=0.20.1"` (`wav`), `tiny-skia = "0.12"` (`simd`), plus low-memory `[profile.dev]` (`debug = 0`, `codegen-units = 1`).
  2. [crates/pet-win/Cargo.toml](../../../crates/pet-win/Cargo.toml): wired the 4 crates; dropped unused `Win32_Media_Audio` & `Win32_UI_Shell`.
  3. [crates/pet-win/src/audio.rs](../../../crates/pet-win/src/audio.rs): lazy `rodio::OutputStream` mixer replacing single-channel `PlaySoundW` + `rodio_decodes_purr_and_bark_wavs` unit test.
  4. [crates/pet-win/src/ui.rs](../../../crates/pet-win/src/ui.rs) & [crates/pet-win/src/app_icon.rs](../../../crates/pet-win/src/app_icon.rs): `load_tray_icon(png_path)` (`tray-icon` RGBA) replacing hand-rolled `Shell_NotifyIconW`.
  5. [crates/pet-win/src/host.rs](../../../crates/pet-win/src/host.rs): `TrayIconBuilder`/`TrayIconEvent` + `GlobalHotKeyManager`/`GlobalHotKeyEvent` (`Ctrl+Shift+L`) replacing `HWND_MESSAGE` tray proc and `GetAsyncKeyState` polling.
  6. [crates/pet-win/src/fluent_draw.rs](../../../crates/pet-win/src/fluent_draw.rs): SIMD `tiny-skia` `PixmapMut` zero-copy BGRA rendering for `fill_rounded_rect`, `stroke_rounded_rect`, `draw_soft_shadow`, and `draw_circle`.

### Why It Paused on the Previous Machine
- The previous machine hit OS virtual commit exhaustion (`~0.02 GB` free on `C:`, `~646 MB` `FreeVirtualMemory`) while compiling `zerocopy v0.8.66` (`memory allocation failed`, exit code `0xc0000409`).
- Note on `slint` / crate versions: `slint` (`1.11`/`1.19`) and `tray-icon 0.28` / `rodio 0.23` pull in `windows-link 0.2` (`raw-dylib`), which requires GNU `dlltool.exe + as.exe` (missing on minimal `rust-mingw` without MSYS2) or `x86_64-pc-windows-msvc`, and `slint` drags 212–474 heavy crates (`rav1e`, `icu_*`, `fontdue`). Keep the pinned static-import versions unless the user explicitly asks to adopt Slint on an MSVC toolchain.

---

## 2. Non-Negotiable Constraints

1. **Do NOT modify or delete any legacy Python files or raw asset sheets** (`app.py`, `cat_*.py`, `desktop_surfaces.py`, `surface_scanner.py`, `requirements.txt`, `start_cat.cmd`, `assets/Mèo 01/*`, `assets/master_sheet.png`).
2. **Keep resource usage ultra-low**: baseline release idle is **3.79–5.37 MB Private RAM** (`12.5–14.1 MB` Working Set) and **0% CPU**. Preserve `Weak<LoadedSkin>` cache, tight-cropped sprites, lazy font/audio/DIB initialization, and frame-paced `WindowsHost::run()`.
3. **Windows 10 Compatibility**: Only apply `DwmExtendFrameIntoClientArea(-1)` when Windows 11 Mica succeeds (`build >= 22621`); keep solid Fluent 2 canvas on Windows 10.
4. **Respond in Vietnamese** with concise explanations and clickable `file:///` links.

---

## Mode B — Handoff In (Sau khi `git pull` trên máy mới)

### Step 1: Environment & Workspace Check
1. Verify Rust toolchain (`cargo --version`, `rustc --version`). On Windows without Visual Studio Build Tools, `stable-x86_64-pc-windows-gnu` compiles cleanly with the embedded COFF `.rsrc` writer in `crates/pet-app/build.rs`.
2. Inspect `git status --short` and `git log -n 3 --oneline` to confirm the pulled commit state.

### Step 2: Compile & Run Unit Tests
```powershell
cargo test --workspace
```
- **Expected**: **19/19 passed** (`15` in `pet-core`, `4` in `pet-win`, including `rodio_decodes_purr_and_bark_wavs` and `renders_fluent_controls_non_empty`), **0 compiler warnings**.
- Fix any minor compile/warning issues if the new toolchain version flags any lints, keeping changes minimal and localized.

### Step 3: Build Release Binary
```powershell
cargo build --workspace --release
```
- **Expected**: finishes with exit code `0` and **0 warnings**.
- Note binary location (`target/release/pet-app.exe`, or under `$env:CARGO_TARGET_DIR/release/pet-app.exe`).

### Step 4: Run Live GUI Smoke Tests
Run from the release directory (on Windows PowerShell, use `Start-Process -Wait -PassThru` because `pet-app.exe` uses `windows_subsystem = "windows"`):
```powershell
$exe = (Resolve-Path ".\target\release\pet-app.exe").Path # adjust if CARGO_TARGET_DIR is set
$wd  = Split-Path $exe -Parent
foreach ($arg in @("--species cat --smoke-test", "--species corgi --smoke-test", "--pet corgi/tricolor --smoke-test")) {
    $p = Start-Process -FilePath $exe -ArgumentList $arg -WorkingDirectory $wd -Wait -PassThru
    Write-Output "$arg => ExitCode=$($p.ExitCode)"
}
```
- **Expected**: all three exit with `0`. This exercises sprite rendering, `WorldState::switch_pet_variant` in-place morphing, effect overlays, `tiny-skia` `FluentFlyoutMenu` + `FluentSettingsWindow`, `tray-icon` live icon switch, and `global-hotkey` initialization.

### Step 5: Benchmark Idle RAM & CPU
Launch `pet-app.exe` without `--smoke-test` for ~3 seconds (`--pet cat/meo_01` and `--pet corgi/classic`), sample `PrivateMemorySize64`, `WorkingSet64`, and CPU delta, then stop the process cleanly:
- **Target**: Private RAM ~4–10 MB, Working Set ~12–20 MB, Idle CPU ~0%.
- Remember: `rodio::OutputStream::try_default()` MUST remain lazy (only initialized when a sound actually plays) so idle startup RAM does not jump with WASAPI audio buffers.

### Step 6: Auto-Commit & Auto-Push Verified Results
- Run `git status --short` to verify zero legacy Python files were altered.
- If any fixes were applied or `SKILL.md` was updated with new status/benchmarks (or if `git status --short` has uncommitted changes):
  1. Stage & commit with a clear message (e.g., `refactor: verify tray-icon, global-hotkey, rodio, and tiny-skia hybrid architecture`).
  2. Automatically push to `origin/codebase_inspection_and_architecture_review`:
     ```powershell
     git push origin codebase_inspection_and_architecture_review
     ```
  (Skip commit/push only if working tree is completely clean and `HEAD` already matches `origin/codebase_inspection_and_architecture_review`.)
- Report exact test counts, smoke-test exit codes, RAM/CPU measurements, and pushed commit hash in Vietnamese.

---

## 4. Prompt mẫu để gửi Agent trên máy mới

Copy và gửi nguyên văn đoạn sau cho Agent sau khi bạn đã `git pull` nhánh `codebase_inspection_and_architecture_review`:

```text
Hãy đọc và làm theo skill `.agents/skills/handoff/SKILL.md` (Mode B) để tiếp tục dự án Desktop_pet trên máy mới này: kiểm tra git/Rust toolchain, chạy `cargo test --workspace` (sửa lỗi/cảnh báo nếu có), build `--release`, chạy toàn bộ GUI `--smoke-test` (`cat`, `corgi`, `corgi/tricolor`), đo Private RAM / Working Set / CPU thực tế lúc idle, rồi tự động commit và push mọi cập nhật lên `origin/codebase_inspection_and_architecture_review` và báo cáo kết quả cho tôi (trả lời bằng tiếng Việt).
```
