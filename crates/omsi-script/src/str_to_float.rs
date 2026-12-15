/// `$StrToFloat`: a leading number, or -1 when the text starts with none.
///
/// Scripts test for -1 on non-numeric text: the chura matrix takes `"*GOTO[12345]"`
/// apart with `6 $cutBegin 1 $cutEnd $StrToFloat 0 >=` and asks whether a line number
/// ends in a letter with `1 $SetLengthR $StrToFloat -1 =`. Reading `"NORDSPITZE"` as 0
/// sent every destination through the GOTO branch, which swallowed the text.
///
/// On strings with trailing letters (such as `"182A"` or `"200E"`), OMSI 2 reads the
/// leading numeric prefix rather than failing the whole string. Backtrack before an
/// incomplete exponent (`"200E"`, `"200E+"`) so `"200E"` reads as 200 instead of failing
/// or becoming 0 as in `omsi_cfg::parse_f64`.
pub(super) fn str_to_float(s: &str) -> f32 {
    let t = s.trim_start();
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

    let mut end = i;
    if i < b.len() && matches!(b[i], b'e' | b'E') {
        let mut j = i + 1;
        if j < b.len() && matches!(b[j], b'+' | b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            end = j;
        }
    }

    match t[..end].parse::<f32>() {
        Ok(v) if v.is_finite() => v,
        _ => -1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::str_to_float;

    #[test]
    fn parses_prefix_numbers_and_backtracks_incomplete_exponents() {
        let cases = [
            ("200E", 200.0),
            ("200E5", 20_000_000.0),
            ("200E-2x", 2.0),
            ("200E+", 200.0),
            ("200E-a", 200.0),
            ("182A", 182.0),
            ("85E", 85.0),
            ("123ABC", 123.0),
            ("65A", 65.0),
            ("12.5abc", 12.5),
            (".5x", 0.5),
            ("1.x", 1.0),
            ("-12.5abc", -12.5),
            (" 206 to jkkyz.bmp ", 206.0),
            ("123árvíz", 123.0),
            ("1.5e2e3", 150.0),
            ("1.e2", 100.0),
            ("1.e", 1.0),
            ("1.2.3", 1.2),
        ];
        for (input, expected) in cases {
            assert_eq!(str_to_float(input), expected, "input={input:?}");
        }
    }

    #[test]
    fn returns_minus_one_when_no_valid_finite_prefix() {
        let cases = [
            "NORDSPITZE",
            "",
            "   ",
            "E5",
            "-E5",
            ".",
            "-.",
            "+",
            "-",
            "inf",
            "NaN",
            "1e39",
            "-1e39",
            ".e5",
        ];
        for input in cases {
            assert_eq!(str_to_float(input), -1.0, "input={input:?}");
        }
    }
}
