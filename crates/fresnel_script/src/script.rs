//! A script's code: its Luau source, compiled to bytecode when its file loads.

use std::fmt;
use std::sync::Arc;

use fresnel_assets::Asset;
use mlua::chunk::Compiler;

/// A Luau script, an [`Asset`]: its file's source, compiled to bytecode in the background when it loads.
///
/// A syntax error fails the load with a [`ScriptProblem`] naming its line; a script that fails to reload keeps its
/// previous version, as every asset does. Compiled at Luau's default levels: baseline optimizations, and lines and
/// function names kept for error messages and tracebacks.
#[derive(Debug, Clone)]
pub struct Script {
    /// Shared with the virtual machine, which loads it each time the script or a script requiring it runs again.
    bytecode: Arc<[u8]>,
}

impl Script {
    /// The compiled code, as the virtual machine loads it.
    pub(crate) fn bytecode(&self) -> &Arc<[u8]> {
        &self.bytecode
    }
}

impl Asset for Script {
    type Error = ScriptProblem;

    fn decode(bytes: &[u8]) -> Result<Self, Self::Error> {
        match Compiler::new().compile(bytes) {
            Ok(bytecode) => Ok(Self {
                bytecode: bytecode.into(),
            }),
            Err(mlua::Error::SyntaxError { message, .. }) => Err(ScriptProblem::new(&message)),
            Err(error) => Err(ScriptProblem {
                line: None,
                message: error.to_string(),
            }),
        }
    }
}

/// Why a file holds no valid script: a syntax error, and the line it was found at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptProblem {
    line: Option<u32>,
    message: String,
}

impl ScriptProblem {
    /// The problem the compiler reports as `<line>: <message>`.
    fn new(report: &str) -> Self {
        let located = report
            .split_once(": ")
            .and_then(|(line, message)| Some((line.parse().ok()?, message)));
        match located {
            Some((line, message)) => Self {
                line: Some(line),
                message: message.to_owned(),
            },
            None => Self {
                line: None,
                message: report.to_owned(),
            },
        }
    }

    /// The line of the script the problem lies at, counted from 1, if the compiler gave one.
    #[must_use]
    pub fn line(&self) -> Option<u32> {
        self.line
    }

    /// What is wrong, as the compiler words it.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ScriptProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => write!(f, "{}", self.message),
        }
    }
}

impl std::error::Error for ScriptProblem {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_source_compiles() {
        let script = Script::decode(b"local x = 1\nreturn { x = x }").expect("valid Luau");
        assert!(!script.bytecode().is_empty());
    }

    #[test]
    fn a_syntax_error_names_its_line() {
        let problem = Script::decode(b"local x = 1\nlocal y = = 2\n").expect_err("a syntax error");
        assert_eq!(problem.line(), Some(2));
        assert!(problem.to_string().starts_with("line 2: "), "{problem}");
    }
}
