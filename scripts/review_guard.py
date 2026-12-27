#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Static adversarial-review machine gate for LiberatedCommander's Rust workspace.

Implements PLAN.md §13.4 / §13.7 mechanical rules:
- No todo!/unimplemented! in non-test code, no #[ignore] anywhere.
- No unsafe, floats (f32/f64/c_float/c_double or float literals), HashMap/HashSet,
  interior mutability (Cell/RefCell), wall-clock time, or unwrap()/expect() in pure
  sim/math non-test code.
- No side effects inside debug_assert! macros.
- No paragraph-long workaround excuse comments.
- No std::fs in lc-gdext (use Godot FileAccess/DirAccess so .pck exports work).
- Optional SHA-256 manifest verification for locked test/oracle files.

Uses a small Rust lexer (strips comments/strings, understands raw strings, byte/C
strings, char literals vs lifetimes, numeric range `..` vs decimal points and float
suffixes) so rules never false-positive on strings or comments.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable, List, Optional, Sequence, Tuple

PURE_CRATES = {"lc-data", "lc-math", "lc-net", "lc-sim", "lc-soak"}
SIM_PURE_CRATES = {"lc-math", "lc-sim"}

FLOAT_TYPE_NAMES = ("f32", "f64", "c_float", "c_double")

MUTATING_METHOD_NAMES = {
    "insert",
    "remove",
    "push",
    "push_back",
    "pop",
    "pop_front",
    "pop_back",
    "clear",
    "spawn",
    "despawn",
    "emit",
    "step_tick",
    "step_ticks",
    "enqueue_command",
    "deposit",
    "try_spend",
    "next_u64",
    "next_u32_below",
    "next_fixed_unit",
    "or_insert",
    "or_insert_with",
    "or_default",
    "swap",
    "swap_remove",
    "retain",
    "drain",
    "truncate",
    "resize",
    "resize_with",
    "extend",
    "append",
    "sort",
    "sort_by",
    "sort_unstable",
    "sort_unstable_by",
    "write",
    "apply",
    "apply_command",
    "cast_power",
    "try_spawn",
    "add",
    "set_pos",
    "set_health",
}

MUTATING_METHOD_PREFIXES = ("set_", "add_", "apply_", "spawn_", "clear_", "remove_")

EXCUSE_RE = re.compile(
    r"\b(workaround|hack|stub|temporarily|for now|should be fine|simplif\w*|pretend|placeholder|justified because)\b",
    re.IGNORECASE,
)

ASSIGN_OPS = {"=", "+=", "-=", "*=", "/=", "%=", "|=", "&=", "^=", "<<=", ">>="}

DELIM_PAIRS = {"(": ")", "[": "]", "{": "}"}
CLOSE_DELIMS = (")", "]", "}")


@dataclass
class Token:
    kind: str  # ident, num, float, char, str, lifetime, punct
    text: str
    line: int


@dataclass
class CommentBlock:
    line: int
    text: str
    end_line: int
    kind: str = "line"  # "line" or "block"
    is_doc: bool = False


class LexError(Exception):
    pass


