//! JavaScript number semantics needed by the port:
//! - `StringToNumber` for strings (unary `+`, `Number()`),
//! - `Number.prototype.toString` for f64 (JS shortest-round-trip with JS
//!   exponent rules — Rust's `Display` differs, e.g. `1e21` vs a 22-digit
//!   string),
//! - `String.fromCharCode` (ToUint16),
//! - `Number.isInteger`.
//!
//! All brace-range math in the reference runs on f64, so these must match
//! the engine exactly for byte-identical output.

/// JS `Number.isInteger`: true for integer-valued finite f64.
#[inline]
pub fn is_integer_num(v: f64) -> bool {
    v.is_finite() && v.fract() == 0.0
}

/// JS `StringToNumber` on UTF-16 code units. Handles the forms the reference
/// can observe: surrounding whitespace, `Infinity`, hex/binary/octal
/// literals, decimal with optional fraction and exponent. Returns NaN for
/// anything else.
pub fn to_number(s: &[u16]) -> f64 {
    let t = trim_js(s);
    if t.is_empty() {
        return 0.0;
    }
    let neg = t[0] == b'-' as u16;
    let mut rest: &[u16] = if t[0] == b'-' as u16 || t[0] == b'+' as u16 {
        &t[1..]
    } else {
        t
    };
    if rest.is_empty() {
        return f64::NAN;
    }
    // Infinity
    if eq_ascii(rest, "Infinity") {
        return if neg { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    // Hex / binary / octal (only without sign... JS actually allows sign
    // before 0x? No: Number('-0x10') is NaN. Keep: sign already stripped
    // means we must reject if neg/plus was present.)
    let had_sign = t[0] == b'-' as u16 || t[0] == b'+' as u16;
    if rest.len() > 2 && rest[0] == b'0' as u16 {
        let radix = match rest[1] {
            0x78 | 0x58 => 16,
            0x62 | 0x42 => 2,
            0x6F | 0x4F => 8,
            _ => 0,
        };
        if radix != 0 {
            if had_sign {
                return f64::NAN;
            }
            let mut v: f64 = 0.0;
            for &c in &rest[2..] {
                let d = hex_val(c);
                if d < 0 || d >= radix as i32 {
                    return f64::NAN;
                }
                v = v * radix as f64 + d as f64;
            }
            if rest.len() == 2 {
                return f64::NAN; // "0x" alone
            }
            return v;
        }
    }
    if had_sign {
        rest = &t[1..];
    }
    parse_decimal(rest, neg)
}

fn hex_val(c: u16) -> i32 {
    match c {
        0x30..=0x39 => (c - 0x30) as i32,
        0x61..=0x66 => (c - 0x61) as i32 + 10,
        0x41..=0x46 => (c - 0x41) as i32 + 10,
        _ => -1,
    }
}

fn eq_ascii(s: &[u16], lit: &str) -> bool {
    s.len() == lit.len() && s.iter().zip(lit.bytes()).all(|(a, b)| *a == b as u16)
}

fn parse_decimal(s: &[u16], neg: bool) -> f64 {
    // [digits][.digits][e[+-]digits] with at least one digit overall.
    // Validate the syntax, then delegate to Rust's `f64::from_str`: it
    // parses "1e999999999" to `Infinity` in O(len) time with no heap
    // blowup (the old `shift_exp` materialised a ~1 GB digit string for
    // that 15-byte input, and the `i32` exponent accumulator wrapped on
    // "1e2147483648").
    let mut i = 0;
    let n = s.len();
    let mut int_digits = 0;
    while i < n && s[i] >= b'0' as u16 && s[i] <= b'9' as u16 {
        i += 1;
        int_digits += 1;
    }
    let mut frac_digits = 0;
    if i < n && s[i] == b'.' as u16 {
        i += 1;
        while i < n && s[i] >= b'0' as u16 && s[i] <= b'9' as u16 {
            i += 1;
            frac_digits += 1;
        }
    }
    if int_digits + frac_digits == 0 {
        return f64::NAN;
    }
    if i < n && (s[i] == b'e' as u16 || s[i] == b'E' as u16) {
        i += 1;
        if i < n && (s[i] == b'+' as u16 || s[i] == b'-' as u16) {
            i += 1;
        }
        let start = i;
        while i < n && s[i] >= b'0' as u16 && s[i] <= b'9' as u16 {
            i += 1;
        }
        if i == start {
            return f64::NAN;
        }
    }
    if i != n {
        return f64::NAN;
    }
    // The validated text is pure ASCII ([0-9.eE+-]), so the u8 cast is exact.
    let mut buf = String::with_capacity(n + 1);
    if neg {
        buf.push('-');
    }
    for &c in s {
        buf.push(c as u8 as char);
    }
    buf.parse::<f64>().unwrap_or(f64::NAN)
}

/// JS whitespace trim (the full ES `WhiteSpace | LineTerminator` set,
/// which `StringToNumber` and `String.prototype.trim` both trim).
pub(crate) fn trim_js(s: &[u16]) -> &[u16] {
    let is_ws = |c: u16| {
        matches!(
            c,
            0x0009
                | 0x000A
                | 0x000B
                | 0x000C
                | 0x000D
                | 0x0020
                | 0x00A0
                | 0x1680
                | 0x2000..=0x200A
                | 0x2028
                | 0x2029
                | 0x202F
                | 0x205F
                | 0x3000
                | 0xFEFF
        )
    };
    let mut a = 0;
    let mut b = s.len();
    while a < b && is_ws(s[a]) {
        a += 1;
    }
    while b > a && is_ws(s[b - 1]) {
        b -= 1;
    }
    &s[a..b]
}

/// `Number.isInteger(Number(s))` for a UTF-16 string — used by
/// `isInteger` / `exceedsLimit` on range endpoint strings.
pub fn is_integer_str(s: &[u16]) -> bool {
    if trim_ascii_empty(s) {
        return false;
    }
    is_integer_num(to_number(s))
}

fn trim_ascii_empty(s: &[u16]) -> bool {
    // mirrors `num.trim() !== ''` — trims the same JS whitespace
    trim_js(s).is_empty()
}

/// JS `String(v)` for f64 — shortest round-trip with JS exponent rules:
/// plain decimal for 1e-6 <= |v| < 1e21, otherwise exponential (`1e+21`,
/// `1.5e-7`). NaN/Infinity/±0 handled.
pub fn num_to_string(v: f64) -> Vec<u16> {
    if v.is_nan() {
        return lit("NaN");
    }
    if v.is_infinite() {
        return lit(if v > 0.0 { "Infinity" } else { "-Infinity" });
    }
    if v == 0.0 {
        return lit("0"); // covers -0: JS String(-0) === "0"
    }
    let neg = v < 0.0;
    let a = v.abs();
    if a.fract() == 0.0 && a <= 9007199254740991.0 {
        // Fast path (hot in range fills): exact integers render as plain
        // decimal — write the digits directly instead of f64 formatting.
        let mut n = a as u64;
        let mut buf = [0u16; 16];
        let mut i = buf.len();
        if n == 0 {
            i -= 1;
            buf[i] = b'0' as u16;
        }
        while n > 0 {
            i -= 1;
            buf[i] = b'0' as u16 + (n % 10) as u16;
            n /= 10;
        }
        let mut out = Vec::with_capacity(buf.len() - i + (neg as usize));
        if neg {
            out.push(b'-' as u16);
        }
        out.extend_from_slice(&buf[i..]);
        return out;
    }
    // Shortest decimal digits from Rust's `{a:e}` (Ryu-shortest -- the
    // same digits JS Number::toString produces), then the ECMA
    // Number::toString notation rules. `format!("{a:.0}")` printed the
    // exact binary expansion instead ("123456789012345683968" for the
    // f64 nearest 123456789012345680000, where JS prints
    // "123456789012345680000"); the exponent form is shortest for every
    // magnitude, so one path serves integers and fractions alike.
    let e = format!("{a:e}"); // "1.2345678901234568e20", "1e23", "1.5e-7"
    let (mant, exp) = e.split_once('e').unwrap_or((e.as_str(), "0"));
    let exp10: i32 = exp.parse().unwrap_or(0);
    let digits: String = mant.chars().filter(|&c| c != '.').collect();
    let k = digits.len() as i32;
    let n = exp10 + 1; // decimal-point position: value = digits x 10^(n-k)
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if k <= n && n <= 21 {
        // plain integer: digits + trailing zeros
        out.push_str(&digits);
        for _ in 0..(n - k) {
            out.push('0');
        }
    } else if 0 < n && n <= 21 {
        // plain decimal with a point
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        // small fraction: 0.000ddd
        out.push_str("0.");
        for _ in 0..(-n) {
            out.push('0');
        }
        out.push_str(&digits);
    } else {
        // scientific: d[.rest]e+-(n-1)
        let mut it = digits.chars();
        out.push(it.next().unwrap_or('0'));
        let rest: String = it.collect();
        if !rest.is_empty() {
            out.push('.');
            out.push_str(&rest);
        }
        out.push('e');
        let e10 = n - 1;
        if e10 >= 0 {
            out.push('+');
        }
        out.push_str(&e10.to_string());
    }
    out.encode_utf16().collect()
}

/// JS `String.fromCharCode(v)`: ToUint16(v) as a single UTF-16 unit.
#[inline]
fn lit(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub fn from_char_code(v: f64) -> u16 {
    // ToIntegerOrInfinity then modulo 2^16 (as unsigned).
    let t = if v.is_nan() || v.is_infinite() {
        0.0
    } else {
        v.trunc()
    };
    let m = t % 65536.0;
    (if m < 0.0 { m + 65536.0 } else { m }) as u16
}

/// `charCodeAt(0)` of a UTF-16 string.
#[inline]
pub fn char_code_at(s: &[u16]) -> u32 {
    s[0] as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn to_number_cases() {
        assert_eq!(to_number(&u("1")), 1.0);
        assert_eq!(to_number(&u("  42 ")), 42.0);
        assert_eq!(to_number(&u("")), 0.0);
        assert_eq!(to_number(&u("0x10")), 16.0);
        assert!(to_number(&u("abc")).is_nan());
        assert_eq!(to_number(&u("-0")), -0.0);
        assert!(to_number(&u("-0")) == 0.0);
        assert_eq!(to_number(&u("1e3")), 1000.0);
        assert_eq!(to_number(&u("1.5e-2")), 0.015);
        assert!(to_number(&u("0x")).is_nan());
        assert!(to_number(&u("-0x10")).is_nan());
    }

    #[test]
    fn num_string_cases() {
        assert_eq!(num_to_string(1.0), u("1"));
        assert_eq!(num_to_string(-0.0), u("0"));
        assert_eq!(num_to_string(9007199254740991.0), u("9007199254740991"));
        assert_eq!(num_to_string(1e21), u("1e+21"));
        assert_eq!(num_to_string(0.000001), u("0.000001"));
        assert_eq!(num_to_string(0.0000001), u("1e-7"));
        assert_eq!(num_to_string(100.0), u("100"));
    }
}
