//! Formats floating-point numbers like JavaScript `String(x)`.

/// Formats an `f64` like JavaScript `Number.prototype.toString()` (ECMAScript
/// `Number::toString`): the shortest digits that round-trip, plain notation for
/// `1e-7 <= |x| < 1e21`, otherwise an exponent with a lower-case `e` and an
/// explicit sign (`1e+21`, `1e-7`), no trailing `.0`, `0` for negative zero,
/// and `NaN`, `Infinity`, `-Infinity`.
pub(crate) fn format_f64(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    with_sign(value < 0.0, layout(&closest_shortest(value.abs())))
}

/// The shortest round-trip digits of `value` in `{:e}` form, choosing the
/// candidate closest to the exact value when several have that many digits,
/// as ECMAScript requires.
///
/// `{:e}` finds the shortest length but may pick another candidate of that
/// length (`793998059991787.3` where JavaScript writes `793998059991787.2`).
/// Rounding the exact value to that length gives the closest one; it is kept
/// only if it still reads back as `value`, which it may not just below a power
/// of two, where the round-trip interval is narrower on one side.
fn closest_shortest<T>(value: T) -> String
where
    T: Copy + PartialEq + std::fmt::LowerExp + std::str::FromStr,
{
    let shortest = format!("{value:e}");
    let digit_count = shortest.split_once('e').map_or(0, |(mantissa, _)| {
        mantissa.chars().filter(char::is_ascii_digit).count()
    });
    if digit_count <= 1 {
        return shortest;
    }
    let closest = format!("{value:.*e}", digit_count - 1);
    if closest.parse::<T>().is_ok_and(|parsed| parsed == value) {
        closest
    } else {
        shortest
    }
}

/// Formats an `f32` with the shortest digits that round-trip as an `f32` (so
/// `0.1f32` is `0.1`), laid out like JavaScript `String(x)`.
#[cfg_attr(not(feature = "serde"), allow(dead_code))]
pub(crate) fn format_f32(value: f32) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    with_sign(value < 0.0, layout(&closest_shortest(value.abs())))
}

fn with_sign(negative: bool, text: String) -> String {
    if negative { format!("-{text}") } else { text }
}

/// Lays out a positive number written as `d[.ddd]e[-]x` by the ECMAScript
/// `Number::toString` rules.
fn layout(scientific: &str) -> String {
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("`{:e}` output always contains an exponent");
    let exponent: i32 = exponent.parse().expect("`{:e}` exponent is an integer");

    // value = 0.<digits> * 10^n, with no leading or trailing zeros (ECMAScript's s, k and n).
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let digits = digits.trim_end_matches('0');
    let k = digits.len() as i32;
    let n = exponent + 1;

    if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        let (whole, fraction) = digits.split_at(n as usize);
        format!("{whole}.{fraction}")
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let power = n - 1;
        let sign = if power < 0 { '-' } else { '+' };
        let significand = if k == 1 {
            digits.to_owned()
        } else {
            format!("{}.{}", &digits[..1], &digits[1..])
        };
        format!("{significand}e{sign}{}", power.abs())
    }
}

#[cfg(test)]
mod tests;
