# Quest-SongCore
A library/mod for Quest Beat Saber that handles song loading, song requirements and capabilities.

## Building with QPM2

Clone the repository and run the following commands with QPM2, a Rust toolchain with
`cargo ndk`, and Python 3 on your path. `qpm2 ndk resolve` and `qpm2 restore` fetch the
C++ libraries; the Rust workspace in `rust` is built by the `qmod` step.

```sh
qpm2 ndk resolve
qpm2 restore
qpm2 qmod zip
```

The build produces `SongCore.qmod` for the Beat Saber version supplied by `bs-cordl`.
Use `qpm2 s build` to compile the library alone, or `qpm2 qpkg --no-build songcore.qpkg`
after building to package the public headers and library. See `docs/rust-interop.md`
for the toolchain the Rust build needs.

## Using SongCore

Declare `songcore` as a QPM2 dependency and include `<songcore/songcore.h>`, or only the
headers you need, such as `<songcore/loading.h>`. The headers are a C ABI, so they need no
other library. C++ mods can instead include `<songcore/songcore.hpp>`, which speaks `std::string`
and `std::string_view`, and the game's own types where the value is one, with RAII
holders and subscriptions.
See `docs/rust-interop.md` for how levels, strings and events cross the ABI.