def lex_rust(src: str) -> Tuple[List[Token], List[CommentBlock]]:
    """Tokenize Rust into code tokens (no comments/strings) plus comment blocks."""
    tokens: List[Token] = []
    comments: List[CommentBlock] = []
    i = 0
    n = len(src)
    line = 1

    def is_ident_start(ch: str) -> bool:
        return ch.isalpha() or ch == "_"

    def is_ident_char(ch: str) -> bool:
        return ch.isalnum() or ch == "_"

    def scan_normal_string(start: int, quote_pos: int, start_line: int) -> int:
        nonlocal line
        j = quote_pos + 1
        while j < n and src[j] != '"':
            if src[j] == "\\":
                if j + 1 < n and src[j + 1] == "\n":
                    line += 1
                j += 2
                continue
            if src[j] == "\n":
                line += 1
            j += 1
        if j >= n:
            raise LexError(f"unterminated string at line {start_line}")
        j += 1
        tokens.append(Token("str", src[start:j], start_line))
        return j

    def try_scan_char(q: int) -> Optional[int]:
        """If src[q:] starts a valid char literal, return index after closing quote."""
        if q + 1 >= n:
            return None
        if src[q + 1] == "\\":
            j = q + 2
            if j >= n or src[j] == "\n":
                return None
            if src[j] == "u" and j + 1 < n and src[j + 1] == "{":
                k = j + 2
                while k < n and src[k] != "}" and src[k] != "\n" and (k - q) <= 16:
                    k += 1
                if k >= n or src[k] != "}" or (k - q) > 16:
                    return None
                j = k + 1
            elif src[j] == "x":
                j += 3  # 'x' plus two hex digits
                if j > n:
                    return None
            else:
                j += 1
            if j < n and src[j] == "'" and (j - q) <= 16:
                return j + 1
            return None
        if q + 2 < n and src[q + 1] != "\n" and src[q + 1] != "'" and src[q + 2] == "'":
            return q + 3
        return None

    while i < n:
        ch = src[i]

        # Whitespace
        if ch.isspace():
            if ch == "\n":
                line += 1
            i += 1
            continue

        # Line comment (incl. /// and //! doc comments; //// is NOT a doc comment)
        if src.startswith("//", i):
            start_line = line
            j = src.find("\n", i)
            if j == -1:
                j = n
            rest = src[i + 2 : j]
            is_doc = rest.startswith("!") or (rest.startswith("/") and not rest.startswith("//"))
            comments.append(CommentBlock(start_line, rest, start_line, "line", is_doc))
            i = j
            continue

        # Block comment (nested; /*! and /** are doc comments)
        if src.startswith("/*", i):
            start_line = line
            depth = 1
            j = i + 2
            while j < n and depth > 0:
                if src.startswith("/*", j):
                    depth += 1
                    j += 2
                elif src.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    if src[j] == "\n":
                        line += 1
                    j += 1
            if depth != 0:
                raise LexError(f"unterminated block comment at line {start_line}")
            raw_block = src[i:j]
            inner = src[i + 2 : j - 2]
            is_doc = raw_block.startswith("/*!") or (
                raw_block.startswith("/**")
                and not raw_block.startswith("/***")
                and raw_block != "/**/"
            )
            comments.append(CommentBlock(start_line, inner, line, "block", is_doc))
            i = j
            continue

        # Raw strings: r"..." / r#"..."# / br#"..."# / cr#"..."#
        raw_prefix_len = 0
        if ch == "r":
            raw_prefix_len = 1
        elif ch in ("b", "c") and i + 1 < n and src[i + 1] == "r":
            raw_prefix_len = 2
        if raw_prefix_len:
            k = i + raw_prefix_len
            hashes = 0
            while k < n and src[k] == "#":
                hashes += 1
                k += 1
            if k < n and src[k] == '"':
                close_pat = '"' + ("#" * hashes)
                end = src.find(close_pat, k + 1)
                if end == -1:
                    raise LexError(f"unterminated raw string at line {line}")
                closing_end = end + len(close_pat)
                seg = src[i:closing_end]
                tokens.append(Token("str", seg, line))
                line += seg.count("\n")
                i = closing_end
                continue

        # Normal byte/C strings: b"..." / c"..."
        if ch in ("b", "c") and i + 1 < n and src[i + 1] == '"':
            start = i
            start_line = line
            i = scan_normal_string(start, i + 1, start_line)
            continue

        # Byte/C char literal: b'{' / c'"'
        if ch in ("b", "c") and i + 1 < n and src[i + 1] == "'":
            end_idx = try_scan_char(i + 1)
            if end_idx is not None:
                tokens.append(Token("char", src[i:end_idx], line))
                i = end_idx
                continue

        # Normal string
        if ch == '"':
            start = i
            start_line = line
            i = scan_normal_string(start, i, start_line)
            continue

        # Char literal vs lifetime/label: 'a' or '\n' is char; 'a / 'outer is lifetime/label
        if ch == "'":
            end_idx = try_scan_char(i)
            if end_idx is not None:
                tokens.append(Token("char", src[i:end_idx], line))
                i = end_idx
                continue
            # Lifetime or loop label: consume 'ident
            j = i + 1
            while j < n and is_ident_char(src[j]):
                j += 1
            tokens.append(Token("lifetime", src[i:j], line))
            i = j
            continue

        # Numeric literal (handles ranges like 0..10 and float suffixes/dots)
        if ch.isdigit():
            start = i
            start_line = line
            is_radix = src.startswith(("0x", "0X", "0b", "0B", "0o", "0O"), i)
            is_float = False
            if is_radix:
                i += 2
                while i < n and (src[i].isalnum() or src[i] == "_"):
                    i += 1
            else:
                while i < n and (src[i].isdigit() or src[i] == "_"):
                    i += 1
                # Fractional / trailing-dot part: consume '.' unless it starts `..`
                # or is a method call on an integer (e.g. 1.max(2)).
                if i < n and src[i] == "." and not src.startswith("..", i):
                    consume_dot = False
                    nxt = i + 1
                    if nxt >= n:
                        consume_dot = True
                    else:
                        nc = src[nxt]
                        if nc.isdigit():
                            consume_dot = True
                        elif nc in ("e", "E"):
                            k = nxt + 1
                            if k < n and src[k] in ("+", "-"):
                                k += 1
                            if k < n and src[k].isdigit():
                                consume_dot = True
                        elif (
                            src.startswith("f32", nxt)
                            and (nxt + 3 >= n or not is_ident_char(src[nxt + 3]))
                        ) or (
                            src.startswith("f64", nxt)
                            and (nxt + 3 >= n or not is_ident_char(src[nxt + 3]))
                        ):
                            consume_dot = True
                        elif not is_ident_start(nc):
                            consume_dot = True
                    if consume_dot:
                        is_float = True
                        i += 1
                        while i < n and (src[i].isdigit() or src[i] == "_"):
                            i += 1
                # Optional exponent (1e3, 1.5e-2)
                if i < n and src[i] in ("e", "E"):
                    k = i + 1
                    if k < n and src[k] in ("+", "-"):
                        k += 1
                    if k < n and src[k].isdigit():
                        is_float = True
                        i = k + 1
                        while i < n and (src[i].isdigit() or src[i] == "_"):
                            i += 1
                # Type suffix (i32/u64/f32/f64/etc.)
                suffix_start = i
                while i < n and is_ident_char(src[i]):
                    i += 1
                if src[suffix_start:i] in ("f32", "f64"):
                    is_float = True
            tokens.append(Token("float" if is_float else "num", src[start:i], start_line))
            continue

        # Raw identifiers: r#unsafe / r#type are single ident tokens including "r#".
        if src.startswith("r#", i) and i + 2 < n and is_ident_start(src[i + 2]):
            start = i
            start_line = line
            j = i + 2
            while j < n and is_ident_char(src[j]):
                j += 1
            tokens.append(Token("ident", src[start:j], start_line))
            i = j
            continue

        # Identifiers
        if is_ident_start(ch):
            start = i
            start_line = line
            while i < n and is_ident_char(src[i]):
                i += 1
            tokens.append(Token("ident", src[start:i], start_line))
            continue

        # Multi-char punctuation
        matched = None
        for width in (3, 2):
            cand = src[i : i + width]
            if cand in (
                "<<=",
                ">>=",
                "...",
                "..=",
                "::",
                "->",
                "=>",
                "==",
                "!=",
                "<=",
                ">=",
                "&&",
                "||",
                "<<",
                ">>",
                "+=",
                "-=",
                "*=",
                "/=",
                "%=",
                "|=",
                "&=",
                "^=",
                "..",
            ):
                matched = cand
                break
        if matched is not None:
            tokens.append(Token("punct", matched, line))
            i += len(matched)
        else:
            tokens.append(Token("punct", ch, line))
            i += 1

    return tokens, comments


