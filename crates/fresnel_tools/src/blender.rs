//! Blender started in the background on one of the Python scripts embedded in the tool, and what the script
//! reports forwarded to the log.

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{self, Stdio};

use fresnel_core::log::Level;

use crate::error::Error;

/// Environment variable naming Blender's executable, when the command line does not.
pub(crate) const BLENDER_ENV_VAR: &str = "FRESNEL_BLENDER";
/// Blender's executable when neither the command line nor [`BLENDER_ENV_VAR`] names one: found on the PATH.
const DEFAULT_EXECUTABLE: &str = "blender";
/// Exit code of Blender when a script raises an exception it does not handle: the code of an error the script
/// reports, too.
const SCRIPT_FAILURE_EXIT_CODE: &str = "1";
/// Start of the lines a script prints for the tool's log: `fresnel:<level>:<message>`, level `error`, `warn` or
/// `info`. Blender's own lines are logged at debug level.
const REPORT_PREFIX: &str = "fresnel:";

/// The Python modules scripts import, by file name, written next to every script: shapes and materials shared by
/// the scripts building test content.
const MODULES: [(&str, &str); 1] = [("primitives.py", include_str!("../blender/primitives.py"))];

/// The Python scripts run in Blender, embedded in the tool so that nothing has to be installed in Blender.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Script {
    /// Renders the open model into sprite layers, and exports its collided objects
    /// (`blender/render_sprites.py`).
    RenderSprites,
    /// Builds the test model (`blender/test_model.py`).
    TestModel,
    /// Builds the test scene (`blender/test_scene.py`).
    TestScene,
    /// Builds the mini golf test kit (`blender/test_kit.py`).
    TestKit,
    /// Renders the light test's captures (`blender/light_reference.py`).
    LightReference,
}

impl Script {
    fn file_name(self) -> &'static str {
        match self {
            Self::RenderSprites => "render_sprites.py",
            Self::TestModel => "test_model.py",
            Self::TestScene => "test_scene.py",
            Self::TestKit => "test_kit.py",
            Self::LightReference => "light_reference.py",
        }
    }

    fn source(self) -> &'static str {
        match self {
            Self::RenderSprites => include_str!("../blender/render_sprites.py"),
            Self::TestModel => include_str!("../blender/test_model.py"),
            Self::TestScene => include_str!("../blender/test_scene.py"),
            Self::TestKit => include_str!("../blender/test_kit.py"),
            Self::LightReference => include_str!("../blender/light_reference.py"),
        }
    }
}

/// Blender's executable.
#[derive(Debug)]
pub(crate) struct Blender {
    executable: PathBuf,
}

impl Blender {
    /// The executable `named` by the command line, else the one [`BLENDER_ENV_VAR`] names, else `blender` on the
    /// PATH.
    pub(crate) fn locate(named: Option<PathBuf>) -> Self {
        Self {
            executable: choose_executable(named, std::env::var_os(BLENDER_ENV_VAR)),
        }
    }

    /// Runs `script` in Blender, in the background and from its factory settings (no add-on or preference of
    /// the user's), on the Blender file `model` if any, passing it `arguments`. Blender's output goes to the log.
    ///
    /// # Errors
    ///
    /// [`Error::WriteScript`] if the script cannot be written to the temporary directory,
    /// [`Error::RunBlender`] if Blender cannot be started or waited for, [`Error::BlenderFailed`] if it fails, which includes
    /// the script reporting an error.
    pub(crate) fn run(
        &self,
        script: Script,
        model: Option<&Path>,
        arguments: &[OsString],
    ) -> Result<(), Error> {
        let script_file = ScriptFile::write(script)?;
        let mut command = process::Command::new(&self.executable);
        command.args(["--background", "--factory-startup"]);
        command.args(model);
        command
            .arg("--python")
            .arg(&script_file.path)
            .args(["--python-exit-code", SCRIPT_FAILURE_EXIT_CODE, "--"])
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        let run_error = |source| Error::RunBlender {
            executable: self.executable.clone(),
            source,
        };
        let mut blender = command.spawn().map_err(run_error)?;
        let output = blender.stdout.take().expect("Blender's output is piped");
        // Output that cannot be read is lost to the log: Blender still runs to its end, and its exit says how it
        // went.
        for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
            forward(String::from_utf8_lossy(&line).trim_end());
        }
        let status = blender.wait().map_err(run_error)?;
        if status.success() {
            Ok(())
        } else {
            Err(Error::BlenderFailed { status })
        }
    }
}

