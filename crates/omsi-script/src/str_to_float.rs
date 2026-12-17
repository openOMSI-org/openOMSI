/// `$StrToFloat`: a number, or -1 when the text is none.
///
/// Scripts test for -1 on non-numeric text: the chura matrix takes `"*GOTO[12345]"`
/// apart with `6 $cutBegin 1 $cutEnd $StrToFloat 0 >=` and asks whether a line number
/// ends in a letter with `1 $SetLengthR $StrToFloat -1 =`. Reading `"NORDSPITZE"` as 0
/// sent every destination through the GOTO branch, which swallowed the text.
///
/// Matches Omsi.exe 2.2.032 (`0x5d5a20` -> Delphi `SysUtils.TextToFloat` at `0x424d78`,
/// with `DecimalSeparator` forced to `'.'` at `0x7efd54`): whole-string float parsing
/// with `.` only (commas and trailing letters such as `"12,5"` or `"182A"` return -1),
/// except that Delphi's exponent reader (`0x424e7e`) accepts zero digits after `e`/`E`
/// (and optional `+`/`-`) as exponent 0, so `"200E"`, `"85E"`, `"200E+"`, and `"200E-"`
/// parse as their mantissa rather than failing.
pub(super) fn str_to_float(s: &str) -> f32 {
    let t = s.trim();
    let b = t.as_bytes();
    let mut i = 0;

    if i < b.len() && matches!(b[i], b'+' | b'-') {
        i += 1;
    }

    let mut has_digit = false;
    while i < b.len() && b[i].is_ascii_digit() {
        has_digit = true;
        i += 1;
    }

    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            has_digit = true;
            i += 1;
        }
    }

    if !has_digit {
        return -1.0;
    }

    let mantissa_end = i;
    let mut has_exp_digits = false;
    if i < b.len() && matches!(b[i], b'e' | b'E') {
        i += 1;
        if i < b.len() && matches!(b[i], b'+' | b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        has_exp_digits = i > exp_start;
    }

    if i != b.len() {
        return -1.0;
    }

    let slice = if has_exp_digits {
        t
    } else {
        &t[..mantissa_end]
    };
    match slice.parse::<f32>() {
        Ok(v) if v.is_finite() => v,
        _ => -1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::str_to_float;

    #[test]
    fn parses_valid_floats_and_empty_delphi_exponents() {
        let cases = [
            ("200E", 200.0),
            ("85E", 85.0),
            ("200e", 200.0),
            (" 200E ", 200.0),
            ("200E+", 200.0),
            ("200E-", 200.0),
            ("200E5", 20_000_000.0),
            ("200E-2", 2.0),
            ("200e+2", 20_000.0),
            ("12.5", 12.5),
            (".5", 0.5),
            ("1.", 1.0),
            ("-12.5", -12.5),
            ("+3.5", 3.5),
            ("1.e2", 100.0),
            ("1.e", 1.0),
        ];
        for (input, expected) in cases {
            assert_eq!(str_to_float(input), expected, "input={input:?}");
        }
    }

    #[test]
    fn rejects_commas_trailing_garbage_and_non_finite_values() {
        let cases = [
            "12,5",
            ",5",
            "12,",
            "182A",
            "123ABC",
            "65A",
            "12.5abc",
            "200E-a",
            "200E5A",
            "1.2.3",
            "1.5e2e3",
            " 206 to jkkyz.bmp ",
            "NORDSPITZE",
            "",
            "   ",
            "E",
            "E5",
            "-E5",
            ".",
            "-.",
            ".e5",
            "+",
            "-",
            "inf",
            "NaN",
            "1e39",
            "-1e39",
        ];
        for input in cases {
            assert_eq!(str_to_float(input), -1.0, "input={input:?}");
        }
    }
}
