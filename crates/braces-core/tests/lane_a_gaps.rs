//! Lane A (Rust core) regression tests for the expert-review gaps
//! G2-G8, G11, G12, G15, G16, G18, G19, plus the Lane D padded-range
//! find (`compile('{000..299}')`). Every case was verified against the
//! JS reference (`micromatch/braces` v3.0.3) unless the test documents a
//! deliberate safety divergence (G5/G6: the reference hangs/OOMs there).

use braces_core::api::{
    braces, compile_str, create, expand_many, expand_str, expand_wire, from_units,
    parse_str, CreateResult, Input, Value,
};
use braces_core::ast::{Ast, Node, NodeType};
use braces_core::jsnum;
use braces_core::options::StepVal;
use braces_core::{BracesError, Options};
use std::time::Instant;

fn u(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn opts() -> Options {
    Options::default()
}

fn expand_opts() -> Options {
    let mut o = opts();
    o.expand = true;
    o
}

/// Decode the packed wire format `[count:u32][offsets:u32*count][data]`.
fn decode_wire(wire: &[u16]) -> Vec<String> {
    assert!(wire.len() >= 2, "wire too short");
    let count = ((wire[0] as u32) | ((wire[1] as u32) << 16)) as usize;
    let data_base = 2 + count * 2;
    assert!(wire.len() >= data_base, "wire header overruns buffer");
    let mut out = Vec::with_capacity(count);
    let mut prev = 0usize;
    for i in 0..count {
        let end = (wire[2 + i * 2] as usize) | ((wire[2 + i * 2 + 1] as usize) << 16);
        out.push(String::from_utf16_lossy(
            &wire[data_base + prev..data_base + end],
        ));
        prev = end;
    }
    out
}

// G2: NBSP/ZWNBSP-only input expands to [] (never panics, never [""]).
#[test]
fn g2_nbsp_only_expands_to_empty() {
    assert_eq!(expand_str("\u{00A0}", &opts()), Ok(vec![]));
    assert_eq!(expand_str("\u{FEFF}", &opts()), Ok(vec![]));
    assert_eq!(
        expand_str("\u{00A0}\u{00A0}\u{00A0}", &opts()),
        Ok(vec![])
    );
    assert_eq!(
        expand_many(&["\u{00A0}".to_string()], &opts()),
        Ok(vec![vec![]])
    );
    assert!(matches!(
        create(
            &Value::Str("\u{00A0}\u{00A0}\u{00A0}".to_string()),
            &expand_opts()
        ),
        Ok(CreateResult::Expanded(v)) if v.is_empty()
    ));
    assert_eq!(
        braces(
            &Input::Str("\u{00A0}\u{00A0}\u{00A0}".to_string()),
            &expand_opts()
        ),
        Ok(vec![])
    );
    // Wire form: a zero-item pack, not a panic on segments[0].
    assert_eq!(expand_wire("\u{00A0}", &opts()), Ok(vec![0, 0]));
    assert_eq!(
        decode_wire(&expand_wire("\u{00A0}", &opts()).unwrap()),
        Vec::<String>::new()
    );
}

// G3: `...` immediately after a nested brace or paren.
#[test]
fn g3_triple_dot_after_nested_brace_or_paren() {
    assert!(parse_str("{{a}...}", &opts()).is_ok());
    assert_eq!(
        expand_str("{{a}...}", &opts()),
        Ok(vec!["{undefined...}".to_string()])
    );
    assert!(parse_str("{(a)...}", &opts()).is_ok());
    assert_eq!(
        expand_str("{(a)...}", &opts()),
        Ok(vec!["{undefined...}".to_string()])
    );
    assert_eq!(
        expand_str("{a..{b}...}", &opts()),
        Ok(vec!["{a..undefined...}".to_string()])
    );
    assert_eq!(
        compile_str("{a..{b}...}", &opts()),
        Ok("{a..undefined...}".to_string())
    );
    assert_eq!(
        compile_str("{{a}...}", &opts()),
        Ok("{undefined...}".to_string())
    );
    assert_eq!(
        braces_core::stringify_str("{{a}...}", &opts()),
        Ok("{undefined...}".to_string())
    );
}

// G4: compile a numeric range crossing 1e21 (JS to-regex-range zip semantics).
#[test]
fn g4_compile_range_crossing_1e21() {
    // Byte-identical to the JS reference: to-regex-range zips the short
    // "1e+21" stop against the 21-digit start, stringifying missing
    // digits as "undefined" inside the character classes.
    let mut expected = String::from(
        "([1-9]|[1-9][0-9]{1,14}|1000000000000000|10000000000000000|\
         100000000000000000|1000000000000000000|10000000000000000000|\
         1[0-e][0-+][0-2][01]",
    );
    for _ in 0..16 {
        expected.push_str("[0-undefined]");
    }
    expected.push(')');
    assert_eq!(compile_str("{1..1e21}", &opts()), Ok(expected));
    assert!(compile_str("{1..1000000000000000000000}", &opts()).is_ok());
    let mut expected9 = String::from(
        "([1-9]|[1-9][0-9]{1,14}|1000000000000000|10000000000000000|\
         100000000000000000|1000000000000000000|10000000000000000000|\
         1[0-e][0-+][0-2][01]",
    );
    for _ in 0..16 {
        expected9.push_str("[0-undefined]");
    }
    expected9.push_str("|[1-9]e+21)");
    assert_eq!(compile_str("{1..9e21}", &opts()), Ok(expected9));
}

// G5: huge-exponent ranges return the literal fast (no gigabyte alloc).
#[test]
fn g5_huge_exponent_returns_literal_fast() {
    let t = Instant::now();
    let r = expand_str("{1e999999999..2}", &opts());
    assert!(t.elapsed().as_millis() < 500, "took {:?}", t.elapsed());
    assert_eq!(r, Ok(vec!["{1e999999999..2}".to_string()]));
    let t = Instant::now();
    let r = expand_str("{1e2147483648..2}", &opts());
    assert!(t.elapsed().as_millis() < 500, "took {:?}", t.elapsed());
    assert_eq!(r, Ok(vec!["{1e2147483648..2}".to_string()]));
    // The underlying parse: both exponents overflow f64 to Infinity.
    assert_eq!(jsnum::to_number(&u("1e999999999")), f64::INFINITY);
    assert_eq!(jsnum::to_number(&u("1e2147483648")), f64::INFINITY);
}

// G6: f64 stagnation breaks the fill loop instead of hanging.
#[test]
fn g6_stagnation_breaks_instead_of_looping() {
    let t = Instant::now();
    let r = expand_str("{1e23..1e23}", &opts());
    assert!(t.elapsed().as_millis() < 500, "took {:?}", t.elapsed());
    assert_eq!(r, Ok(vec!["1e+23".to_string()]));
    let t = Instant::now();
    let r = expand_str("{9007199254740992..9007199254740994}", &opts());
    assert!(t.elapsed().as_millis() < 500, "took {:?}", t.elapsed());
    assert_eq!(r, Ok(vec!["9007199254740992".to_string()]));
}

// G7: quotes are stripped by the fast paths (unless keepQuotes).
#[test]
fn g7_quotes_are_stripped_by_fast_paths() {
    assert_eq!(
        expand_str("\"hello\"", &opts()),
        Ok(vec!["hello".to_string()])
    );
    assert_eq!(compile_str("\"hello\"", &opts()), Ok("hello".to_string()));
    assert_eq!(
        expand_str("a'b'c", &opts()),
        Ok(vec!["abc".to_string()])
    );
    assert_eq!(
        expand_str("`hello`", &opts()),
        Ok(vec!["hello".to_string()])
    );
    assert_eq!(expand_str("\"\"", &opts()), Ok(vec![]));
    let mut kq = opts();
    kq.keep_quotes = true;
    assert_eq!(
        expand_str("\"hello\"", &kq),
        Ok(vec!["\"hello\"".to_string()])
    );
    assert_eq!(
        expand_str("`hello`", &kq),
        Ok(vec!["`hello`".to_string()])
    );
    assert_eq!(
        expand_str("a'b'c", &kq),
        Ok(vec!["a'b'c".to_string()])
    );
}

// G8: empty quoted items match the general walk.
#[test]
fn g8_empty_quoted_items_match_the_general_walk() {
    for pat in ["{\"\",a}", "{\"\"}", "{\"\",\"\"}"] {
        let fast = expand_str(pat, &opts()).unwrap();
        let mut ast = parse_str(pat, &opts()).unwrap();
        let walked = braces_core::expand_ast(&mut ast, &opts()).unwrap();
        assert_eq!(fast, walked, "flat vs walk diverge on {pat}");
    }
    assert_eq!(
        expand_str("{\"\",a}", &opts()),
        Ok(vec!["a".to_string()])
    );
    assert_eq!(
        expand_str("{\"\"}", &opts()),
        Ok(vec!["".to_string()])
    );
    assert_eq!(
        expand_str("{\"\",\"\"}", &opts()),
        Ok(vec!["".to_string()])
    );
}

// G11: a programmatic AST whose root is not root/brace must not panic.
#[test]
fn g11_programmatic_ast_with_non_root_root_does_not_panic() {
    // { type: 'paren', nodes: [] } — the reference returns [].
    let mut ast = Ast {
        nodes: Vec::new(),
        root: 0,
        input: Vec::new(),
    };
    let root = ast.alloc(Node::new(NodeType::Paren));
    ast.root = root;
    assert_eq!(braces_core::expand_ast(&mut ast, &opts()), Ok(vec![]));
    // { type: 'text', value: 'a' } — the reference throws a TypeError
    // here; we return [] instead (documented divergence), never a panic.
    let mut ast = Ast {
        nodes: Vec::new(),
        root: 0,
        input: Vec::new(),
    };
    let root = ast.alloc(Node::text(u("a")));
    ast.root = root;
    assert_eq!(braces_core::expand_ast(&mut ast, &opts()), Ok(vec![]));
}

// G12: lone surrogates are lossy (U+FFFD), never fatal.
#[test]
fn g12_lone_surrogates_are_lossy_not_fatal() {
    assert_eq!(from_units(&[0xD800]), "\u{FFFD}".to_string());
    assert_eq!(
        from_units(&[0xD7FF, 0xD801]),
        "\u{D7FF}\u{FFFD}".to_string()
    );
    // Alpha ranges stepping through the surrogate block must not panic.
    assert!(expand_str("{\u{D7FF}..\u{E000}..2}", &opts()).is_ok());
    assert!(expand_str("{\u{D7FF}..\u{E000}..100}", &opts()).is_ok());
    assert!(compile_str("{\u{D7FF}..\u{E000}..2}", &opts()).is_ok());
}

// G15: shortest round-trip, JS exponent syntax.
#[test]
fn g15_num_to_string_uses_shortest_round_trip() {
    assert_eq!(jsnum::num_to_string(1e23), u("1e+23"));
    assert_eq!(jsnum::num_to_string(1e21), u("1e+21"));
    assert_eq!(jsnum::num_to_string(1e22), u("1e+22"));
    assert_eq!(jsnum::num_to_string(1.5e21), u("1.5e+21"));
    assert_eq!(jsnum::num_to_string(9.99e22), u("9.99e+22"));
    assert_eq!(jsnum::num_to_string(1e20), u("100000000000000000000"));
    assert_eq!(
        jsnum::num_to_string(123456789012345680000.0),
        u("123456789012345680000")
    );
    assert_eq!(jsnum::num_to_string(123.456), u("123.456"));
    assert_eq!(jsnum::num_to_string(1.5), u("1.5"));
    assert_eq!(jsnum::num_to_string(0.0000015), u("0.0000015"));
    assert_eq!(jsnum::num_to_string(1e-6), u("0.000001"));
    assert_eq!(jsnum::num_to_string(1e-7), u("1e-7"));
    assert_eq!(jsnum::num_to_string(5e-324), u("5e-324"));
    assert_eq!(jsnum::num_to_string(-1.5e21), u("-1.5e+21"));
    assert_eq!(
        expand_str(
            "{100000000000000000000000..100000000000000000000000..100000000000000000000000}",
            &opts()
        ),
        Ok(vec!["1e+23".to_string()])
    );
}

// G16(a): simple_range compile fallback honours escapeInvalid.
#[test]
fn g16a_simple_range_compile_fallback_keeps_escape_invalid() {
    let mut o = opts();
    o.step = Some(StepVal::Str(u("x")));
    o.limit_step = Some(StepVal::Str(u("x")));
    o.escape_invalid = true;
    assert_eq!(compile_str("{1..5}", &o), Ok("\\{1..5\\}".to_string()));
    let mut o2 = opts();
    o2.step = Some(StepVal::Str(u("x")));
    o2.limit_step = Some(StepVal::Str(u("x")));
    assert_eq!(compile_str("{1..5}", &o2), Ok("{1..5}".to_string()));
}

// G16(b): non-ASCII "alpha" endpoints (U+0141 truncates to 0x41 as u8).
#[test]
fn g16b_non_ascii_alpha_endpoints() {
    assert_eq!(
        expand_str("{\u{0141}..\u{0141}}", &opts()),
        Ok(vec!["\u{0141}".to_string()])
    );
    assert_eq!(
        expand_str("{\u{0150}..\u{0150}}", &opts()),
        Ok(vec!["\u{0150}".to_string()])
    );
}

// G16(c): non-integer numeric step is invalid; 0/NaN fall through to 1.
#[test]
fn g16c_non_integer_numeric_step_is_invalid() {
    let mut o = opts();
    o.step = Some(StepVal::Num(1.5));
    o.limit_step = Some(StepVal::Num(1.5));
    assert_eq!(expand_str("{1..5}", &o), Ok(vec!["{1..5}".to_string()]));
    let mut o = opts();
    o.step = Some(StepVal::Num(f64::INFINITY));
    o.limit_step = Some(StepVal::Num(f64::INFINITY));
    assert_eq!(expand_str("{1..5}", &o), Ok(vec!["{1..5}".to_string()]));
    let mut o = opts();
    o.step = Some(StepVal::Num(f64::NAN));
    o.limit_step = Some(StepVal::Num(f64::NAN));
    assert_eq!(
        expand_str("{1..5}", &o),
        Ok(vec![
            "1".to_string(),
            "2".to_string(),
            "3".to_string(),
            "4".to_string(),
            "5".to_string(),
        ])
    );
    // 0 is falsy for the step but makes exceedsLimit divide by zero,
    // so the reference rejects via the range limit first.
    let mut o = opts();
    o.step = Some(StepVal::Num(0.0));
    o.limit_step = Some(StepVal::Num(0.0));
    assert!(matches!(
        expand_str("{1..5}", &o),
        Err(BracesError::RangeLimit)
    ));
    let mut o = opts();
    o.step = Some(StepVal::Num(-2.0));
    o.limit_step = Some(StepVal::Num(-2.0));
    assert_eq!(
        expand_str("{1..5}", &o),
        Ok(vec!["1".to_string(), "3".to_string(), "5".to_string()])
    );
}

// G16(d): maxLength formats the JS number (0 / -1 / 2.5 / NaN).
#[test]
fn g16d_max_length_formats_the_js_number() {
    let mut o = opts();
    o.max_length = Some(0.0);
    assert_eq!(
        expand_str("abc", &o).unwrap_err().to_js_string(),
        "SyntaxError: Input length (3), exceeds max characters (0)"
    );
    let mut o = opts();
    o.max_length = Some(-1.0);
    assert_eq!(
        expand_str("abc", &o).unwrap_err().to_js_string(),
        "SyntaxError: Input length (3), exceeds max characters (-1)"
    );
    let mut o = opts();
    o.max_length = Some(2.5);
    assert_eq!(
        expand_str("abc", &o).unwrap_err().to_js_string(),
        "SyntaxError: Input length (3), exceeds max characters (2.5)"
    );
    // NaN is typeof 'number', so Math.min gives NaN, and no length
    // exceeds NaN — the reference never rejects.
    let mut o = opts();
    o.max_length = Some(f64::NAN);
    assert_eq!(expand_str("abc", &o), Ok(vec!["abc".to_string()]));
    // parse() enforces the same rule.
    let mut o = opts();
    o.max_length = Some(-1.0);
    assert_eq!(
        parse_str("abc", &o).unwrap_err().to_js_string(),
        "SyntaxError: Input length (3), exceeds max characters (-1)"
    );
}

// G18/G19: expand_wire matches expand_str (flat, nested, post-processed).
#[test]
fn g18_expand_wire_matches_expand_str() {
    for pat in [
        "{a,{b,c}}",
        "x/{a,{b,{c,d}}}/y",
        "{a,b}{1..3}",
        "a{b,c{d,e}}f",
        "{1..5}{a,b}",
    ] {
        let got = decode_wire(&expand_wire(pat, &opts()).unwrap());
        let want = expand_str(pat, &opts()).unwrap();
        assert_eq!(got, want, "wire != expand_str on {pat}");
    }
    for pat in ["{a,b,c}", "{1..3}", "pre-{a,b}-post", "{a,b}{c,d}"] {
        let got = decode_wire(&expand_wire(pat, &opts()).unwrap());
        let want = expand_str(pat, &opts()).unwrap();
        assert_eq!(got, want, "wire != expand_str on {pat}");
    }
    let mut o = opts();
    o.nodupes = true;
    assert_eq!(
        decode_wire(&expand_wire("{a,a,b}", &o).unwrap()),
        vec!["a", "b"]
    );
    let mut o = opts();
    o.noempty = true;
    assert_eq!(
        decode_wire(&expand_wire("{,a}", &o).unwrap()),
        vec!["a"]
    );
}

// G19: wire packing round-trips a 200-item expansion.
#[test]
fn g19_wire_packing_round_trips() {
    let pat = "{1..100}x{a,b}";
    let want = expand_str(pat, &opts()).unwrap();
    assert_eq!(want.len(), 200);
    assert_eq!(decode_wire(&expand_wire(pat, &opts()).unwrap()), want);
}

// Lane D follow-up: has_padding ("(0+)\\d") mis-tested all-zero strings,
// so compile() dropped zero padding exactly when an endpoint was "00...".
#[test]
fn lane_d_padded_ranges_keep_zero_padding() {
    assert_eq!(
        compile_str("{000..299}", &opts()),
        Ok("(00[0-9]|0[1-9][0-9]|[12][0-9]{2})".to_string())
    );
    assert_eq!(
        compile_str("{00..99}", &opts()),
        Ok("(0[0-9]|[1-9][0-9])".to_string())
    );
    assert_eq!(
        compile_str("{00..09}", &opts()),
        Ok("(0[0-9])".to_string())
    );
    assert_eq!(
        compile_str("{000..009}", &opts()),
        Ok("(00[0-9])".to_string())
    );
    assert_eq!(
        compile_str("{100..000}", &opts()),
        Ok("(00[0-9]|0[1-9][0-9]|100)".to_string())
    );
    assert_eq!(
        compile_str("{010..099}", &opts()),
        Ok("(01[0-9]|0[2-9][0-9])".to_string())
    );
    assert_eq!(
        compile_str("{-001..100}", &opts()),
        Ok("(-0{3}1|0{3}[0-9]|00[1-9][0-9]|0100)".to_string())
    );
    assert_eq!(
        compile_str("{-099..-001}", &opts()),
        Ok("(-0{3}[1-9]|-00[1-9][0-9])".to_string())
    );
    // Unaffected neighbours still agree byte-identically.
    assert_eq!(
        compile_str("{001..300}", &opts()),
        Ok("(00[1-9]|0[1-9][0-9]|[12][0-9]{2}|300)".to_string())
    );
    assert_eq!(compile_str("{0..9}", &opts()), Ok("([0-9])".to_string()));
    assert_eq!(
        compile_str("{000..000}", &opts()),
        Ok("(000)".to_string())
    );
}

// Final review F1: fractional pattern steps. The reference's `reduce`
// splits "1.5" into ["1", "5", "1", ".5"], so `exceedsLimit` sees the
// limit in args[3] (".5") and `fill` sees a string in its options slot
// (all options displaced). Every case here was verified live against
// micromatch/braces v3.0.3 on 30 Nov 2026.
#[test]
fn f1_fractional_pattern_steps_expand() {
    // Ascending fractional steps throw (limit ".5", (5-1)/1 >= 0.5).
    assert!(matches!(
        expand_str("{1..5..1.5}", &opts()),
        Err(BracesError::RangeLimit)
    ));
    assert!(matches!(
        expand_str("{1..5..0.5}", &opts()),
        Err(BracesError::RangeLimit)
    ));
    assert!(matches!(
        expand_str("{1..10..2.5}", &opts()),
        Err(BracesError::RangeLimit)
    ));
    // rangeLimit is ignored once the limit slot holds args[3].
    let mut no_limit = opts();
    no_limit.range_limit = braces_core::options::RangeLimit::Disabled;
    assert!(matches!(
        expand_str("{1..5..1.5}", &no_limit),
        Err(BracesError::RangeLimit)
    ));
    let mut big_limit = opts();
    big_limit.range_limit = braces_core::options::RangeLimit::Num(100000.0);
    assert!(matches!(
        expand_str("{1..5..1.5}", &big_limit),
        Err(BracesError::RangeLimit)
    ));
    // Descending / degenerate / alpha steps do not throw (negative or
    // zero span against the ".5" limit; alpha ranges skip the check).
    assert_eq!(
        expand_str("{5..1..1.5}", &opts()),
        Ok(vec!["5", "4", "3", "2", "1"]
            .into_iter()
            .map(String::from)
            .collect())
    );
    assert_eq!(
        expand_str("{1..1..1.5}", &opts()),
        Ok(vec!["1".to_string()])
    );
    assert_eq!(
        expand_str("{a..e..1.5}", &opts()),
        Ok(vec!["a", "b", "c", "d", "e"]
            .into_iter()
            .map(String::from)
            .collect())
    );
    // The transform is displaced with the options (values are NOT
    // doubled), exactly like the reference.
    let mut doubled = opts();
    doubled.transform = Some(braces_core::options::Transform::Double);
    assert_eq!(
        expand_str("{5..1..1.5}", &doubled),
        Ok(vec!["5", "4", "3", "2", "1"]
            .into_iter()
            .map(String::from)
            .collect())
    );
}

#[test]
fn f1_fractional_pattern_steps_compile() {
    // compile has no exceedsLimit: fill returns a list (toRegex was
    // displaced) and compile.js:44 comma-joins it, wrapping in parens
    // when args.length > 1 && range.length > 1.
    assert_eq!(
        compile_str("{1..5..1.5}", &opts()),
        Ok("(1,2,3,4,5)".to_string())
    );
    assert_eq!(
        compile_str("{1..10..2.5}", &opts()),
        Ok("(1,3,5,7,9)".to_string())
    );
    assert_eq!(
        compile_str("{5..1..1.5}", &opts()),
        Ok("(5,4,3,2,1)".to_string())
    );
    assert_eq!(
        compile_str("{a..e..1.5}", &opts()),
        Ok("(a,b,c,d,e)".to_string())
    );
    assert_eq!(
        compile_str("{01..05..1.5}", &opts()),
        Ok("(01,02,03,04,05)".to_string())
    );
    assert_eq!(
        compile_str("{1..1..1.5}", &opts()),
        Ok("1".to_string())
    );
    assert_eq!(
        compile_str("{1..5..2.0}", &opts()),
        Ok("(1,3,5)".to_string())
    );
    // Displaced transform: values are NOT doubled.
    let mut doubled = opts();
    doubled.transform = Some(braces_core::options::Transform::Double);
    assert_eq!(
        compile_str("{1..5..1.5}", &doubled),
        Ok("(1,2,3,4,5)".to_string())
    );
}

// Final review F5 (core half): exotic `step` values. Verified live
// against the reference on 30 Nov 2026.
#[test]
fn f5_exotic_step_values() {
    // Function step: fill returns [] → expand/compile fall back to
    // the literal; an explicit pattern step wins.
    let mut f = opts();
    f.step = Some(StepVal::Invalid);
    f.limit_step = Some(StepVal::Invalid);
    assert_eq!(
        expand_str("{1..5}", &f),
        Ok(vec!["{1..5}".to_string()])
    );
    assert_eq!(compile_str("{1..5}", &f), Ok("{1..5}".to_string()));
    assert_eq!(
        expand_str("{1..5..2}", &f),
        Ok(vec!["1", "3", "5"].into_iter().map(String::from).collect())
    );
    // Symbol step: numeric ranges throw in exceedsLimit, alpha ranges
    // and the compile path throw in fill; a pattern step wins, and a
    // range-less pattern never coerces it.
    let mut s = opts();
    s.step = Some(StepVal::Symbol);
    s.limit_step = Some(StepVal::Symbol);
    assert!(matches!(
        expand_str("{1..5}", &s),
        Err(BracesError::SymbolToNumber)
    ));
    assert!(matches!(
        expand_str("{a..e}", &s),
        Err(BracesError::SymbolToNumber)
    ));
    assert!(matches!(
        expand_str("{1..5..2}", &s),
        Err(BracesError::SymbolToNumber)
    ));
    assert_eq!(
        expand_str("{a..e..2}", &s),
        Ok(vec!["a", "c", "e"].into_iter().map(String::from).collect())
    );
    assert_eq!(
        expand_str("{a,b}", &s),
        Ok(vec!["a", "b"].into_iter().map(String::from).collect())
    );
    assert!(matches!(
        compile_str("{1..5}", &s),
        Err(BracesError::SymbolToNumber)
    ));
    assert_eq!(
        compile_str("{1..5..2}", &s),
        Ok("(1|3|5)".to_string())
    );
    // BigInt step: Number() converts in exceedsLimit, but +bigint
    // throws in fill; a pattern step wins.
    let mut b = opts();
    b.step = Some(StepVal::BigInt(10.0));
    b.limit_step = Some(StepVal::BigInt(10.0));
    assert!(matches!(
        expand_str("{1..5}", &b),
        Err(BracesError::BigIntToNumber)
    ));
    assert!(matches!(
        expand_str("{a..e}", &b),
        Err(BracesError::BigIntToNumber)
    ));
    assert_eq!(
        expand_str("{1..5..2}", &b),
        Ok(vec!["1", "3", "5"].into_iter().map(String::from).collect())
    );
    assert!(matches!(
        compile_str("{1..5}", &b),
        Err(BracesError::BigIntToNumber)
    ));
}

// F5 follow-up: the napi `expand` entrypoint routes through
// `expand_wire`, not `expand_str` — pin the 3-arg BigInt case on
// that exact path too (it must match the reference: limit 10 → no
// throw; limit 2 → RangeError).
#[test]
fn f5_expand_wire_bigint_3arg() {
    let mut b = opts();
    b.step = Some(StepVal::BigInt(10.0));
    b.limit_step = Some(StepVal::BigInt(10.0));
    let out = braces_core::api::expand_wire("{1..5..2}", &b).unwrap();
    assert_eq!(decode_wire(&out), vec!["1", "3", "5"]);
    let mut b2 = opts();
    b2.step = Some(StepVal::BigInt(2.0));
    b2.limit_step = Some(StepVal::BigInt(2.0));
    assert!(matches!(
        braces_core::api::expand_wire("{1..5..2}", &b2),
        Err(BracesError::RangeLimit)
    ));
}
