# esp32-pacman-rs

## Notes
- `#![no_std]` ESP32-S3 (esp-generate template). Heap size is set in `src/bin/main.rs` (`esp_alloc::heap_allocator!`). Check the `generator parameters:` comments there before changing anything that depends on them.
- The game logic (`src/game.rs`, `gfx.rs`, `maze.rs`) also compiles on the host through `preview/`.

## Repository rules (from the project owner)

- **Every change goes in through a pull request.** Never push directly to `main`. Create a branch, push it, and open a PR against `main`.
- **Keep `CHANGELOG.md` up to date in every PR.** Add your entry under today's date heading (`## YYYY-MM-DD`, newest first, create the heading if it is missing). Group entries under Added / Changed / Fixed / Removed, and reference the PR number once it is known.
- **Always run `cargo fmt` and `cargo clippy` before committing.** `scripts/check.sh` runs both for the firmware and for `preview/` and fails on any warning (`-D warnings`). Fix every warning rather than silencing it with `allow`, unless there is a documented reason.
- If the Xtensa `esp` toolchain isn't available, say so in the PR and still run the host checks. Those are `cargo +stable fmt --all -- --check`, and clippy on `preview/` (which compiles `src/game.rs`, `gfx.rs` and `maze.rs`).