def _find_matching_close(tokens: Sequence[Token], open_idx: int) -> int:
    """Return index of the token matching the opener at open_idx (or last index)."""
    if open_idx >= len(tokens):
        return len(tokens) - 1
    opener = tokens[open_idx].text
    close = DELIM_PAIRS.get(opener)
    if close is None:
        return open_idx
    stack = [close]
    j = open_idx + 1
    n = len(tokens)
    while j < n:
        t = tokens[j].text
        if t in DELIM_PAIRS:
            stack.append(DELIM_PAIRS[t])
        elif t in CLOSE_DELIMS:
            if stack and t == stack[-1]:
                stack.pop()
                if not stack:
                    return j
            elif t in stack:
                while stack and stack[-1] != t:
                    stack.pop()
                if stack:
                    stack.pop()
                if not stack:
                    return j
        j += 1
    return n - 1


def _attribute_is_cfg_test(inner: Sequence[Token]) -> bool:
    """True only for an exact `#[cfg(test)]` attribute (not not(test)/all/any forms)."""
    return (
        len(inner) == 4
        and inner[0].kind == "ident"
        and inner[0].text == "cfg"
        and inner[1].text == "("
        and inner[2].kind == "ident"
        and inner[2].text == "test"
        and inner[3].text == ")"
    )


