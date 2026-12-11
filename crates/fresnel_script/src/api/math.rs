//! Luau's transcendental functions replaced, under their own names, by the engine's deterministic ones (ADR 0056,
//! ADR 0060): a script calls `math.sin` as usual, and gets the same bits on every machine.
//!
//! Luau's own call each platform's C library, whose last bits differ between Windows and Linux. The compiler
//! would also call them directly, bypassing the table, for the functions it knows ("builtins"):
//! [`DISABLED_BUILTINS`] makes it look them up instead.

use fresnel_core::math::deterministic;
use mlua::{Lua, Table, Vector};

/// A deterministic function of one number.
type Unary = fn(f64) -> f64;
/// A deterministic function of two numbers.
type Binary = fn(f64, f64) -> f64;

/// The functions of Luau's `math` library replaced, each with its deterministic version.
const MATH: [(&str, Unary); 11] = [
    ("acos", deterministic::acos),
    ("asin", deterministic::asin),
    ("atan", deterministic::atan),
    ("cos", deterministic::cos),
    ("cosh", deterministic::cosh),
    ("exp", deterministic::exp),
    ("log10", deterministic::log10),
    ("sin", deterministic::sin),
    ("sinh", deterministic::sinh),
    ("tan", deterministic::tan),
    ("tanh", deterministic::tanh),
];
/// The functions replaced that take two numbers.
const MATH_PAIRS: [(&str, Binary); 2] =
    [("atan2", deterministic::atan2), ("pow", deterministic::pow)];
/// `math.log`, whose base is optional.
const LOG: &str = "log";
/// `vector.angle`, built on `atan2`.
const ANGLE: &str = "angle";
/// Bases `math.log` gives exact logarithms in.
const BINARY: f64 = 2.0;
const DECIMAL: f64 = 10.0;

/// The builtins the compiler must not call directly: every function replaced here, which it would otherwise call
/// from the C library, or fold at compile time on the compiling machine.
pub(crate) const DISABLED_BUILTINS: [&str; 15] = [
    "math.acos",
    "math.asin",
    "math.atan",
    "math.atan2",
    "math.cos",
    "math.cosh",
    "math.exp",
    "math.log",
    "math.log10",
    "math.pow",
    "math.sin",
    "math.sinh",
    "math.tan",
    "math.tanh",
    "vector.angle",
];

/// Replaces Luau's transcendental functions in `math` and `vector`, which must still be writable.
///
/// # Errors
///
/// An error of the virtual machine if it lacks memory.
pub(crate) fn replace_transcendental_functions(lua: &Lua) -> mlua::Result<()> {
    let globals = lua.globals();
    let math: Table = globals.raw_get("math")?;
    for (name, function) in MATH {
        math.raw_set(name, lua.create_function(move |_, x: f64| Ok(function(x)))?)?;
    }
    for (name, function) in MATH_PAIRS {
        math.raw_set(
            name,
            lua.create_function(move |_, (a, b): (f64, f64)| Ok(function(a, b)))?,
        )?;
    }
    math.raw_set(
        LOG,
        lua.create_function(|_, (x, base): (f64, Option<f64>)| Ok(log(x, base)))?,
    )?;
    let vector: Table = globals.raw_get("vector")?;
    vector.raw_set(
        ANGLE,
        lua.create_function(|_, (a, b, axis): (Vector, Vector, Option<Vector>)| {
            Ok(angle(a, b, axis))
        })?,
    )?;
    Ok(())
}

/// `math.log(x, base)`: the logarithm of `x` in `base`, natural without one.
fn log(x: f64, base: Option<f64>) -> f64 {
    match base {
        None => deterministic::ln(x),
        Some(BINARY) => deterministic::log2(x),
        Some(DECIMAL) => deterministic::log10(x),
        Some(base) => deterministic::ln(x) / deterministic::ln(base),
    }
}

/// `vector.angle(a, b, axis)`: the angle from `a` to `b`, in radians, in [0, π], or in [−π, π] signed about
/// `axis`, as Luau's own computes it.
fn angle(a: Vector, b: Vector, axis: Option<Vector>) -> f64 {
    let cross = [
        a.y() * b.z() - a.z() * b.y(),
        a.z() * b.x() - a.x() * b.z(),
        a.x() * b.y() - a.y() * b.x(),
    ];
    let [x, y, z] = cross.map(f64::from);
    let sine = (x * x + y * y + z * z).sqrt();
    let cosine = f64::from(a.x()) * f64::from(b.x())
        + f64::from(a.y()) * f64::from(b.y())
        + f64::from(a.z()) * f64::from(b.z());
    let angle = deterministic::atan2(sine, cosine);
    match axis {
        Some(axis)
            if x * f64::from(axis.x()) + y * f64::from(axis.y()) + z * f64::from(axis.z())
                < 0.0 =>
        {
            -angle
        }
        _ => angle,
    }
}
