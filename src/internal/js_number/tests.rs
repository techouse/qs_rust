use super::{format_f32, format_f64};

// Expected values come from Node `String(x)`.
#[test]
fn formats_f64_like_javascript() {
    let cases: &[(f64, &str)] = &[
        (1e7, "10000000"),
        (1e16, "10000000000000000"),
        (1e20, "100000000000000000000"),
        (1e21, "1e+21"),
        (-1e21, "-1e+21"),
        (1e100, "1e+100"),
        (1.5e300, "1.5e+300"),
        (1.797_693_134_862_315_7e308, "1.7976931348623157e+308"),
        (12_345_678_901_234_567_890.0, "12345678901234567000"),
        (18_446_744_073_709_551_616.0, "18446744073709552000"),
        (1e-6, "0.000001"),
        (0.000_001_234, "0.000001234"),
        (1e-7, "1e-7"),
        (1.2345e-7, "1.2345e-7"),
        (-1.5e-7, "-1.5e-7"),
        (5e-324, "5e-324"),
        (2.0, "2"),
        (100.0, "100"),
        (0.1, "0.1"),
        (0.1 + 0.2, "0.30000000000000004"),
        (1.0 / 3.0, "0.3333333333333333"),
        (4.35, "4.35"),
        (123.456, "123.456"),
        (0.0, "0"),
        (-0.0, "0"),
        (f64::NAN, "NaN"),
        (f64::INFINITY, "Infinity"),
        (f64::NEG_INFINITY, "-Infinity"),
    ];
    for (value, expected) in cases {
        assert_eq!(format_f64(*value), *expected, "formatting {value:e}");
    }
}

#[test]
fn picks_the_closest_of_several_shortest_candidates() {
    // Both ...87.2 and ...87.3 round-trip; JavaScript writes the one closer to the exact value,
    // where Rust's `{:e}` writes the other.
    let cases: &[(u64, &str)] = &[
        (0x4306_9118_a28b_975a, "793998059991787.2"),
        (0x42d2_57d1_ef6e_4828, "80673574336800.62"),
        (0x431a_1adf_4e4a_68b9, "1836973947001390.2"),
        // 2^-44: the closest 16-digit decimal does not round-trip, so `{:e}`'s candidate stays.
        (0x3d30_0000_0000_0000, "5.684341886080802e-14"),
    ];
    for (bits, expected) in cases {
        assert_eq!(format_f64(f64::from_bits(*bits)), *expected);
    }
}

#[test]
fn formats_f32_with_its_own_shortest_digits() {
    let cases: &[(f32, &str)] = &[
        (0.1, "0.1"),
        (2.0, "2"),
        (1e20, "100000000000000000000"),
        (3.402_823_5e38, "3.4028235e+38"),
        (1e-7, "1e-7"),
        (1.5e-6, "0.0000015"),
        // A tie between two shortest candidates goes to the even one.
        (f32::from_bits(0x3f80_8000), "1.0039062"),
        // 2^87: the closest 8-digit decimal does not round-trip.
        (1.547_425_1e26, "1.5474251e+26"),
        (-0.0, "0"),
        (f32::NAN, "NaN"),
        (f32::NEG_INFINITY, "-Infinity"),
    ];
    for (value, expected) in cases {
        assert_eq!(format_f32(*value), *expected, "formatting {value:e}");
    }
}