def _attribute_is_test(inner: Sequence[Token]) -> bool:
    """True for a bare #[test] attribute."""
    return len(inner) == 1 and inner[0].kind == "ident" and inner[0].text == "test"


def _looks_like_generic_open(tokens: Sequence[Token], open_idx: int) -> bool:
    """Bounded lookahead from `<` to confirm a matching `>`/`>>` before `;` or body `{`."""
    n = len(tokens)
    d_angle = 1
    d_paren = 0
    d_brack = 0
    d_brace = 0
    j = open_idx + 1
    limit = min(n, open_idx + 200)
    while j < limit:
        t = tokens[j].text
        if d_paren == 0 and d_brack == 0 and d_brace == 0:
            if t in (";", "{", "}"):
                return False
        if t == "<":
            d_angle += 1
        elif t == ">":
            d_angle -= 1
            if d_angle <= 0:
                return True
        elif t == ">>":
            d_angle -= 2
            if d_angle <= 0:
                return True
        elif t == "(":
            d_paren += 1
        elif t == ")":
            d_paren = max(0, d_paren - 1)
        elif t == "[":
            d_brack += 1
        elif t == "]":
            d_brack = max(0, d_brack - 1)
        elif t == "{":
            d_brace += 1
        elif t == "}":
            d_brace = max(0, d_brace - 1)
        j += 1
    return False


def _skip_item_after_attribute(tokens: Sequence[Token], j: int) -> int:
    """Skip the item following a stripped #[cfg(test)]/#[test] attribute.

    Starts at token index `j` right after the attribute's closing `]`. Uses a
    unified 3-depth delimiter skipper (brace/paren/bracket) that:
    - never consumes a parent-scope `}` (terminates before it, depth stays >= 0),
    - handles `;`/`,` item terminators (static arrays keep `;` inside `[...]`),
    - handles struct fields / enum variants ending in `,`,
    - handles macro calls like `foo!({ 1 }, f32);`,
    - consumes an optional trailing `;`/`,` after a balanced `{...}` item body.
    """
    n = len(tokens)
    d_brace = 0
    d_paren = 0
    d_brack = 0
    d_angle = 0
    started_top_brace = False
    while j < n:
        t = tokens[j].text
        # Terminators at brace/paren/bracket depth zero BEFORE updating depths.
        # `;` always terminates (safety bailout so malformed `<` never swallows rest of file);
        # `,` terminates only outside `<...>` generic argument lists (e.g. Result<(), E>).
        if d_brace == 0 and d_paren == 0 and d_brack == 0:
            if t == "}":
                break  # belongs to parent scope; leave it unconsumed
            if t == ";":
                j += 1
                break
            if t == "," and d_angle == 0:
                j += 1
                break
        if t == "<":
            in_header_at_zero = (
                d_angle > 0
                or (
                    not started_top_brace
                    and d_paren == 0
                    and d_brack == 0
                    and d_brace == 0
                    and j > 0
                    and tokens[j - 1].kind == "ident"
                    and tokens[j - 1].text not in ("if", "while", "return", "match")
                    and _looks_like_generic_open(tokens, j)
                )
            )
            if in_header_at_zero:
                d_angle += 1
        elif t == ">":
            d_angle = max(0, d_angle - 1)
        elif t == ">>":
            d_angle = max(0, d_angle - 2)
        if t == "{":
            d_brace += 1
            if d_paren == 0 and d_brack == 0 and d_brace == 1:
                started_top_brace = True
                d_angle = 0
            j += 1
            continue
        if t == "}":
            d_brace = max(0, d_brace - 1)
            j += 1
            if started_top_brace and d_brace == 0 and d_paren == 0 and d_brack == 0:
                if j < n and tokens[j].text in (";", ","):
                    j += 1
                break
            continue
        if t == "(":
            d_paren += 1
        elif t == ")":
            d_paren = max(0, d_paren - 1)
        elif t == "[":
            d_brack += 1
        elif t == "]":
            d_brack = max(0, d_brack - 1)
        j += 1
    return j


