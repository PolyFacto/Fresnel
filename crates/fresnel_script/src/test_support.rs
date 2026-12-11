//! Helpers shared by the tests: scripts written to real directories, and a virtual machine with scripts loaded.

use std::fs;
use std::path::PathBuf;

use fresnel_assets::{Asset, VirtualFileSystem, VirtualPath};

use crate::failure::describe;
use crate::vm::{RunFailure, ScriptVm};
use crate::{ScriptFile, Simulation};

/// Seed of the virtual machines of the tests.
pub(crate) const SEED: u64 = 42;

/// A directory of test content, emptied when created, under the system's temporary directory.
pub(crate) struct Content {
    root: PathBuf,
}

impl Content {
    /// The content of the test `test`, each test using its own name so tests can run in parallel.
    pub(crate) fn new(test: &str) -> Self {
        let root = std::env::temp_dir().join("fresnel_script_tests").join(test);
        if root.exists() {
            fs::remove_dir_all(&root).expect("the previous run's content can be removed");
        }
        fs::create_dir_all(&root).expect("the content directory can be created");
        Self { root }
    }

    /// Writes `source` to the file at `path`, `/`-separated, creating its directories; returns its path on disk.
    pub(crate) fn file(&self, path: &str, source: &str) -> PathBuf {
        let physical = self.root.join(path);
        let parent = physical.parent().expect("a file lies in a directory");
        fs::create_dir_all(parent).expect("the file's directories can be created");
        fs::write(&physical, source).expect("the file can be written");
        physical
    }

    /// The content mounted as the only layer.
    pub(crate) fn mount(&self) -> VirtualFileSystem {
        let mut files = VirtualFileSystem::new();
        files
            .mount_directory("tests", &self.root)
            .expect("test content can be mounted");
        files
    }
}

pub(crate) fn path(text: &str) -> VirtualPath {
    VirtualPath::new(text).expect("test paths are valid")
}

/// A virtual machine seeded with [`SEED`], with the code of `scripts`, each a path and its source, loaded.
pub(crate) fn vm_with(scripts: &[(&str, &str)]) -> ScriptVm {
    seeded_vm_with(SEED, scripts)
}

/// A virtual machine seeded with `seed`, with the code of `scripts`, each a path and its source, loaded.
pub(crate) fn seeded_vm_with(seed: u64, scripts: &[(&str, &str)]) -> ScriptVm {
    let vm = ScriptVm::new::<Simulation>(seed).expect("the virtual machine can be set up");
    for (script_path, source) in scripts {
        let script = ScriptFile::decode(source.as_bytes()).expect("test scripts compile");
        vm.code()
            .insert(path(script_path), script.bytecode().clone());
    }
    vm
}

/// The table of functions the file of the script at `script_path`, loaded in `vm`, returns.
pub(crate) fn run(vm: &ScriptVm, script_path: &str) -> mlua::Table {
    vm.run_file(&path(script_path))
        .unwrap_or_else(|failure| panic!("`{script_path}` runs: {failure:?}"))
}

/// The message of the failure of running the file of the script at `script_path`, loaded in `vm`.
pub(crate) fn run_failure(vm: &ScriptVm, script_path: &str) -> String {
    match vm.run_file(&path(script_path)) {
        Err(RunFailure::Failed(message)) => message,
        other => panic!("`{script_path}` fails: {other:?}"),
    }
}

/// Calls the function `name` of `functions` with a new state, and returns the message of its error, if any.
pub(crate) fn call(vm: &ScriptVm, functions: &mlua::Table, name: &str) -> Result<(), String> {
    let function: mlua::Function = functions.get(name).expect("the script has the function");
    let state = vm.lua().create_table().expect("a table can be made");
    vm.call(&function, &state).map_err(|error| describe(&error))
}
