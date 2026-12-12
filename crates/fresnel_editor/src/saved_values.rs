//! Numbers within components' saved forms, read and set where they lie: a position's point, a light's range, a
//! trigger zone's size along an axis. What the editor changes by hand, through the forms files write (ADR 0067).

use fresnel_assets::{SceneValue, ValueStep};
use fresnel_core::math::Vec3;

/// The number at `path` in `value`, if a number lies there.
pub(crate) fn number_at(value: &SceneValue, path: &[ValueStep]) -> Option<f64> {
    match value.at(path) {
        Some(SceneValue::Number(number)) => Some(number.as_f64()),
        _ => None,
    }
}

/// Sets the number at `path` in `value` to `new`, in the type it has, if a number lies there.
pub(crate) fn set_number_at(value: &mut SceneValue, path: &[ValueStep], new: f64) {
    if let Some(SceneValue::Number(number)) = value.at_mut(path) {
        *number = number.with_f64(new);
    }
}

/// Swaps the numbers at `first` and `second` in `value`, when both are numbers.
pub(crate) fn swap_numbers(value: &mut SceneValue, first: &[ValueStep], second: &[ValueStep]) {
    let (Some(a), Some(b)) = (number_at(value, first), number_at(value, second)) else {
        return;
    };
    set_number_at(value, first, b);
    set_number_at(value, second, a);
}

/// The point a position's saved form holds: `(x, y, z)`.
pub(crate) fn point_of(value: &SceneValue) -> Option<Vec3> {
    // Positions are `f32`: their saved form's numbers too.
    let coordinate = |axis: usize| number_at(value, &[ValueStep::Element(axis)]).map(|x| x as f32);
    Some(Vec3::new(coordinate(0)?, coordinate(1)?, coordinate(2)?))
}

/// Sets the point of a position's saved form, `value`, to `point`.
pub(crate) fn set_point(value: &mut SceneValue, point: Vec3) {
    for (axis, coordinate) in point.to_array().into_iter().enumerate() {
        set_number_at(value, &[ValueStep::Element(axis)], f64::from(coordinate));
    }
}

#[cfg(test)]
mod tests {
    use fresnel_assets::{Number, Shape};

    use super::*;

    fn size(x: f32, y: f32) -> SceneValue {
        let number = |value| SceneValue::Number(Number::F32(value));
        SceneValue::Struct {
            name: "Vec3",
            shape: Shape::Tuple(vec![number(x), number(y), number(0.4)]),
        }
    }

    #[test]
    fn numbers_are_read_set_and_swapped_where_they_lie() {
        let mut value = size(2.0, 1.0);
        let (x, y) = ([ValueStep::Element(0)], [ValueStep::Element(1)]);
        swap_numbers(&mut value, &x, &y);
        assert_eq!(value, size(1.0, 2.0));
        set_number_at(&mut value, &y, 3.5);
        assert_eq!(number_at(&value, &y), Some(3.5));
        assert_eq!(point_of(&value), Some(Vec3::new(1.0, 3.5, 0.4)));
        set_point(&mut value, Vec3::new(0.0, 1.0, 0.4));
        assert_eq!(value, size(0.0, 1.0));
        assert_eq!(number_at(&value, &[ValueStep::Element(5)]), None);
    }
}