def strip_cfg_test_items(tokens: List[Token]) -> List[Token]:
    """Remove exact #[cfg(test)] / #[test] items (typically test modules/functions)."""
    out: List[Token] = []
    i = 0
    n = len(tokens)
    while i < n:
        if tokens[i].text == "#" and i + 1 < n and tokens[i + 1].text == "[":
            close = _find_matching_close(tokens, i + 1)
            inner = tokens[i + 2 : close]
            if _attribute_is_cfg_test(inner) or _attribute_is_test(inner):
                i = _skip_item_after_attribute(tokens, close + 1)
                continue
        out.append(tokens[i])
        i += 1
    return out


def crate_name_for(path: Path) -> str:
    parts = path.resolve().parts
    for idx, part in enumerate(parts):
        if part == "crates" and idx + 1 < len(parts):
            return parts[idx + 1]
    return ""


def is_test_file(path: Path) -> bool:
    """Files under crates/**/tests/ or named tests.rs contain test code."""
    resolved = path.resolve()
    if resolved.name == "tests.rs":
        return True
    parts = resolved.as_posix().split("/")
    if "crates" in parts:
        idx = parts.index("crates")
        if "tests" in parts[idx + 1 :]:
            return True
    return False


def extract_macro_args(tokens: Sequence[Token], start_idx: int) -> Tuple[List[Token], int]:
    """Given index at '!' return inner tokens of the macro delimiter group and next index.

    Supports `(...)`, `[...]` and `{...}` macro invocations with nested mixed delimiters.
    """
    i = start_idx + 1
    if i >= len(tokens):
        return [], start_idx
    opener = tokens[i].text
    if opener not in DELIM_PAIRS:
        return [], start_idx
    stack = [DELIM_PAIRS[opener]]
    i += 1
    inner: List[Token] = []
    n = len(tokens)
    while i < n:
        t = tokens[i].text
        if t in DELIM_PAIRS:
            stack.append(DELIM_PAIRS[t])
            inner.append(tokens[i])
        elif t in CLOSE_DELIMS:
            if not stack:
                return inner, i
            if t == stack[-1]:
                stack.pop()
                if not stack:
                    return inner, i + 1
                inner.append(tokens[i])
            elif t in stack:
                while stack and stack[-1] != t:
                    stack.pop()
                if stack:
                    stack.pop()
                if not stack:
                    return inner, i + 1
                inner.append(tokens[i])
            else:
                inner.append(tokens[i])
        else:
            inner.append(tokens[i])
        i += 1
    return inner, i


