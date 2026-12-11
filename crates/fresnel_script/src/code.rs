//! A script's code, shared by every instance running it: its file run once loaded and again after each change,
//! and the functions it returns, until an error stops it.

use std::collections::BTreeMap;

use fresnel_assets::{Assets, LoadState, VirtualFileSystem, VirtualPath};
use mlua::{Function, Table, Value};

use crate::files::ScriptFiles;
use crate::vm::{RunFailure, ScriptVm};
use crate::{ScriptFile, ScriptStatus};

/// Name of the function a script runs once per instance, before its first tick, to set up its state.
const START: &str = "start";
/// Name of the function a script runs at each run of its side: each tick, or each frame.
const TICK: &str = "tick";
/// What the names of a script's event handlers start with: `on_ball_rest` handles `ball_rest`.
const HANDLER_PREFIX: &str = "on_";

/// The code of one script file, run by one or more instances: the game's script, or every entity attached to it.
#[derive(Debug)]
pub(crate) struct ScriptCode {
    path: VirtualPath,
    /// Its functions, from the latest run of its file that succeeded; `None` before that, and once an error
    /// stopped it.
    functions: Option<Functions>,
    /// Whether its file must run, because it never ran, or it or a module it requires changed.
    should_run_file: bool,
}

/// The functions a script's file returns, read once each time it runs.
#[derive(Debug)]
pub(crate) struct Functions {
    pub(crate) start: Option<Function>,
    pub(crate) tick: Option<Function>,
    /// Its event handlers, by the name of the event they handle.
    handlers: BTreeMap<String, Function>,
}

impl Functions {
    /// The functions in the table a script's file returned.
    fn read(table: &Table) -> mlua::Result<Self> {
        let mut handlers = BTreeMap::new();
        for pair in table.pairs::<Value, Value>() {
            if let (Value::String(name), Value::Function(handler)) = pair? {
                let name = name.to_str()?;
                if let Some(event) = name.strip_prefix(HANDLER_PREFIX) {
                    handlers.insert(event.to_owned(), handler);
                }
            }
        }
        Ok(Self {
            start: table.get(START)?,
            tick: table.get(TICK)?,
            handlers,
        })
    }

    /// The function handling the event `name`, if the script has one.
    pub(crate) fn handler(&self, name: &str) -> Option<&Function> {
        self.handlers.get(name)
    }
}

/// Where a script's files are loaded from.
pub(crate) struct Loader<'a> {
    pub(crate) vm: &'a ScriptVm,
    pub(crate) script_files: &'a mut ScriptFiles,
    pub(crate) files: &'a VirtualFileSystem,
    pub(crate) assets: &'a mut Assets<ScriptFile>,
}

impl ScriptCode {
    /// The code of the file at `path`, which runs once loaded.
    pub(crate) fn new(path: VirtualPath) -> Self {
        Self {
            path,
            functions: None,
            should_run_file: true,
        }
    }

    /// The path of its file.
    pub(crate) fn path(&self) -> &VirtualPath {
        &self.path
    }

    /// Where the script stands.
    pub(crate) fn status(&self) -> ScriptStatus {
        match (&self.functions, self.should_run_file) {
            (Some(_), _) => ScriptStatus::Running,
            (None, true) => ScriptStatus::Loading,
            (None, false) => ScriptStatus::Stopped,
        }
    }

    /// Its functions, while it runs.
    pub(crate) fn functions(&self) -> Option<&Functions> {
        self.functions.as_ref()
    }

    /// Runs its file again at the next run: it, or a module it requires, changed.
    pub(crate) fn run_file_again(&mut self) {
        self.should_run_file = true;
    }

    /// Runs its file if it must, once its code and the modules it requires are loaded, and keeps the functions it
    /// returns. If it fails, the previous functions stay.
    pub(crate) fn update(&mut self, loader: Loader<'_>) {
        if !self.should_run_file {
            return;
        }
        let Loader {
            vm,
            script_files,
            files,
            assets,
        } = loader;
        script_files.request(&self.path, files, assets);
        // A file still loading is waited for; one that failed is reported by the assets, and waited for too.
        if !vm.code().contains(&self.path) {
            return;
        }
        let failure = match vm.run_file(&self.path) {
            Ok(table) => match Functions::read(&table) {
                Ok(functions) => {
                    self.functions = Some(functions);
                    self.should_run_file = false;
                    return;
                }
                Err(error) => crate::failure::describe(&error),
            },
            Err(RunFailure::Failed(message)) => message,
            Err(RunFailure::Waiting(modules)) => {
                let Some(failed) = modules.into_iter().find(|module| {
                    script_files.request_module(module, files, assets) == LoadState::Failed
                }) else {
                    return;
                };
                format!("requires `{failed}`, which failed to load")
            }
        };
        self.should_run_file = false;
        if self.functions.is_some() {
            fresnel_core::error!(
                "script `{}` cannot run again: {failure}; it keeps running its previous version",
                self.path
            );
        } else {
            self.report_stop(&failure);
        }
    }

    /// Stops the script after `failure`, for every instance, until its file or a module it requires changes.
    pub(crate) fn stop(&mut self, failure: &str) {
        self.functions = None;
        self.report_stop(failure);
    }

    fn report_stop(&self, failure: &str) {
        fresnel_core::error!(
            "script `{}` stopped: {failure}\nIt runs again once its file, or a module it requires, changes.",
            self.path
        );
    }
}