/// The executable `named` by the command line, else the one the environment names, else the default.
fn choose_executable(named: Option<PathBuf>, environment: Option<OsString>) -> PathBuf {
    named
        .or_else(|| {
            environment
                .filter(|name| !name.is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| DEFAULT_EXECUTABLE.into())
}

/// Logs a line of Blender's output: at its level if the script reported it, at debug level otherwise.
fn forward(line: &str) {
    match parse_report(line) {
        Some((level, message)) => fresnel_core::log!(level, "{message}"),
        None if line.is_empty() => {}
        None => fresnel_core::debug!("blender: {line}"),
    }
}

/// The level and message of a line the script printed for the log, if it is one.
fn parse_report(line: &str) -> Option<(Level, &str)> {
    let (level, message) = line.strip_prefix(REPORT_PREFIX)?.split_once(':')?;
    let level = match level {
        "error" => Level::Error,
        "warn" => Level::Warn,
        "info" => Level::Info,
        _ => return None,
    };
    Some((level, message))
}

/// A script written for Blender to run, with the [`MODULES`] it may import beside it, in a directory of the
/// system's temporary directory, removed when dropped.
struct ScriptFile {
    directory: PathBuf,
    path: PathBuf,
}

impl ScriptFile {
    fn write(script: Script) -> Result<Self, Error> {
        // Named after the process: two tools running at once each have their own.
        let directory = std::env::temp_dir().join(format!("fresnel_tools_{}", process::id()));
        let write = |name: &str, source: &str| {
            let path = directory.join(name);
            fs::create_dir_all(&directory)
                .and_then(|()| fs::write(&path, source))
                .map_err(|error| Error::WriteScript {
                    path: path.clone(),
                    source: error,
                })
                .map(|()| path)
        };
        for (name, source) in MODULES {
            write(name, source)?;
        }
        let path = write(script.file_name(), script.source())?;
        Ok(Self { directory, path })
    }
}

impl Drop for ScriptFile {
    fn drop(&mut self) {
        // Scripts left behind in the temporary directory harm nothing: failing to remove them is not worth
        // reporting.
        let _ = fs::remove_dir_all(&self.directory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_wins_over_the_environment() {
        let chosen = choose_executable(Some("cli/blender".into()), Some("env/blender".into()));
        assert_eq!(chosen, PathBuf::from("cli/blender"));
    }

    #[test]
    fn the_environment_wins_over_the_path() {
        assert_eq!(
            choose_executable(None, Some("env/blender".into())),
            PathBuf::from("env/blender")
        );
    }

    #[test]
    fn blender_is_looked_up_on_the_path_when_nothing_names_it() {
        for environment in [None, Some(OsString::new())] {
            assert_eq!(
                choose_executable(None, environment),
                PathBuf::from(DEFAULT_EXECUTABLE)
            );
        }
    }

    #[test]
    fn reports_carry_their_level() {
        assert_eq!(
            parse_report("fresnel:error:the model has 2 armatures"),
            Some((Level::Error, "the model has 2 armatures"))
        );
        assert_eq!(
            parse_report("fresnel:warn:no Principled BSDF: a: b"),
            Some((Level::Warn, "no Principled BSDF: a: b"))
        );
        assert_eq!(
            parse_report("fresnel:info:walk: direction 1/8"),
            Some((Level::Info, "walk: direction 1/8"))
        );
    }

    #[test]
    fn other_lines_are_not_reports() {
        for line in [
            "Blender quit",
            "fresnel:debug:x",
            "fresnel:info",
            "info:fresnel:x",
        ] {
            assert_eq!(parse_report(line), None, "for `{line}`");
        }
    }

    #[test]
    fn scripts_and_their_modules_are_embedded() {
        let scripts = [
            Script::RenderSprites,
            Script::TestModel,
            Script::TestScene,
            Script::TestKit,
            Script::LightReference,
        ];
        for script in scripts {
            assert!(script.source().contains("\nimport "), "{script:?}");
        }
        for (name, source) in MODULES {
            assert!(source.contains("\nimport "), "{name}");
        }
    }

    #[test]
    fn modules_are_written_beside_the_script() {
        let file = ScriptFile::write(Script::TestKit).expect("the temporary directory is writable");
        assert!(file.path.is_file());
        for (name, _) in MODULES {
            assert!(file.directory.join(name).is_file(), "{name}");
        }
        let directory = file.directory.clone();
        drop(file);
        assert!(!directory.exists());
    }
}
