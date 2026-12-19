//! Compiles the C++ in `cpp` and links it into the mod, with the flags and
//! libraries from the `toolchain.json` that `qpm2 restore` writes.

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cc::compile_commands::{CompileCommandCollector, json_compilation_database};
use qpm_package::models::extra::PackageCompileOptions;
use qpm_package::models::package::{DependencyId, PackageConfig, QPM_JSON};
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// The modloader ID of existing SongCore installations, not the QPM package's ID.
const MOD_ID: &str = "SongCore";

/// What the headers in `shared` declare, as mangled scopes. Only these C++
/// symbols are exported. A custom type also needs its registration.
const EXPORTED_NAMESPACES: &[&str] = &["8SongCore3API", "8SongCore14CustomJSONData"];
const EXPORTED_TYPES: &[(&str, &str)] = &[
    ("8SongCore", "Capabilities"),
    ("8SongCore", "Characteristics"),
    ("8SongCore", "LevelSelect"),
    ("8SongCore", "PlayButtonInteractable"),
    ("8SongCore10SongLoader", "CustomBeatmapLevel"),
    ("8SongCore10SongLoader", "CustomBeatmapLevelsRepository"),
    ("8SongCore10SongLoader", "CustomLevelPack"),
    ("8SongCore10SongLoader", "LevelLoader"),
    ("8SongCore10SongLoader", "RuntimeSongLoader"),
];

const TOOLCHAIN_JSON: &str = "toolchain.json";

/// What this needs of `toolchain.json`. `qpm_package` has no type for the file:
/// QPM2's own is `ToolchainData` in `qpm_cli`. Paths are relative to the
/// repository.
/// TODO: PR this to QPM.Package
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Toolchain {
    compile_options: PackageCompileOptions,
    libs_dir: PathBuf,
    include_dir: PathBuf,
    linked_binaries: BTreeMap<DependencyId, Vec<PathBuf>>,
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest_dir
        .ancestors()
        .nth(2)
        .expect("this crate is in rust/songcore_qmod");
    println!("cargo::rerun-if-changed={}", root.join(QPM_JSON).display());
    let package: PackageConfig = read_json(&root.join(QPM_JSON));
    println!("cargo::rustc-env=SONGCORE_MOD_ID={MOD_ID}");
    println!("cargo::rustc-env=SONGCORE_VERSION={}", package.version);

    // The C++ needs the game's headers, which only compile for Android.
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "android" {
        return;
    }

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for input in ["cpp", "shared", "assets", TOOLCHAIN_JSON] {
        println!("cargo::rerun-if-changed={}", root.join(input).display());
    }
    let toolchain: Toolchain = read_json(&root.join(TOOLCHAIN_JSON));

    compile(root, &toolchain, &package);
    link_dependencies(root, &toolchain, &package);
    export_symbols(&out_dir);

    // Other mods record this name when they link against the library.
    link_arg("-Wl,-soname,libsongcore.so");
    link_arg("-Wl,--no-undefined");
    link_arg("-Wl,--build-id=sha1");
    link_arg("-Wl,--no-rosegment");
}

fn link_arg(arg: &str) {
    println!("cargo::rustc-link-arg-cdylib={arg}");
}

fn read_json<T: DeserializeOwned>(file: &Path) -> T {
    let text = fs::read_to_string(file).unwrap_or_else(|error| {
        panic!(
            "cannot read {}, run `qpm2 restore` first: {error}",
            file.display()
        )
    });
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("{} is invalid: {error}", file.display()))
}

