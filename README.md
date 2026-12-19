# Quest-SongCore
A library/mod for Quest Beat Saber that handles song loading, song requirements and capabilities.

## Building with QPM2

Clone the repository and run the following commands with QPM2, Rust (through rustup),
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk) (from git for now), the
[wild linker](https://github.com/wild-linker/wild) (`cargo binstall wild-linker`) and
Python 3 on your path. See [`docs/rust-interop.md`](docs/rust-interop.md) for the details.

```sh
qpm2 ndk resolve
qpm2 restore
qpm2 qmod zip
```

The build produces `SongCore.qmod` for the Beat Saber version supplied by `bs-cordl`.
Use `qpm2 s build` to compile the library alone, or `qpm2 qpkg --no-build songcore.qpkg`
after building to package the public headers and library.

## Using SongCore

Declare `songcore` as a QPM2 dependency and include `<songcore/songcore.h>`, or only the
headers you need, such as `<songcore/loading.h>`. The headers are a C ABI, so they need no
other library. See `docs/rust-interop.md` for how levels, strings
and events cross it.
