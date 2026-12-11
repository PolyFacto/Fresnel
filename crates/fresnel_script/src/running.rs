//! One script the game runs: its file run once loaded and again after each change, then its functions called at
//! each tick, until an error stops it.

use fresnel_assets::{Assets, LoadState, VirtualFileSystem, VirtualPath};
use mlua::{Function, Table};

use crate::failure::describe;
use crate::files::ScriptFiles;
use crate::vm::{RunFailure, ScriptVm};
use crate::{Script, ScriptStatus};

/// Name of the function a script runs once, before its first tick, to set up its state.
const START: &str = "start";
/// Name of the function a script runs at each tick of the simulation.
const TICK: &str = "tick";

/// A script the game runs, and where it stands.
#[derive(Debug)]
pub(crate) struct RunningScript {
    path: VirtualPath,
    /// The table passed to its functions: what the script keeps from one tick to the next, kept when its file
    /// reloads.
    state: Table,
    /// Whether `start` ran without error for its current state.
    has_started: bool,
    /// Its functions, from the latest run of its file that succeeded; `None` before that, and once an error
    /// stopped it.
    functions: Option<Functions>,
    /// Whether its file must run, because it never ran, or it or a module it requires changed.
    should_run_file: bool,
}

/// The functions a script's file returns, read once each time it runs.
#[derive(Debug)]
struct Functions {
    start: Option<Function>,
    tick: Option<Function>,
}

impl Functions {
    /// The functions in the table a script's file returned.
    fn read(table: &Table) -> mlua::Result<Self> {
        Ok(Self {
            start: table.get(START)?,
            tick: table.get(TICK)?,
        })
    }
}

/// What a script needs to run its file: the virtual machine, and where to load its modules from.
pub(crate) struct Loader<'a> {
    pub(crate) vm: &'a ScriptVm,
    pub(crate) script_files: &'a mut ScriptFiles,
    pub(crate) files: &'a VirtualFileSystem,
    pub(crate) assets: &'a mut Assets<Script>,
}

impl RunningScript {
    /// The script at `path`, whose file runs once loaded, with `state`, an empty table.
    pub(crate) fn new(path: VirtualPath, state: Table) -> Self {
        Self {
            path,
            state,
            has_started: false,
            functions: None,
            should_run_file: true,
        }
    }

    pub(crate) fn path(&self) -> &VirtualPath {
        &self.path
    }

    /// The table the script keeps its state in.
    #[cfg(test)]
    pub(crate) fn state(&self) -> &Table {
        &self.state
    }

    /// Where the script stands.
    pub(crate) fn status(&self) -> ScriptStatus {
        match (&self.functions, self.should_run_file) {
            (Some(_), _) => ScriptStatus::Running,
            (None, true) => ScriptStatus::Loading,
            (None, false) => ScriptStatus::Stopped,
        }
    }

    /// Runs its file again at the next tick: it, or a module it requires, changed.
    pub(crate) fn run_file_again(&mut self) {
        self.should_run_file = true;
    }

    /// Runs the script for one tick: its file first if it must, then `start` if it has not run yet, then `tick`.
    pub(crate) fn tick(&mut self, loader: Loader<'_>) {
        let vm = loader.vm;
        if self.should_run_file {
            self.run_file(loader);
        }
        if let Err(error) = self.call_functions(vm) {
            self.stop(&describe(&error));
        }
    }

    /// Calls `start` if it has not run yet, then `tick`, if the script has them.
    fn call_functions(&mut self, vm: &ScriptVm) -> mlua::Result<()> {
        let Some(functions) = &self.functions else {
            return Ok(());
        };
        if !self.has_started {
            if let Some(start) = &functions.start
                && let Err(error) = vm.call(start, &self.state)
            {
                // What `start` set before failing is not kept: it runs again, from scratch, once fixed.
                self.state = vm.new_table()?;
                return Err(error);
            }
            self.has_started = true;
        }
        match &functions.tick {
            Some(tick) => vm.call(tick, &self.state),
            None => Ok(()),
        }
    }

    /// Runs the script's file, once its code and the modules it requires are loaded, and keeps the functions it
    /// returns. If it fails, the previous functions stay.
    fn run_file(&mut self, loader: Loader<'_>) {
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
                Err(error) => describe(&error),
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

    /// Stops the script after `failure`, until its file or a module it requires changes.
    fn stop(&mut self, failure: &str) {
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