fn compile(root: &Path, toolchain: &Toolchain, package: &PackageConfig) {
    let includes = root.join(&toolchain.include_dir);
    let options = &toolchain.compile_options;

    let mut sources = Vec::new();
    find(&root.join("cpp/src"), &mut sources);

    let (collector, commands) = CompileCommandCollector::new();
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("gnu++26")
        .files(sources)
        .includes([
            root.join("cpp/include"),
            root.join("shared"),
            includes.clone(),
        ])
        .define("MOD_ID", format!("\"{MOD_ID}\"").as_str())
        .define("VERSION", format!("\"{}\"", package.version).as_str())
        // Trims the source folder in log messages.
        .define(
            "PAPER_ROOT_FOLDER_LENGTH",
            (root.as_os_str().len() + 1).to_string().as_str(),
        )
        .flag("-frtti")
        .flag("-fexceptions")
        .flag("-fvisibility=hidden")
        .flag("-fstack-protector-strong")
        .flag("-funwind-tables")
        .flag("-march=armv8-a+crypto")
        .warnings(false)
        // Nothing refers to the hooks, which constructors install, or to the
        // exported API, so the linker would leave them out.
        .link_lib_modifier("+whole-archive")
        .cpp_link_stdlib("c++_static")
        .message_logger(Some(Arc::new(collector)));
    if env::var("PROFILE").unwrap() == "release" {
        build.define("NDEBUG", None).define("_FORTIFY_SOURCE", "2");
    }

    // Every package's own folder is an include path, besides those it lists.
    let mut packages: Vec<PathBuf> = fs::read_dir(&includes)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", includes.display()))
        .map(|entry| entry.expect("the include folder is readable").path())
        .filter(|path| path.is_dir())
        .collect();
    packages.sort();
    let system_includes = options
        .include_paths
        .iter()
        .flatten()
        .map(|path| root.join(path))
        .chain(packages)
        .chain(
            options
                .system_includes
                .iter()
                .flatten()
                .map(|path| root.join(path)),
        );
    for path in system_includes {
        let mut flag = OsString::from("-isystem");
        flag.push(path);
        build.flag(flag);
    }
    for flag in options.cpp_flags.iter().flatten() {
        build.flag(flag);
    }

    // clang's own runtime has the atomics and cache functions that the C++
    // calls. Rust passes -nodefaultlibs, so it has to be named.
    let output = build
        .get_compiler()
        .to_command()
        .arg("--print-libgcc-file-name")
        .output()
        .expect("cannot run the NDK's clang");
    let runtime = String::from_utf8(output.stdout).expect("the runtime's path is UTF-8");
    let runtime = Path::new(runtime.trim());
    assert!(
        runtime.is_file(),
        "clang has no runtime library, build with `qpm2 s build`"
    );

    let result = build.try_compile("songcore_cpp");
    // .cargo/config.toml sets this, for clangd.
    if let Some(file) = env::var_os("SONGCORE_COMPILE_COMMANDS") {
        let json = json_compilation_database(commands).to_string();
        let file = Path::new(&file);
        let folder = file.parent().expect("the file is in a folder");
        if let Err(error) = fs::create_dir_all(folder).and_then(|()| fs::write(file, json)) {
            println!("cargo::warning=cannot write {}: {error}", file.display());
        }
    }
    if let Err(error) = result {
        panic!("cannot compile the C++: {error}");
    }

    println!("cargo::rustc-link-lib=c++abi");
    println!(
        "cargo::rustc-link-search=native={}",
        runtime.parent().unwrap().display()
    );
    println!(
        "cargo::rustc-link-lib=static:+verbatim={}",
        runtime.file_name().unwrap().display()
    );
}

fn find(folder: &Path, sources: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).expect("the C++ sources are readable") {
        let path = entry.expect("the C++ sources are readable").path();
        if path.is_dir() {
            find(&path, sources);
        } else if path.extension().is_some_and(|extension| extension == "cpp") {
            sources.push(path);
        }
    }
    // Keeps the build reproducible.
    sources.sort();
}

/// QPM2 lists transitive libraries too, but installs only those of direct
/// dependencies.
fn link_dependencies(root: &Path, toolchain: &Toolchain, package: &PackageConfig) {
    println!(
        "cargo::rustc-link-search=native={}",
        root.join(&toolchain.libs_dir).display()
    );

    for (id, files) in &toolchain.linked_binaries {
        if package.get_dependency(id).is_none() {
            continue;
        }
        for file in files {
            let name = file
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_prefix("lib")?.strip_suffix(".so"))
                .unwrap_or_else(|| panic!("{} of {id} is not a shared library", file.display()));
            println!("cargo::rustc-link-lib=dylib={name}");
        }
    }
    println!("cargo::rustc-link-lib=dylib=log");
}

/// rustc's version script hides everything that is not Rust's. The linker
/// merges this one into it. Symbols compiled as hidden stay hidden.
fn export_symbols(out_dir: &Path) {
    let mut scopes: Vec<String> = EXPORTED_NAMESPACES.iter().map(|&s| s.to_owned()).collect();
    for (namespace, name) in EXPORTED_TYPES {
        let registration = format!("___TypeRegistration_{name}");
        scopes.push(format!("{namespace}{}{name}", name.len()));
        scopes.push(format!(
            "{namespace}23__custom_types_internal{}{registration}",
            registration.len()
        ));
    }

    let mut script = String::from("{\nglobal:\n");
    for scope in scopes {
        // Members, const members, vtables and type info, and guard variables.
        for prefix in ["_ZN", "_ZNK", "_ZT?N", "_ZGVN"] {
            script.push_str(&format!("  {prefix}{scope}*;\n"));
        }
    }
    script.push_str("};\n");

    let file = out_dir.join("exports.map");
    fs::write(&file, script).expect("OUT_DIR is writable");
    link_arg(&format!("-Wl,--version-script={}", file.display()));
}
