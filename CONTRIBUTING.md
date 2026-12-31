# Contributing to SongCore

## Set up and build

Follow [the build steps in the README](./README.md#building-with-qpm2). If your branch has a `rust` folder, `docs/rust-interop.md` lists the toolchain that the Rust build needs, and explains how the Rust and C++ parts fit together.

## Before you open a pull request

1. Rebase your branch with `git pull --rebase`.
2. If your branch has a `rust` folder, run the PC tests:

   ```sh
   cargo test --locked -p beatmap_models -p song_load_rs -p sha1_neon
   ```

3. Build the mod with `qpm2 qmod zip`.
4. If you changed something the game runs, such as a hook or the UI, test it on a headset.

In the pull request, say what you changed and why, how you tested it, and what you did not test. If you tested in the game, include the headset and the Beat Saber version.

## Use of LLMs

You can use an LLM or an AI agent to work on SongCore. If you do:

- Say so in the pull request description: name the tool, and say what you used it for. Attribution in commit messages is optional.
- Read and understand all of the code before you submit it. You must be able to explain it in review.
- Test it yourself. An agent's statement that the code works is not a test.
- Check that the change does not remove or rewrite the work of others without a reason.

[AGENTS.md](./AGENTS.md) has the rules for agents. Many tools load it automatically. If yours does not, tell it to read the file first.