def comment_blocks_to_paragraphs(blocks: Sequence[CommentBlock]) -> List[CommentBlock]:
    """Merge adjacent non-doc `//` line comments into paragraphs."""
    merged: List[CommentBlock] = []
    for b in blocks:
        if (
            merged
            and b.kind == "line"
            and not b.is_doc
            and merged[-1].kind == "line"
            and not merged[-1].is_doc
            and merged[-1].end_line + 1 == b.line
            and merged[-1].text.strip() != ""
            and b.text.strip() != ""
        ):
            prev = merged[-1]
            merged[-1] = CommentBlock(prev.line, prev.text + " " + b.text, b.end_line, "line", False)
        else:
            merged.append(b)
    return merged


def _comment_text_for_excuse(cb: CommentBlock) -> str:
    if cb.kind == "block":
        lines = [re.sub(r"^\s*\*+\s?", "", ln) for ln in cb.text.splitlines()]
        return " ".join(lines).strip()
    return cb.text.strip()


def _attribute_contains_ident(tokens: Sequence[Token], ident: str) -> bool:
    return any(t.kind == "ident" and t.text == ident for t in tokens)


def _gdext_fs_bridge_lines(code: Sequence[Token]) -> set[int]:
    """Return lines reaching std::fs in lc-gdext, including multi-hop use aliases.

    Performs a bounded fixed-point analysis over `use` statements:
    - `use std as s;` adds `s` to std_roots.
    - `use s::fs as f;` / `use std::{fs};` add alias names to fs_aliases.
    - Flags adjacent `std_root :: fs`, any fs alias followed by `::`, and use
      statements rooted in std that import `fs`.
    """
    hits: set[int] = set()
    use_stmts: List[Tuple[int, List[Token]]] = []
    for idx, tok in enumerate(code):
        if tok.kind == "ident" and tok.text == "use":
            k = idx + 1
            while k < len(code) and code[k].text != ";":
                k += 1
            end = min(k + 1, len(code))
            use_stmts.append((tok.line, list(code[idx:end])))

    std_roots = {"std"}
    fs_aliases = {"fs"}

    for _ in range(len(use_stmts) + 1):
        changed = False
        for _, u in use_stmts:
            body = u[1:]
            if body and body[-1].text == ";":
                body = body[:-1]
            if not body:
                continue
            root_pos = 1 if body[0].text == "::" and len(body) > 1 else 0
            if root_pos >= len(body):
                continue
            root_tok = body[root_pos]
            if root_tok.kind != "ident" or root_tok.text not in std_roots:
                continue
            has_fs = any(t.kind == "ident" and t.text == "fs" for t in body)
            aliases: List[str] = []
            for a, atok in enumerate(body):
                if (
                    atok.kind == "ident"
                    and atok.text == "as"
                    and a + 1 < len(body)
                    and body[a + 1].kind == "ident"
                ):
                    aliases.append(body[a + 1].text)
            if has_fs:
                for alias in aliases:
                    if alias not in fs_aliases:
                        fs_aliases.add(alias)
                        changed = True
            else:
                # Simple root/self aliases rename std itself (e.g. `use std as s;`).
                for a, atok in enumerate(body):
                    if (
                        atok.kind == "ident"
                        and atok.text == "as"
                        and a > 0
                        and a + 1 < len(body)
                        and body[a + 1].kind == "ident"
                    ):
                        prev = body[a - 1]
                        if prev.kind == "ident" and prev.text in (root_tok.text, "self"):
                            alias = body[a + 1].text
                            if alias not in std_roots:
                                std_roots.add(alias)
                                changed = True
        if not changed:
            break

    # Import-site hits: use statements rooted in std that import `fs`.
    for use_line, u in use_stmts:
        body = u[1:]
        if body and body[-1].text == ";":
            body = body[:-1]
        if not body:
            continue
        root_pos = 1 if body[0].text == "::" and len(body) > 1 else 0
        if root_pos >= len(body):
            continue
        root_tok = body[root_pos]
        if root_tok.kind == "ident" and root_tok.text in std_roots:
            if any(t.kind == "ident" and t.text == "fs" for t in body):
                hits.add(use_line)

    n = len(code)
    for idx, tok in enumerate(code):
        if tok.kind != "ident":
            continue
        t = tok.text
        if (
            t in std_roots
            and idx + 2 < n
            and code[idx + 1].text == "::"
            and code[idx + 2].kind == "ident"
            and code[idx + 2].text == "fs"
        ):
            hits.add(tok.line)
        if (t == "fs" or t in fs_aliases) and idx + 1 < n and code[idx + 1].text == "::":
            hits.add(tok.line)
    return hits


