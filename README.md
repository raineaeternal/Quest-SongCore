# Quest-SongCore
A library/mod for Quest Beat Saber that handles song loading, song requirements and capabilities.

## Building with QPM2

Clone the repository and run the following commands with QPM2, Rust (through rustup),
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk) (from git for now, see
[`docs/rust-interop.md`](docs/rust-interop.md)), the
[wild linker](https://github.com/wild-linker/wild) (`cargo binstall wild-linker`
plus one `ln -s "$PWD/scripts/wild-merged" ~/.cargo/bin/`, see the same doc)
and Python 3 on your path.

```sh
qpm2 ndk resolve
qpm2 restore
qpm2 qmod zip
```

The build produces `SongCore.qmod` for the Beat Saber version supplied by `bs-cordl`.
Use `qpm2 s build` to compile the library alone, or `qpm2 qpkg --no-build songcore.qpkg`
after building to package the public headers and library.

## Using SongCore

Declare `songcore`, `beatsaber-hook` and `paper2_scotland2` as direct QPM2 dependencies
and include `<songcore/SongCore.hpp>`. The public headers reference Hook and Paper symbols,
and QPM2 only stages binaries for direct dependencies.
