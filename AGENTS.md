# Guidelines for AI Agents

SongCore loads custom songs in Beat Saber on Quest. `main` has the C++ version, and the Rust port is in progress on its own branch. If your branch has a `rust` folder, [Rust port](#rust-port) applies too.

## Development environment

-  Dependencies are managed by QuestPackageManager - qpm for short; binary `qpm2`.
-  If a dependency is changed after a recent pull, run `qpm2 restore` to sync dependencies.
-  Build the library with `qpm2 s build`, then package it with `qpm2 qmod zip`. If a build script fails to find the NDK, set `ANDROID_NDK_HOME` to the path in `ndkpath.txt`.

## Git

-  Commit and push only when the user asks.
-  Always pull with `git pull --rebase`.
-  After a rebase, push your own branch with `git push --force-with-lease`. Use a plain `git push` for `main` and for branches that other people use.
-  Read the commits that a pull brings in before you push. Keep the work of other contributors when you resolve a conflict, and ask the user if both sides changed the same behavior.
-  Make one commit per area of concern.
-  A pull request must say that AI was used, as [CONTRIBUTING.md](./CONTRIBUTING.md#use-of-llms) describes. If the user's own instructions keep you from writing that, remind the user to add it.
-  Stage files by name. `qpm2` writes `extern.cmake` and `qpm_defines.cmake`, which are not in `.gitignore` and do not belong in a commit.

## Code

-  Check what the dependencies can do before you work around one or hand-roll something. Read the source or docs of the version this project pins, including its optional features. If nothing fits, tell the user what you checked and what is missing before you write your own.
-  If a dependency has a bug, look for an upstream fix first. If there is one, use it and remove the local workaround.
-  Level hashes must match PC SongCore. A different hash gives a level a different ID, which breaks scores and playlists.
-  Start the names of new functions that act on data with the CRUD operation they do: create, read, update or delete.
-  Write variable names in full, such as `difficulty` and not `diff`.

## Testing

-  Ask the user of their test environment, and how they test before committing to a testing paradigm.
-  If the project is written in Rust, design unit tests that actually test expected behavior, such as hashing creating the correct known SHA1 hash for a beatmap and its files.
-  Take expected values from a source other than the code under test, such as PC SongCore or a known hash.
-  Hooks, custom types and BSML need a test in the game. Ask the user before you install a build on a headset or start the game.
-  Write test reports in a format that is easily understood, in the HTML format.
-  In each report, give the commit or the MD5 of the library, what passed, what failed, and what was not tested. Count something as tested in the game only if it ran there.

## Generated comments

-  If a function is long and convoluted, you are to in simple strokes using ASD-STE100 write comments through-out.
-  Put a comment above each main step. Use the present tense, one idea per sentence, and 20 words or fewer.
-  Explain the reason for a step, or a limit from the game that the code does not show.
-  Leave short, clear functions without comments.
-  When you change code, update the comments that describe it.

Example:

```cpp
// The game reads this list once. Fill the same list again and do not replace it.
```

## Rust port

This section applies only if your branch has a `rust` folder.

-  Read `docs/rust-interop.md` before you change a hook, a custom type, a Zenject service, the public API in `shared`, or level hashing. It has the crate layout and the rules for each of these.
-  The original C++ version is the specification. Match its output exactly, including level hashes. `docs/rust-interop.md` says where to read it.
-  Put logic in Rust and keep the C++ custom types thin. UI logic goes in `rust/song_ui_rs`, and song loading logic that does not need the game goes in `rust/song_load_rs`. Neither crate uses il2cpp, so their tests run on a PC.
-  Run the PC tests with `cargo test --locked -p sha1_neon -p song_load_rs -p song_ui_rs`. If you add a crate that can be tested on a PC, add it to the test step in `.github/workflows/build-ndk.yml` too.
-  If you change hashing or audio length, also run `rust/song_load_rs/parity/run.sh`, which compares Rust with the C++ version.
-  If something seems to be missing from `bs_cordl`, check its Cargo features first. Each game class needs its feature turned on in the crate that uses it.
-  The build uses a lot of memory. If it gets killed, set `CARGO_BUILD_JOBS` to a lower number.

Anything not covered here, can be found in [CONTRIBUTING.md](./CONTRIBUTING.md).