def check_rust_file(path: Path, src: str) -> List[Tuple[int, str, str]]:
    """Return list of (line, rule_id, message) violations."""
    violations: List[Tuple[int, str, str]] = []
    try:
        all_tokens, comments = lex_rust(src)
    except LexError as exc:
        return [(1, "LEX_ERROR", str(exc))]

    crate = crate_name_for(path)
    test_file = is_test_file(path)

    # 1. Forbidden #[ignore] across all code (including tests and cfg_attr wrappers).
    for idx, tok in enumerate(all_tokens):
        if tok.text == "#" and idx + 1 < len(all_tokens) and all_tokens[idx + 1].text == "[":
            close = _find_matching_close(all_tokens, idx + 1)
            inner = all_tokens[idx + 2 : close]
            if _attribute_contains_ident(inner, "ignore"):
                violations.append((tok.line, "NO_IGNORED_TESTS", "#[ignore] is forbidden (0 tests skipped rule)"))

    # 2. Excuse paragraphs on non-doc raw comments (all code).
    for cb in comment_blocks_to_paragraphs(comments):
        if cb.is_doc:
            continue
        text = _comment_text_for_excuse(cb)
        words = re.findall(r"[A-Za-z'-]+", text)
        if len(words) >= 45 and EXCUSE_RE.search(text):
            violations.append((cb.line, "EXCUSE_COMMENT", f"long workaround/justification comment ({len(words)} words)"))

    # Test files (tests/ dirs or tests.rs) are test code: only the rules above apply.
    if test_file:
        return violations

    # Everything below applies to non-test code.
    code = strip_cfg_test_items(all_tokens)
    gdext_fs_lines = _gdext_fs_bridge_lines(code) if crate == "lc-gdext" else set()

    for idx, tok in enumerate(code):
        t = tok.text
        if t in ("todo", "unimplemented") and idx + 1 < len(code) and code[idx + 1].text == "!":
            violations.append((tok.line, "NO_STUBS", f"{t}! macro is forbidden in non-test code"))

        if crate in PURE_CRATES:
            if t == "unsafe":
                violations.append((tok.line, "NO_UNSAFE", "`unsafe` forbidden in pure crates"))

        if crate in SIM_PURE_CRATES:
            if tok.kind == "ident" and t in FLOAT_TYPE_NAMES:
                violations.append((tok.line, "NO_FLOAT_TYPES", f"float type `{t}` forbidden in sim math"))
            if t in ("HashMap", "HashSet"):
                violations.append((tok.line, "NO_HASH_MAPS", f"`{t}` forbidden (nondeterministic iteration); use BTreeMap or dense arrays"))
            if t in ("Cell", "RefCell"):
                violations.append((tok.line, "NO_INTERIOR_MUTABILITY", f"`{t}` interior mutability forbidden in deterministic state"))
            if t in ("Instant", "SystemTime"):
                violations.append((tok.line, "NO_WALL_CLOCK", f"`{t}` wall-clock time forbidden in sim"))
            if t == "std" and idx + 2 < len(code) and code[idx + 1].text == "::" and code[idx + 2].text == "time":
                violations.append((tok.line, "NO_WALL_CLOCK", "`std::time` forbidden in sim"))
            # UFCS and method calls: unwrap(...) / expect(...)
            if tok.kind == "ident" and t in ("unwrap", "expect") and idx + 1 < len(code) and code[idx + 1].text == "(":
                violations.append((tok.line, "NO_UNWRAP_EXPECT", f"{t}() forbidden in non-test sim code"))
            # Float literal check: lexer marks decimal/exponent/float-suffix literals as kind "float".
            if tok.kind == "float":
                violations.append((tok.line, "NO_FLOAT_LITERALS", f"float literal `{t}` forbidden in sim math (use Q16.16 integer ratio)"))

        if crate == "lc-gdext" and tok.line in gdext_fs_lines:
            gdext_fs_lines.discard(tok.line)
            violations.append((tok.line, "NO_STD_FS_BRIDGE", "`std::fs` forbidden in lc-gdext; use Godot FileAccess/DirAccess"))

        # debug_assert side-effect detection
        if t in ("debug_assert", "debug_assert_eq", "debug_assert_ne") and idx + 1 < len(code) and code[idx + 1].text == "!":
            inner, _ = extract_macro_args(code, idx + 1)
            for j, itok in enumerate(inner):
                if itok.text in ASSIGN_OPS:
                    violations.append((itok.line, "DEBUG_ASSERT_SIDE_EFFECT", f"assignment `{itok.text}` inside {t}! is erased in release builds"))
                    continue
                if itok.kind != "ident":
                    continue
                is_call = j + 1 < len(inner) and inner[j + 1].text == "("
                if is_call and (
                    itok.text in MUTATING_METHOD_NAMES
                    or itok.text.startswith(MUTATING_METHOD_PREFIXES)
                ):
                    violations.append((itok.line, "DEBUG_ASSERT_SIDE_EFFECT", f"mutating call `{itok.text}` inside {t}! is erased in release builds"))

    return violations


