# SPDX-License-Identifier: GPL-3.0-or-later
"""Unit tests for scripts/review_guard.py (static review machine gate)."""

from __future__ import annotations

import hashlib
import io
import json
import os
import subprocess
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parents[4]


def load_review_guard_module():
    import importlib.util

    script_path = REPO_ROOT / "scripts" / "review_guard.py"
    spec = importlib.util.spec_from_file_location("review_guard", script_path)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    import sys

    sys.modules["review_guard"] = mod
    spec.loader.exec_module(mod)
    return mod


def load_verify_phase0_module():
    import importlib.util

    script_path = REPO_ROOT / "scripts" / "verify_phase0.py"
    spec = importlib.util.spec_from_file_location("verify_phase0", script_path)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    import sys

    sys.modules["verify_phase0"] = mod
    spec.loader.exec_module(mod)
    return mod


rg = load_review_guard_module()


class ReviewGuardTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.crate_src = self.root / "crates" / "lc-sim" / "src"
        self.crate_src.mkdir(parents=True)

    def tearDown(self):
        self.tmp.cleanup()

    def check(self, code: str, crate: str = "lc-sim"):
        path = self.root / "crates" / crate / "src" / "lib.rs"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(code, encoding="utf-8")
        return rg.check_rust_file(path, code)

    def check_path(self, rel: str, code: str):
        path = self.root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(code, encoding="utf-8")
        return rg.check_rust_file(path, code)

    def rule_ids(self, code: str, crate: str = "lc-sim"):
        return {rule for _, rule, _ in self.check(code, crate)}

    def test_clean_sim_code_passes_and_strings_comments_ignored(self):
        code = '''
// Comment mentioning HashMap, f32, unwrap(), todo! and workaround is short and fine.
/// Doc comment about f64 and HashSet also ignored.
pub fn clamp_hp(hp: i32, max_hp: i32) -> i32 {
    let ratio = 0..10; // Rust range operator, NOT a float literal!
    let _ = ratio;
    debug_assert!(max_hp > 0);
    if max_hp <= 0 { return 0; }
    hp.clamp(0, max_hp)
}
#[cfg(test)]
mod tests {
    #[test]
    fn t() {
        let x: f32 = 1.5;
        let m = std::collections::HashMap::<u32, u32>::new();
        let _ = (x, m);
        assert_eq!(Option::<u32>::None.unwrap_or(1), 1);
    }
}
'''
        self.assertEqual(self.check(code), [], self.check(code))

    def test_sim_forbidden_tokens_detected(self):
        self.assertIn("NO_FLOAT_TYPES", self.rule_ids("fn f(x: f32) {}"))
        self.assertIn("NO_FLOAT_LITERALS", self.rule_ids("let x = 1.5;"))
        self.assertIn("NO_FLOAT_LITERALS", self.rule_ids("let x = 1e3;"))
        self.assertIn("NO_HASH_MAPS", self.rule_ids("let m: HashMap<u32, u32> = HashMap::new();"))
        self.assertIn("NO_INTERIOR_MUTABILITY", self.rule_ids("let c: Cell<u32> = Cell::new(1);"))
        self.assertIn("NO_WALL_CLOCK", self.rule_ids("let t = std::time::Instant::now();"))
        self.assertIn("NO_UNWRAP_EXPECT", self.rule_ids("let x = opt.unwrap();"))
        self.assertIn("NO_UNWRAP_EXPECT", self.rule_ids("let x = opt.expect(\"bad\");"))
        self.assertNotIn("NO_UNWRAP_EXPECT", self.rule_ids("let x = opt.unwrap_or(5);"))
        self.assertIn("NO_STUBS", self.rule_ids("fn f() { todo!(); }"))
        self.assertIn("NO_UNSAFE", self.rule_ids("unsafe { do_thing(); }"))

    def test_range_operator_and_hex_exponents_not_float_literals(self):
        code = "fn f() { for i in 0..10 { let _ = i; } let h = 0xDEAD_BEEFu64; let y = 1_000; }"
        self.assertNotIn("NO_FLOAT_LITERALS", self.rule_ids(code))

    def test_ignore_attribute_and_debug_assert_side_effects(self):
        self.assertIn("NO_IGNORED_TESTS", self.rule_ids("#[ignore]\nfn t() {}"))
        self.assertIn("DEBUG_ASSERT_SIDE_EFFECT", self.rule_ids("debug_assert!(map.insert(1, 2).is_none());"))
        self.assertIn("DEBUG_ASSERT_SIDE_EFFECT", self.rule_ids("debug_assert_eq!(x += 1, 2);"))
        self.assertNotIn("DEBUG_ASSERT_SIDE_EFFECT", self.rule_ids("debug_assert!(count <= max_count);"))

    def test_excuse_comment_needs_both_length_and_excuse_words(self):
        long_excuse = "// " + " ".join(["This workaround is temporary and should be fine for now."] * 6)
        self.assertIn("EXCUSE_COMMENT", self.rule_ids(long_excuse + "\nfn ok() {}"))
        short_excuse = "// Temporary workaround for edge case."
        self.assertNotIn("EXCUSE_COMMENT", self.rule_ids(short_excuse + "\nfn ok() {}"))
        long_clean = "// " + " ".join(["Explicit deterministic fixed-point conversion preserves rounding symmetry."] * 8)
        self.assertNotIn("EXCUSE_COMMENT", self.rule_ids(long_clean + "\nfn ok() {}"))

    def test_gdext_std_fs_forbidden_but_other_crates_allowed(self):
        self.assertIn("NO_STD_FS_BRIDGE", self.rule_ids("let b = std::fs::read(p);", crate="lc-gdext"))
        self.assertNotIn("NO_STD_FS_BRIDGE", self.rule_ids("let b = std::fs::read(p);", crate="lc-data"))

    def test_locked_manifest_hash_verification(self):
        payload = b'{"hello": 1}\n'
        f = self.root / "docs" / "scenario.json"
        f.parent.mkdir(parents=True)
        f.write_bytes(payload)
        digest = hashlib.sha256(payload).hexdigest()
        manifest = self.root / "manifest.json"
        manifest.write_text(json.dumps({"files": {"docs/scenario.json": digest}}), encoding="utf-8")
        self.assertEqual(rg.check_locked_manifest(manifest, self.root), [])
        f.write_bytes(b'{"hello": 2}\n')
        errs = rg.check_locked_manifest(manifest, self.root)
        self.assertEqual(len(errs), 1)
        self.assertIn("hash mismatch", errs[0])

    def test_escaped_backslash_char_literal_does_not_hide_unwrap(self):
        code = (
            "fn f() {\n"
            " let c = '\\\\';\n"
            " let r = opt.unwrap();\n"
            " let s: &'a str = \"a\";\n"
            "}\n"
        )
        self.assertIn("NO_UNWRAP_EXPECT", self.rule_ids(code))
        tokens, _ = rg.lex_rust("let c = '\\\\';")
        self.assertEqual(
            [(t.kind, t.text) for t in tokens],
            [("ident", "let"), ("ident", "c"), ("punct", "="), ("char", "'\\\\'"), ("punct", ";")],
        )

    def test_brace_and_escape_char_literals_do_not_leak_punctuation(self):
        code = (
            "#[cfg(test)]\n"
            "mod tests { const A: char = '{'; const B: char = '}'; }\n"
            "fn secret() { let x: f32 = 1.5; }\n"
        )
        rules = self.rule_ids(code)
        self.assertIn("NO_FLOAT_TYPES", rules)
        self.assertIn("NO_FLOAT_LITERALS", rules)

        clean = (
            "fn f<'a>(s: &'a str) -> &'a str {\n"
            " let c1 = '\"'; let c2 = '\\n'; let c3 = '\\u{1f32}'; let b1 = b'{';\n"
            " 'outer: loop { break 'outer; }\n"
            " s\n"
            "}\n"
        )
        self.assertEqual(self.check(clean), [], self.check(clean))

    def test_raw_and_prefixed_c_byte_strings_hide_contents(self):
        code = (
            'const S: &core::ffi::CStr = cr#"a"b"#;\n'
            "fn bad() { let x: f32 = 1.0; }\n"
            "const Q: char = '\"';\n"
        )
        rules = self.rule_ids(code)
        self.assertIn("NO_FLOAT_TYPES", rules)
        self.assertIn("NO_FLOAT_LITERALS", rules)

        self.assertEqual(
            self.check('const S: &str = r#"foo"bar unwrap() 1.5 f32"#;\nfn ok() {}\n'),
            [],
        )
        self.assertEqual(
            self.check('fn ok() { let _ = cr"unwrap() f32 1.5"; }\n'),
            [],
        )
        byte_code = 'fn g() { let a = b"ignore unwrap() f32 1.5"; let x: f32 = 1.5; }\n'
        rules = self.rule_ids(byte_code)
        self.assertIn("NO_FLOAT_TYPES", rules)
        self.assertIn("NO_FLOAT_LITERALS", rules)
        cstr_code = 'fn h() { let a = c"unwrap() f32 1.5"; let y: f64 = 2.0; }\n'
        rules = self.rule_ids(cstr_code)
        self.assertIn("NO_FLOAT_TYPES", rules)
        self.assertIn("NO_FLOAT_LITERALS", rules)

    def test_trailing_dot_exponent_and_suffix_float_literals_detected(self):
        for stmt in (
            "let x = 1.;",
            "let y = 1.e3;",
            "let z = 1.5;",
            "let w = 1e3;",
            "let v = 1f32;",
            "let q = 1.f64;",
        ):
            code = f"fn f() {{ {stmt} }}\n"
            self.assertIn("NO_FLOAT_LITERALS", self.rule_ids(code), stmt)

    def test_hex_ranges_char_and_integer_method_not_float_literals(self):
        for lit in ("0x1f32", "0xDEAD_BEEF32u64", "0xf32", "0xff64", "0x1e3"):
            code = f"fn f() {{ let x = {lit}; }}\n"
            rules = self.rule_ids(code)
            self.assertNotIn("NO_FLOAT_LITERALS", rules, lit)
            self.assertNotIn("NO_FLOAT_TYPES", rules, lit)

        char_code = "fn f() { let c = '\\u{1f32}'; }\n"
        self.assertEqual(self.check(char_code), [], self.check(char_code))

        ranges_code = "fn f() { let a = 0..10; let b = 0..=10; let c = 1.max(2); }\n"
        rules = self.rule_ids(ranges_code)
        self.assertNotIn("NO_FLOAT_LITERALS", rules)
        self.assertEqual(self.check(ranges_code), [], self.check(ranges_code))

    def test_float_type_aliases_c_float_c_double_flagged(self):
        self.assertIn(
            "NO_FLOAT_TYPES",
            self.rule_ids("use core::ffi::c_float;\nfn f() -> c_float { 0 as c_float }\n"),
        )
        self.assertIn(
            "NO_FLOAT_TYPES",
            self.rule_ids("fn g(x: c_double) -> c_double { x }\n"),
        )
        self.assertNotIn("NO_FLOAT_TYPES", self.rule_ids("fn h(x: c_int) -> c_int { x }\n"))

    def test_ufcs_unwrap_expect_flagged_and_or_variants_clean(self):
        self.assertIn(
            "NO_UNWRAP_EXPECT",
            self.rule_ids("fn f(o: Option<u32>) -> u32 { Option::unwrap(o) }\n"),
        )
        self.assertIn(
            "NO_UNWRAP_EXPECT",
            self.rule_ids('fn f(r: Result<u32, ()>) -> u32 { Result::expect(r, "x") }\n'),
        )
        self.assertIn(
            "NO_UNWRAP_EXPECT",
            self.rule_ids("fn f(x: u32) -> u32 { unwrap(x) }\n"),
        )
        clean = (
            "fn f(o: Option<u32>) -> u32 {\n"
            " let a = o.unwrap_or(5);\n"
            " let b = o.unwrap_or_else(|| 0);\n"
            " let c = o.unwrap_or_default();\n"
            " let d = Option::unwrap_or(o, 0);\n"
            " a + b + c + d\n"
            "}\n"
        )
        self.assertNotIn("NO_UNWRAP_EXPECT", self.rule_ids(clean))

    def test_debug_assert_delimiters_nested_and_expanded_mutators(self):
        flagged = [
            "debug_assert![map.insert(1, 2).is_none()];",
            "debug_assert!{ { w.step_tick(); true } };",
            "debug_assert!(m.entry(1).or_insert(2) == &2);",
            "debug_assert!(v.swap(0, 1));",
            "debug_assert!(v.retain(|x| *x > 0));",
            "debug_assert!(w.apply_command(cmd));",
            "debug_assert!(w.write(buf));",
            "debug_assert!(e.try_spawn());",
            "debug_assert!(s.set_pos(1, 2));",
            "debug_assert!(c.add_energy(5));",
            "debug_assert!(r.resize(10, 0));",
            "debug_assert!({ v.push(1); true });",
            "debug_assert!([map.insert(1, 2)].len() > 0);",
        ]
        for code in flagged:
            self.assertIn("DEBUG_ASSERT_SIDE_EFFECT", self.rule_ids(code), code)

        clean = [
            "debug_assert!(map.contains_key(&k));",
            "debug_assert!(count <= max);",
            "debug_assert_eq!(a, b);",
            "debug_assert!(a == b);",
            "debug_assert_ne!(a, b);",
            "debug_assert!([1, 2].iter().all(|x| (*x) > 0));",
            "debug_assert_eq!(x.y(1), 2);",
        ]
        for code in clean:
            self.assertNotIn("DEBUG_ASSERT_SIDE_EFFECT", self.rule_ids(code), code)

    def test_ignored_tests_cfg_attr_and_normal_attrs(self):
        self.assertIn("NO_IGNORED_TESTS", self.rule_ids("#[ignore]\nfn t() {}\n"))
        self.assertIn("NO_IGNORED_TESTS", self.rule_ids("#[cfg_attr(test, ignore)]\nfn t() {}\n"))
        self.assertIn(
            "NO_IGNORED_TESTS",
            self.rule_ids('#[cfg_attr(not(test), ignore = "why")]\nfn t() {}\n'),
        )
        self.assertNotIn("NO_IGNORED_TESTS", self.rule_ids("#[test]\nfn t() {}\n"))
        self.assertNotIn("NO_IGNORED_TESTS", self.rule_ids("#[allow(dead_code)]\nfn f() {}\n"))

    def test_test_files_and_test_items_skip_production_bans(self):
        body = (
            "fn f() {\n"
            " let x: f32 = 1.0;\n"
            " let y = Some(1).unwrap();\n"
            " let m: HashMap<u32, u32> = HashMap::new();\n"
            "}\n"
            "#[test]\n"
            "fn t() {}\n"
        )
        self.assertEqual(self.check_path("crates/lc-sim/tests/integration.rs", body), [])
        self.assertEqual(self.check_path("crates/lc-sim/src/tests.rs", body), [])

        prod = self.check_path("crates/lc-sim/src/lib.rs", body)
        prod_rules = {rule for _, rule, _ in prod}
        for rule in ("NO_FLOAT_TYPES", "NO_FLOAT_LITERALS", "NO_UNWRAP_EXPECT", "NO_HASH_MAPS"):
            self.assertIn(rule, prod_rules)

        top_test = "#[test]\nfn t() { let x: f32 = 1.0; let y = Some(1).unwrap(); }\n"
        self.assertEqual(self.check_path("crates/lc-sim/src/lib.rs", top_test), [])

        cfg_forms = (
            "#[cfg(test)]\n"
            "mod tests { fn t() { let x: f32 = 1.0; let y = Some(1).unwrap(); } }\n"
            '#[cfg(all(test, feature = "x"))]\n'
            "mod more_tests { fn u() { let z: f64 = 2.0; } }\n"
            "#[cfg(test)]\n"
            "mod semi_tests;\n"
            "fn prod() { let x: f32 = 1.0; }\n"
        )
        rules = {rule for _, rule, _ in self.check_path("crates/lc-sim/src/lib.rs", cfg_forms)}
        self.assertIn("NO_FLOAT_TYPES", rules)
        self.assertIn("NO_FLOAT_LITERALS", rules)

        long_excuse = "// " + " ".join(["This workaround is temporary and should be fine for now."] * 6)
        test_file_bad = "#[ignore]\nfn t() {}\n" + long_excuse + "\n"
        rules = {rule for _, rule, _ in self.check_path("crates/lc-sim/tests/bad.rs", test_file_bad)}
        self.assertIn("NO_IGNORED_TESTS", rules)
        self.assertIn("EXCUSE_COMMENT", rules)

    def test_gdext_std_fs_imports_and_rooted_fs_flagged(self):
        cases = [
            "use std::{fs};\nfn f(p: &str) { let _ = fs::read(p); }\n",
            "use std::fs as filesystem;\nfn f() {}\n",
            "fn f(p: &str) { let _ = std::fs::read(p); }\n",
            "fn f(p: &str) { let _ = fs::read(p); }\n",
        ]
        for code in cases:
            self.assertIn("NO_STD_FS_BRIDGE", self.rule_ids(code, crate="lc-gdext"), code)
        clean = (
            "use std::collections::BTreeMap;\n"
            'fn f() { let name = String::new(); let s = "std::fs::read"; let _ = (name, s); }\n'
        )
        self.assertEqual(self.check(clean, crate="lc-gdext"), [], self.check(clean, crate="lc-gdext"))

    def test_gdext_std_fs_multihop_alias_bypass_detected(self):
        cases = [
            "use std as s;\nuse s::fs as f;\nfn prod(p: &str) { let _ = f::read(p); }\n",
            "use std::fs as filesystem;\nfn f(p: &str) { let _ = filesystem::read(p); }\n",
            "use std::{fs};\nfn f(p: &str) { let _ = fs::read(p); }\n",
            "fn f(p: &str) { let _ = std::fs::read(p); }\n",
            "use std as s;\nfn f(p: &str) { let _ = s::fs::read(p); }\n",
            "use std::fs as filesystem;\nfn f() {}\n",
        ]
        for code in cases:
            self.assertIn("NO_STD_FS_BRIDGE", self.rule_ids(code, crate="lc-gdext"), code)
        reverse_chain = (
            "use a::fs as f;\n"
            "use std as s;\n"
            "use s as a;\n"
            "fn prod(p: &str) { let _ = f::read(p); }\n"
        )
        self.assertIn("NO_STD_FS_BRIDGE", self.rule_ids(reverse_chain, crate="lc-gdext"))
        clean = (
            "use std::collections::BTreeMap;\n"
            "use std as s;\n"
            "use godot::classes::FileAccess;\n"
            "fn f() {\n"
            "    let fs_count = 3;\n"
            "    let _ = fs_count;\n"
            "    let _ = FileAccess::file_exists(\"x\");\n"
            "    let _ = s::collections::BTreeMap::<u32, u32>::new();\n"
            "}\n"
        )
        self.assertEqual(self.check(clean, crate="lc-gdext"), [], self.check(clean, crate="lc-gdext"))

    def test_cfg_not_test_and_complex_cfg_are_checked_not_stripped(self):
        not_test = "#[cfg(not(test))]\nfn bad() { let x: f32 = 1.0; }\n"
        rules = self.rule_ids(not_test)
        self.assertIn("NO_FLOAT_TYPES", rules)
        self.assertIn("NO_FLOAT_LITERALS", rules)

        any_test = "#[cfg(any(test, unix))]\nfn bad() { Some(1).unwrap(); }\n"
        self.assertIn("NO_UNWRAP_EXPECT", self.rule_ids(any_test))

        all_test = '#[cfg(all(test, feature = "x"))]\nfn bad() { let x: f64 = 2.0; }\n'
        rules = self.rule_ids(all_test)
        self.assertIn("NO_FLOAT_TYPES", rules)
        self.assertIn("NO_FLOAT_LITERALS", rules)

        # Exact #[cfg(test)] and #[test] items remain stripped (clean controls).
        self.assertEqual(
            self.check("#[cfg(test)]\nfn helper() { let x: f32 = 1.0; }\nfn prod() {}\n"),
            [],
        )
        self.assertEqual(
            self.check("#[test]\nfn t() { let x: f32 = 1.0; Some(1).unwrap(); }\nfn prod() {}\n"),
            [],
        )

    def test_cfg_test_stripper_handles_arrays_struct_fields_enum_variants_and_macros(self):
        static_case = (
            "#[cfg(test)]\n"
            "static E: [f32; 4] = [1.0, 2.0, 3.0, 4.0];\n"
            "fn prod() {}\n"
        )
        self.assertEqual(self.check(static_case), [], self.check(static_case))

        struct_case = (
            "struct S {\n"
            "    #[cfg(test)]\n"
            "    a: u32,\n"
            "}\n"
            "fn bad() { let x: f32 = 1.0; }\n"
        )
        res = self.check(struct_case)
        rules = {r for _, r, _ in res}
        self.assertIn("NO_FLOAT_TYPES", rules)
        self.assertTrue(any(line == 5 for line, _, _ in res), res)

        enum_case = (
            "enum E {\n"
            "    #[cfg(test)]\n"
            "    V(f32),\n"
            "    W(u8),\n"
            "}\n"
            "fn bad() { let y: f64 = 1.0; }\n"
        )
        res = self.check(enum_case)
        rules = {r for _, r, _ in res}
        self.assertIn("NO_FLOAT_TYPES", rules)
        self.assertIn("NO_FLOAT_LITERALS", rules)
        self.assertTrue(any("f64" in msg for _, r, msg in res if r == "NO_FLOAT_TYPES"), res)
        self.assertFalse(any("f32" in msg for _, r, msg in res if r == "NO_FLOAT_TYPES"), res)

        macro_case = (
            "macro_rules! foo { ($($t:tt)*) => {}; }\n"
            "#[cfg(test)]\n"
            "foo!({ 1 }, f32);\n"
            "fn ok() {}\n"
        )
        self.assertEqual(self.check(macro_case), [], self.check(macro_case))

        result_sig = (
            "#[test]\nfn t() -> Result<(), [u8; 4]> { let x: f32 = 1.0; let _ = x; Ok([]) }\nfn ok() {}\n"
        )
        self.assertEqual(self.check(result_sig), [], self.check(result_sig))

        # Non-vacuous generic signature tests: bodies contain banned tokens that MUST be
        # stripped, and trailing production code after them must still be scanned.
        generic_cases = [
            "#[test]\nfn t() -> Result<(), String> { let _ = Some(1).unwrap(); Ok(()) }\n",
            "#[cfg(test)]\nfn helper<T, U>(a: T, b: U) { let x: f32 = 1.0; }\n",
            "#[test]\nfn t2() -> std::result::Result<Vec<u8>, Option<String>> { panic!(\"boom\"); }\n",
            "struct S {\n    #[cfg(test)]\n    a: Result<u32, u32>,\n}\n",
            "#[test]\nfn cmp_test() -> bool { let x = 1 < 2; x }\n",
        ]
        for src in generic_cases:
            self.assertEqual(self.check(src + "fn ok_prod() {}\n"), [], src)
            res_after = self.check(src + "fn bad_prod() { let y: f32 = 1.0; }\n")
            self.assertTrue(any(r == "NO_FLOAT_TYPES" for _, r, _ in res_after), (src, res_after))

        # Comparison operator `<` in a const initializer must not swallow the `;` and beyond.
        cmp_const = (
            "const A: u32 = 1;\nconst B: u32 = 2;\n"
            "#[cfg(test)]\nconst C: bool = A < B;\n"
            "fn ok_prod() {}\n"
        )
        self.assertEqual(self.check(cmp_const), [], self.check(cmp_const))
        cmp_const_bad_after = cmp_const + "fn bad_prod() { let z: f32 = 1.0; }\n"
        self.assertTrue(
            any(r == "NO_FLOAT_TYPES" for _, r, _ in self.check(cmp_const_bad_after))
        )

    def test_raw_identifiers_do_not_match_keywords(self):
        self.assertEqual(self.check("fn r#unsafe() {}\n"), [])
        self.assertEqual(self.check("fn r#type() { let r#f32 = 1; let _ = r#f32; }\n"), [])
        self.assertNotIn("NO_UNSAFE", self.rule_ids("fn r#unsafe() {}\n"))
        self.assertIn("NO_UNSAFE", self.rule_ids("unsafe { do_thing(); }\n"))

        ident_toks, _ = rg.lex_rust("fn r#unsafe() {}")
        self.assertEqual(ident_toks[1].kind, "ident")
        self.assertEqual(ident_toks[1].text, "r#unsafe")

        tokens, _ = rg.lex_rust('let s = r#"a"b"#;')
        self.assertEqual(tokens[3].kind, "str")
        self.assertEqual(tokens[3].text, 'r#"a"b"#')

    def test_non_doc_slash_star_comments_not_treated_as_doc(self):
        sentence = "This workaround is temporary and should be fine for now."
        long_text = " ".join([sentence] * 6)

        self.assertIn("EXCUSE_COMMENT", self.rule_ids("//// " + long_text + "\nfn ok() {}\n"))
        self.assertIn("EXCUSE_COMMENT", self.rule_ids("/*** " + long_text + " */\nfn ok() {}\n"))
        self.assertIn("EXCUSE_COMMENT", self.rule_ids("// " + long_text + "\nfn ok() {}\n"))
        self.assertIn("EXCUSE_COMMENT", self.rule_ids("/* " + long_text + " */\nfn ok() {}\n"))

        self.assertNotIn("EXCUSE_COMMENT", self.rule_ids("/// " + long_text + "\nfn ok() {}\n"))
        self.assertNotIn("EXCUSE_COMMENT", self.rule_ids("//! " + long_text + "\nfn ok() {}\n"))
        self.assertNotIn("EXCUSE_COMMENT", self.rule_ids("/** " + long_text + " */\nfn ok() {}\n"))
        self.assertNotIn("EXCUSE_COMMENT", self.rule_ids("/*! " + long_text + " */\nfn ok() {}\n"))

    def test_debug_assert_bare_prefix_mutator_calls_flagged(self):
        for code in (
            "debug_assert!(set_foo(3));",
            "debug_assert!(add_energy(5));",
            "debug_assert!(apply_damage(1));",
            "debug_assert!(spawn_unit(1));",
            "debug_assert!(clear_cache());",
            "debug_assert!(remove_item(2));",
            "debug_assert!(x.set_foo(3));",
            "debug_assert!{ { w.step_tick(); true } }",
        ):
            self.assertIn("DEBUG_ASSERT_SIDE_EFFECT", self.rule_ids(code), code)
        for code in (
            "debug_assert!(contains_key(&k));",
            "debug_assert!(max_count > 0);",
            "debug_assert_eq!(a, b);",
            "debug_assert!(a == b);",
            "debug_assert!(key_exists(&k));",
        ):
            self.assertNotIn("DEBUG_ASSERT_SIDE_EFFECT", self.rule_ids(code), code)

    def _run_verify_phase0_mocked(self, godot_run_stdout: str):
        vp = load_verify_phase0_module()
        calls = []

        def fake_run(cmd, **kwargs):
            argv = [str(c) for c in cmd]
            joined = " ".join(argv)
            calls.append(argv)
            if "fmt" in argv:
                return subprocess.CompletedProcess(argv, 0, "", "")
            if "clippy" in argv:
                return subprocess.CompletedProcess(argv, 0, "", "")
            if "test" in argv and "--workspace" in argv:
                return subprocess.CompletedProcess(
                    argv,
                    0,
                    "test result: ok. 25 passed; 0 failed; 0 ignored\n",
                    "",
                )
            if "review_guard.py" in joined:
                return subprocess.CompletedProcess(argv, 0, "review_guard: OK\n", "")
            if "hash-trace" in argv:
                return subprocess.CompletedProcess(argv, 0, "FINAL\tabc123\n", "")
            if "unittest" in argv:
                return subprocess.CompletedProcess(argv, 0, "", "Ran 40 tests in 0.1s\n\nOK\n")
            if "--import" in argv:
                return subprocess.CompletedProcess(argv, 0, "Godot import ok\n", "")
            if "--quit-after" in argv:
                return subprocess.CompletedProcess(argv, 0, godot_run_stdout, "")
            raise AssertionError(f"unexpected command: {argv}")

        written = []

        def fake_write_text(path_self, data, *args, **kwargs):
            written.append((str(path_self), data))
            return len(data)

        stdout_buf = io.StringIO()
        with mock.patch.object(vp, "find_cargo", return_value="cargo"), \
             mock.patch.object(vp, "find_godot", side_effect=lambda explicit: "godot"), \
             mock.patch.object(vp.subprocess, "run", side_effect=fake_run), \
             mock.patch.object(Path, "write_text", fake_write_text), \
             mock.patch.object(Path, "mkdir", lambda *a, **k: None), \
             mock.patch.dict(os.environ, {}, clear=False), \
             redirect_stdout(stdout_buf):
            rc = vp.main([])
        return rc, written, calls, stdout_buf.getvalue()

    def test_verify_phase0_mocked_all_pass_no_duplicates_and_no_write_disk(self):
        rc, written, calls, out = self._run_verify_phase0_mocked("LiberatedCommander sim core ready\n")
        self.assertEqual(rc, 0, out)
        self.assertEqual(len(written), 1, out)
        self.assertGreater(len(calls), 0)
        report_path, data = written[0]
        self.assertTrue(report_path.endswith("phase0_report.json"))
        report = json.loads(data)
        self.assertTrue(report["all_passed"])
        results = report["results"]
        names = [r["name"] for r in results]
        self.assertEqual(len(names), len(set(names)), names)
        self.assertEqual(len(results), 9, names)
        for r in results:
            for key in ("name", "passed", "exit_code", "stdout", "stderr"):
                self.assertIn(key, r)
            self.assertIsInstance(r["stdout"], str)
            self.assertIsInstance(r["stderr"], str)
        self.assertTrue(all(r["passed"] for r in results))

    def test_verify_phase0_mocked_godot_failure_reports_without_keyerror(self):
        rc, written, calls, out = self._run_verify_phase0_mocked(
            "LiberatedCommander sim core ready\nERROR: injected failure\n"
        )
        self.assertEqual(rc, 1, out)
        self.assertEqual(len(written), 1, out)
        report = json.loads(written[0][1])
        self.assertFalse(report["all_passed"])
        failed = [r["name"] for r in report["results"] if not r["passed"]]
        self.assertEqual(failed, ["Godot headless boot & SimRoot smoke"])
        godot_res = next(r for r in report["results"] if r["name"] == "Godot headless boot & SimRoot smoke")
        self.assertIn("stdout", godot_res)
        self.assertIn("stderr", godot_res)
        self.assertIn("ERROR: injected failure", godot_res["stdout"])

    def test_excuse_comment_docs_block_comments_and_adjacency(self):
        sentence = "This workaround is temporary and should be fine for now."
        long_line = "// " + " ".join([sentence] * 6)
        long_doc = "/// " + " ".join([sentence] * 6)
        long_block_doc = "/** " + " ".join([sentence] * 6) + " */"

        self.assertIn("EXCUSE_COMMENT", self.rule_ids(long_line + "\nfn ok() {}\n"))
        self.assertNotIn("EXCUSE_COMMENT", self.rule_ids(long_doc + "\nfn ok() {}\n"))
        self.assertNotIn("EXCUSE_COMMENT", self.rule_ids(long_block_doc + "\nfn ok() {}\n"))

        self.assertIn(
            "EXCUSE_COMMENT",
            self.rule_ids("/** doc */\n" + long_line + "\nfn ok() {}\n"),
        )

        plain_then_doc = (
            "// Plain line.\n"
            + "/// " + " ".join([sentence] * 6) + "\n"
            + "fn ok() {}\n"
        )
        self.assertNotIn("EXCUSE_COMMENT", self.rule_ids(plain_then_doc))

        block_excuse = "/* " + " ".join([sentence] * 6) + " */\nfn ok() {}\n"
        self.assertIn("EXCUSE_COMMENT", self.rule_ids(block_excuse))
        starred_block = (
            "/*\n"
            + "\n".join(" * " + sentence for _ in range(6))
            + "\n */\nfn ok() {}\n"
        )
        self.assertIn("EXCUSE_COMMENT", self.rule_ids(starred_block))

        two_short = " ".join([sentence] * 3)
        adjacent = "// " + two_short + "\n// " + two_short + "\nfn ok() {}\n"
        self.assertIn("EXCUSE_COMMENT", self.rule_ids(adjacent))
        separated = "// " + two_short + "\n\n// " + two_short + "\nfn ok() {}\n"
        self.assertNotIn("EXCUSE_COMMENT", self.rule_ids(separated))

    def test_verify_phase0_godot_error_scan_covers_import_and_run_outputs(self):
        vp = load_verify_phase0_module()
        self.assertFalse(hasattr(vp, "run_cmd"), "dead run_cmd helper should be removed")
        self.assertEqual(
            vp.find_godot_error_lines(("Godot Engine v4 clean output", "LiberatedCommander sim core ready")),
            [],
        )
        for bad_line in (
            "SCRIPT ERROR: Invalid call",
            "USER ERROR: Unable to load",
            "ERROR: failed to load scene",
            "Parse Error: unexpected token",
            "Failed to load GDExtension",
        ):
            self.assertTrue(vp.find_godot_error_lines(("clean import output", bad_line)), bad_line)
            self.assertTrue(vp.find_godot_error_lines((bad_line, "clean run output")), bad_line)
        self.assertEqual(vp.find_godot_error_lines(("no errors detected here", "")), [])

        source = (REPO_ROOT / "scripts" / "verify_phase0.py").read_text(encoding="utf-8")
        self.assertIn("find_godot_error_lines((import_out, godot_out))", source)
        self.assertIn("import_out = p_import.stdout", source)

    def test_current_workspace_passes_review_guard(self):
        violations = []
        for p in rg.discover_rust_files(REPO_ROOT):
            for line, rule, msg in rg.check_rust_file(p, p.read_text(encoding="utf-8")):
                violations.append(f"{p}:{line}: {rule}: {msg}")
        self.assertEqual(violations, [])


if __name__ == "__main__":
    unittest.main()