def check_locked_manifest(manifest_path: Path, root: Path) -> List[str]:
    errors: List[str] = []
    try:
        data = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        return [f"cannot read locked manifest {manifest_path}: {exc}"]
    files = data.get("files", {}) if isinstance(data, dict) else None
    if not isinstance(files, dict):
        return [f"manifest {manifest_path} must be a JSON object with a 'files' mapping"]
    for rel, expected_sha in sorted(files.items()):
        target = (root / rel).resolve()
        try:
            target.relative_to(root.resolve())
        except ValueError:
            errors.append(f"locked manifest path escapes repo root: {rel}")
            continue
        if not target.is_file():
            errors.append(f"locked file missing: {rel}")
            continue
        digest = hashlib.sha256(target.read_bytes()).hexdigest()
        if digest.lower() != str(expected_sha).lower():
            errors.append(f"locked file hash mismatch (modified without spec-oracle commit): {rel}")
    return errors


def discover_rust_files(repo_root: Path) -> List[Path]:
    crates_dir = repo_root / "crates"
    if not crates_dir.is_dir():
        return []
    return sorted(p for p in crates_dir.rglob("*.rs") if p.is_file())


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent, help="Repo root (default: parent of scripts/)")
    parser.add_argument("--files", type=Path, nargs="*", default=None, help="Specific .rs files to check (default: all crates/**/*.rs)")
    parser.add_argument("--locked-manifest", type=Path, default=None, help="JSON manifest {'files': {relpath: sha256}} of locked test/oracle files")
    args = parser.parse_args(argv)

    root = args.root.resolve()
    files = [p.resolve() for p in args.files] if args.files is not None else discover_rust_files(root)

    all_errors: List[str] = []
    for path in files:
        if not path.is_file():
            all_errors.append(f"{path}: missing file")
            continue
        src = path.read_text(encoding="utf-8")
        for line, rule, msg in check_rust_file(path, src):
            try:
                rel = path.relative_to(root).as_posix()
            except ValueError:
                rel = path.as_posix()
            all_errors.append(f"{rel}:{line}: {rule}: {msg}")

    if args.locked_manifest is not None:
        for err in check_locked_manifest(args.locked_manifest.resolve(), root):
            all_errors.append(f"LOCKED_MANIFEST: {err}")

    if all_errors:
        for err in all_errors:
            print(err, file=sys.stderr)
        print(f"review_guard: FAILED ({len(all_errors)} violation(s))", file=sys.stderr)
        return 1

    print(f"review_guard: OK ({len(files)} Rust file(s) checked)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
