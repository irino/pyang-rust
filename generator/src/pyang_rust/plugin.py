# SPDX-License-Identifier: BSD-2-Clause
"""pyang output plugin: YANG -> Rust structs for serde (RFC 7951 JSON).

Usage: pyang -f rust-serde -p <yang dir> <module>.yang ... -o generated.rs

Design rules (see README.md):
  * pyang resolves uses/augment/typedef/choice; this plugin only walks the
    resolved tree (stmt.i_children).
  * Anything this plugin cannot map faithfully to a type raises EmitError
    instead of producing a silently wrong type.
  * Constraints that are not checked are listed in the header of the output
    (leafref) or in the README (must/when/unique/...).
"""

import optparse
import re

from pyang import error, plugin
from pyang import types as pyang_types

from . import __version__

FORMAT_NAME = "rust-serde"

_INT_TYPES = {
    "int8": "i8", "int16": "i16", "int32": "i32", "int64": "i64",
    "uint8": "u8", "uint16": "u16", "uint32": "u32", "uint64": "u64",
}

# RFC 7951 encodes these as JSON strings; the runtime accepts string or number.
_WIDE_TYPES = {"u64", "i64", "f64"}

# YANG built-in types carried as JSON strings.
_STRING_TYPES = {"string", "binary", "instance-identifier", "identityref"}

_UNSUPPORTED_NODES = {"anydata", "anyxml", "rpc", "action", "notification"}

_U64_MAX = 18446744073709551615

_RUST_KEYWORDS = {
    "as", "async", "await", "break", "const", "continue", "dyn", "else",
    "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let",
    "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "static",
    "struct", "trait", "true", "type", "unsafe", "use", "where", "while",
    "abstract", "become", "box", "do", "final", "macro", "override", "priv",
    "try", "typeof", "unsized", "virtual", "yield",
    # Reserved since the 2024 edition. `r#gen` is also valid in older editions.
    "gen",
}
# Keywords that cannot be written as raw identifiers.
_NO_RAW_IDENT = {"self", "Self", "super", "crate"}

_STRING_LITERAL = re.compile(r'r(#*)".*?"\1|"(?:[^"\\]|\\.)*"')


def pyang_plugin_init():
    plugin.register_plugin(RustSerdePlugin())


class RustSerdePlugin(plugin.PyangPlugin):

    def __init__(self, name=None):
        super(RustSerdePlugin, self).__init__(name=name)
        self.multiple_modules = True

    def add_output_format(self, fmts):
        fmts[FORMAT_NAME] = self

    def add_opts(self, optparser):
        group = optparser.add_option_group("Rust (serde) output specific options")
        group.add_options([
            optparse.make_option(
                "--rust-serde-include-state",
                dest="rust_serde_include_state",
                action="store_true",
                default=False,
                help="Also generate 'config false' (state) nodes"),
            optparse.make_option(
                "--rust-serde-runtime-crate",
                dest="rust_serde_runtime_crate",
                default="pyang_rust_runtime",
                help="Rust crate name of the runtime support crate"),
            optparse.make_option(
                "--rust-serde-no-validate",
                dest="rust_serde_no_validate",
                action="store_true",
                default=False,
                help="Generate types only, without Validate implementations"),
            optparse.make_option(
                "--rust-serde-skip-patterns",
                dest="rust_serde_skip_patterns",
                action="store_true",
                default=False,
                help="Do not generate pattern (regular expression) checks"),
        ])

    def emit(self, ctx, modules, fd):
        gen = _Generator(ctx.opts, ctx)
        fd.write(gen.generate(modules))


def _pascal(name):
    parts = [p for p in re.split(r"[^0-9A-Za-z]+", name) if p]
    return "".join(p[:1].upper() + p[1:] for p in parts) or "X"


def _snake(name):
    s = re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name)
    s = re.sub(r"[^0-9A-Za-z]+", "_", s).lower().strip("_")
    return s or "x"


def _field_ident(name):
    s = _snake(name)
    if s[0].isdigit():
        s = "_" + s
    if s in _NO_RAW_IDENT:
        return s + "_"
    if s in _RUST_KEYWORDS:
        return "r#" + s
    return s


def _where(stmt):
    return "%s '%s' (%s)" % (stmt.keyword, stmt.arg, stmt.pos)


def _copyright(module):
    """The copyright sentence in the description of a module, or None.

    A module of the IETF has it ("Copyright (c) 2012 IETF Trust and the persons identified as the
    document authors.  All rights reserved.") and the license that goes with it.  The code that
    is made from the module is derived from it, so the header of the code says so.
    """
    description = module.search_one("description")
    if description is None:
        return None
    text = " ".join(description.arg.split())
    found = re.search(r"Copyright \(c\)[^.]*\.( All rights reserved\.)?", text)
    return found.group(0) if found else None


def _doc(stmt):
    desc = stmt.search_one("description")
    if desc is None:
        return []
    # Strip indentation so that rustdoc does not treat lines as code blocks.
    return [("/// %s" % line.strip()).rstrip() for line in desc.arg.splitlines()]


def _rust_str(text):
    """Return a Rust raw string literal for text."""
    hashes = 0
    while '"' + "#" * hashes in text:
        hashes += 1
    return 'r%s"%s"%s' % ("#" * hashes, text, "#" * hashes)


def _indent(lines):
    """Indent generated lines by counting brackets outside string literals."""
    out = []
    depth = 0
    for line in lines:
        text = line.strip()
        if not text:
            out.append("")
            continue
        if text.startswith("//"):
            out.append("    " * depth + text)
            continue
        plain = _STRING_LITERAL.sub('""', text)
        shown = depth - 1 if plain[0] in "}])" else depth
        if plain.startswith("."):
            shown += 1  # continuation of a method chain
        out.append("    " * max(shown, 0) + text)
        # One level per line at most, like rustfmt's block indentation.
        delta = sum(plain.count(c) for c in "{([") - sum(plain.count(c) for c in "})]")
        depth += max(-1, min(1, delta))
    return "\n".join(out)


def _resolve(type_stmt):
    """Follow typedefs; return (builtin type stmt, outermost typedef name)."""
    typedef_name = None
    while getattr(type_stmt, "i_typedef", None) is not None:
        typedef = type_stmt.i_typedef
        if typedef_name is None:
            typedef_name = typedef.arg
        type_stmt = typedef.search_one("type")
    return type_stmt, typedef_name


def _spec_chain(type_stmt):
    """Return the pyang type specs of a type, most derived first."""
    chain = []
    spec = getattr(type_stmt, "i_type_spec", None)
    while spec is not None and len(chain) < 64:
        chain.append(spec)
        spec = getattr(spec, "base", None)
    return chain


def _as_int(value, default):
    try:
        return int(value)
    except (TypeError, ValueError):
        return default


class _Field(object):
    """What the validation code needs to know about one generated field."""

    def __init__(self, node, rust):
        self.node = node
        self.yang = node.arg
        self.rust = rust
        self.kind = node.keyword
        self.child = None        # struct name (container/list)
        self.ty = None           # Rust element type (leaf/leaf-list)
        self.checks = []         # leaf constraint calls, see _leaf_checks
        self.mandatory = False


class _Generator(object):

    def __init__(self, opts, ctx=None):
        self.ctx = ctx
        self.include_state = getattr(opts, "rust_serde_include_state", False)
        self.runtime = getattr(opts, "rust_serde_runtime_crate",
                               "pyang_rust_runtime")
        self.validate = not getattr(opts, "rust_serde_no_validate", False)
        self.patterns_on = not getattr(opts, "rust_serde_skip_patterns", False)
        self.items = []        # generated Rust items, in output order
        self.names = set()     # type names already used
        self.enums = {}        # id(enumeration type stmt) -> Rust type name
        self.patterns = []     # distinct XSD patterns used by checks
        self.identity_sets = {}  # tuple of (module, name) -> Rust const name
        self.unchecked = []    # constraints that are not checked
        self._stack = []       # _Field chain from the root to the current struct
        self._schema = {}      # struct name -> {yang name: _Field}
        self._by_node = {}     # id(stmt) -> _Field
        self._in_choice = set()  # id(stmt) of nodes flattened out of a choice
        self._refs = []        # leafref fields found below the current root

    # ------------------------------------------------------------------
    def generate(self, modules):
        for mod in modules:
            for node in self._data_nodes(mod):
                if node.keyword not in ("container", "list"):
                    raise error.EmitError(
                        "unsupported top-level node: " + _where(node))
                self._struct(node, _pascal(node.arg))
        header = [
            "// Code generated by pyang-rust %s (pyang -f %s). DO NOT EDIT."
            % (__version__, FORMAT_NAME),
            "// Source modules: " + ", ".join(m.arg for m in modules),
        ]
        for m in modules:
            notice = _copyright(m)
            if notice:
                header.append("// Derived from %s: %s See the license terms in the module."
                              % (m.arg, notice))
        for text in self.unchecked:
            header.append("// Not checked: " + text)
        header.append("")
        header.append("use serde::{Deserialize, Serialize};")
        if self.validate:
            header.append("#[allow(unused_imports)]")
            header.append("use %s::Validate;" % self.runtime)
            header.append("use %s as rt;" % self.runtime)
        header.append("")
        tail = []
        if self.validate and self.patterns:
            tail.append("/// XSD patterns used by the generated checks (for tests).")
            # Unused when the module is private in a binary crate.
            tail.append("#[allow(dead_code)]")
            tail.append("pub const PATTERNS: &[&str] = &[")
            tail += ["%s," % _rust_str(p) for p in self.patterns]
            tail.append("];")
        if self.validate and self.identity_sets:
            for key, const in sorted(self.identity_sets.items(), key=lambda kv: kv[1]):
                tail.append("/// Identities derived from the base of an identityref type,")
                tail.append("/// as (module, name) pairs.")
                tail.append("const %s: &[(&str, &str)] = &[" % const)
                tail += ["(%s, %s)," % (_rust_str(m), _rust_str(n)) for m, n in key]
                tail.append("];")
        text = "\n".join(header) + "\n".join(self.items)
        if tail:
            text += "\n" + _indent(tail) + "\n"
        return text

    def _unique(self, base):
        name, n = base, 2
        while name in self.names:
            name = "%s%d" % (base, n)
            n += 1
        self.names.add(name)
        return name

    def _data_nodes(self, stmt, in_choice=False):
        """Yield data children; choice/case are flattened (RFC 7951)."""
        for c in getattr(stmt, "i_children", []):
            if not self.include_state and getattr(c, "i_config", True) is False:
                continue
            if c.keyword in ("choice", "case"):
                for sub in self._data_nodes(c, True):
                    yield sub
                continue
            if c.keyword in _UNSUPPORTED_NODES:
                raise error.EmitError("unsupported node: " + _where(c))
            if in_choice:
                self._in_choice.add(id(c))
            yield c

    def _choices(self, stmt):
        """Return the choices directly below stmt (nested ones included)."""
        out = []
        for c in getattr(stmt, "i_children", []):
            if not self.include_state and getattr(c, "i_config", True) is False:
                continue
            if c.keyword != "choice":
                continue
            cases = []
            for case in c.i_children:
                cases.append((case.arg, list(self._data_nodes(case, True))))
                out.extend(self._choices(case))
            mand = c.search_one("mandatory")
            out.append({"name": c.arg, "cases": cases,
                        "mandatory": mand is not None and mand.arg == "true"})
        return out

    # ------------------------------------------------------------------
    def _struct(self, node, base_name):
        is_root = not self._stack
        name = self._unique(base_name)
        slot = len(self.items)
        self.items.append(None)  # keep parent structs before their children

        lines = _doc(node)
        keys = []
        if node.keyword == "list":
            key = node.search_one("key")
            if key is not None:
                keys = key.arg.split()
                lines.append("/// YANG list key: %s" % key.arg)
        lines += [
            "#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]",
            "#[serde(deny_unknown_fields)]",
            "pub struct %s {" % name,
        ]
        fields, seen_yang, seen_rust = [], set(), set()
        for c in self._data_nodes(node):
            if c.arg in seen_yang:
                raise error.EmitError(
                    "duplicate node name in one struct: " + _where(c))
            seen_yang.add(c.arg)
            fld, flines = self._field(node, name, c, seen_rust)
            mand = c.search_one("mandatory")
            fld.mandatory = ((c.arg in keys or
                              (mand is not None and mand.arg == "true"))
                             and id(c) not in self._in_choice)
            fields.append(fld)
            lines += flines
        lines.append("}")
        self._schema[name] = dict((f.yang, f) for f in fields)

        text = _indent(lines)
        if self.validate:
            text += "\n\n" + _indent(self._impl(node, name, fields, keys, is_root))
        self.items[slot] = text + "\n"
        return name

    def _field(self, parent, parent_name, c, seen_rust):
        rust_name = _field_ident(c.arg)
        while rust_name in seen_rust:
            rust_name += "_"
        seen_rust.add(rust_name)
        fld = _Field(c, rust_name)
        self._by_node[id(c)] = fld

        # RFC 7951: nodes from another module are module-qualified in JSON.
        # Write the qualified name; accept both the plain and the qualified one.
        if c.i_module.i_modulename != parent.i_module.i_modulename:
            qualified = "%s:%s" % (c.i_module.i_modulename, c.arg)
            attrs = ['rename(serialize = "%s", deserialize = "%s")'
                     % (qualified, c.arg),
                     'alias = "%s"' % qualified]
        else:
            attrs = ['rename = "%s"' % c.arg]

        kw = c.keyword
        if kw in ("container", "list"):
            self._stack.append(fld)
            fld.child = self._struct(c, parent_name + _pascal(c.arg))
            self._stack.pop()
            if kw == "container":
                ty = "Option<%s>" % fld.child
                attrs.append('skip_serializing_if = "Option::is_none"')
            else:
                ty = "Vec<%s>" % fld.child
                attrs.append("default")
                attrs.append('skip_serializing_if = "Vec::is_empty"')
        elif kw in ("leaf", "leaf-list"):
            type_stmt = c.search_one("type")
            fld.ty = self._map_type(type_stmt, parent_name + _pascal(c.arg))
            fld.checks = self._constraints(type_stmt, fld.ty, c)
            self._note_leafref(fld, type_stmt)
            wide = fld.ty in _WIDE_TYPES
            if kw == "leaf":
                ty = "Option<%s>" % fld.ty
                attrs.append('skip_serializing_if = "Option::is_none"')
                if wide:
                    attrs += ["default",
                              'deserialize_with = "%s::de::opt"' % self.runtime,
                              'serialize_with = "%s::ser::opt"' % self.runtime]
            else:
                ty = "Vec<%s>" % fld.ty
                attrs.append("default")
                attrs.append('skip_serializing_if = "Vec::is_empty"')
                if wide:
                    attrs += ['deserialize_with = "%s::de::vec"' % self.runtime,
                              'serialize_with = "%s::ser::vec"' % self.runtime]
        else:
            raise error.EmitError("unsupported node: " + _where(c))

        return fld, (_doc(c)
                     + ["#[serde(%s)]" % ", ".join(attrs),
                        "pub %s: %s," % (rust_name, ty)])

    # ------------------------------------------------------------------
    # Types
    def _map_type(self, type_stmt, hint):
        base, typedef_name = _resolve(type_stmt)
        n = base.arg
        if n in _INT_TYPES:
            return _INT_TYPES[n]
        if n in _STRING_TYPES:
            return "String"
        if n == "boolean":
            return "bool"
        if n == "decimal64":
            return "f64"
        if n == "empty":
            return "%s::Empty" % self.runtime
        if n == "leafref":
            spec = getattr(base, "i_type_spec", None)
            target = getattr(spec, "i_target_node", None)
            target_type = target.search_one("type") if target is not None else None
            if target_type is not None:
                return self._map_type(target_type, hint)
            return "String"
        if n == "enumeration":
            return self._enum(base, _pascal(typedef_name) if typedef_name else hint)
        if n == "union":
            members = [self._map_type(m, hint) for m in base.search("type")]
            if members and all(m == "String" for m in members):
                return "String"
            raise error.EmitError(
                "unsupported union (only string-like members): " + _where(base))
        raise error.EmitError("unsupported type '%s': %s" % (n, _where(base)))

    def _enum(self, base, hint):
        key = id(base)
        if key in self.enums:
            return self.enums[key]
        name = self._unique(hint)
        self.enums[key] = name
        lines = [
            "#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]",
            "pub enum %s {" % name,
        ]
        seen = set()
        for e in base.search("enum"):
            variant = _pascal(e.arg)
            if variant[0].isdigit():
                variant = "V" + variant
            while variant in seen:
                variant += "_"
            seen.add(variant)
            lines += ['#[serde(rename = "%s")]' % e.arg, "%s," % variant]
        lines.append("}")
        self.items.append(_indent(lines) + "\n")
        return name

    # ------------------------------------------------------------------
    # Leaf constraints: range, length, pattern
    def _constraints(self, type_stmt, rust_type, node):
        """Return a list of (kind, data) constraints of an effective type."""
        if not self.validate:
            return []
        base, _ = _resolve(type_stmt)
        chain = _spec_chain(type_stmt)
        if not chain:
            return []
        out = []
        n = base.arg
        if n in _INT_TYPES or n == "decimal64":
            spec = next((s for s in chain
                         if isinstance(s, pyang_types.RangeTypeSpec)), None)
            if spec is not None and spec.ranges:
                pairs = []
                for lo, hi in spec.ranges:
                    if lo == "min":
                        lo = spec.min
                    if hi is None:
                        hi = lo
                    elif hi == "max":
                        hi = spec.max
                    pairs.append((lo, hi))
                builtin = chain[-1]
                full = [(getattr(builtin, "min", None), getattr(builtin, "max", None))]
                if n == "decimal64" or pairs != full:
                    out.append(("range", (pairs, n == "decimal64")))
        elif n == "identityref":
            derived = self._derived_identities(base)
            if derived:
                out.append(("identity", (node.i_module.i_modulename,
                                         self._identity_set(derived))))
            else:
                self.unchecked.append(
                    "identityref %s:%s: no derived identity among the given modules"
                    % (node.i_module.arg, node.arg))
        elif n == "string":
            spec = next((s for s in chain
                         if isinstance(s, pyang_types.LengthTypeSpec)), None)
            if spec is not None and spec.lengths:
                pairs = []
                for lo, hi in spec.lengths:
                    lo = 0 if lo == "min" else _as_int(lo, 0)
                    if hi is None:
                        hi = lo
                    else:
                        hi = _U64_MAX if hi == "max" else _as_int(hi, _U64_MAX)
                    pairs.append((lo, hi))
                if pairs != [(0, _U64_MAX)]:
                    out.append(("length", pairs))
            if self.patterns_on:
                found = []
                for spec in chain:
                    if isinstance(spec, pyang_types.PatternTypeSpec):
                        for p in spec.res:
                            found.append((p.spec, bool(p.invert_match)))
                if found:
                    for text, _inv in found:
                        if text not in self.patterns:
                            self.patterns.append(text)
                    out.append(("pattern", found))
        return out

    def _derived_identities(self, base):
        """Sorted (module, name) of the identities derived from all bases."""
        spec = getattr(base, "i_type_spec", None)
        bases = [b.i_identity for b in getattr(spec, "idbases", [])
                 if getattr(b, "i_identity", None) is not None]
        found = set()
        if bases and self.ctx is not None:
            for mod in self.ctx.modules.values():
                for ident in getattr(mod, "i_identities", {}).values():
                    if all(pyang_types.is_derived_from(ident, b) for b in bases):
                        found.add((ident.main_module().arg, ident.arg))
        return sorted(found)

    def _identity_set(self, derived):
        key = tuple(derived)
        if key not in self.identity_sets:
            self.identity_sets[key] = "IDENTITIES_%d" % (len(self.identity_sets) + 1)
        return self.identity_sets[key]

    def _leaf_checks(self, fld):
        """Return Rust statements that check the leaf value `v`."""
        lines = []
        for kind, data in fld.checks:
            if kind == "range":
                pairs, is_float = data
                fmt = (lambda x: repr(float(str(x)))) if is_float else (lambda x: str(int(x)))
                arr = ", ".join("(%s, %s)" % (fmt(lo), fmt(hi)) for lo, hi in pairs)
                spec = "|".join(
                    fmt(lo) if lo == hi else "%s..%s" % (fmt(lo), fmt(hi))
                    for lo, hi in pairs)
                lines.append("rt::check_range(errors, &leaf_path, *v, &[%s], \"%s\");"
                             % (arr, spec))
            elif kind == "length":
                arr = ", ".join("(%d, %d)" % (lo, hi) for lo, hi in data)
                spec = "|".join(
                    str(lo) if lo == hi else
                    "%d..%s" % (lo, "max" if hi == _U64_MAX else hi)
                    for lo, hi in data)
                lines.append(
                    "rt::check_length(errors, &leaf_path, v.chars().count(), "
                    "&[%s], \"%s\");" % (arr, spec))
            elif kind == "identity":
                home, const = data
                lines.append(
                    "rt::check_identity(errors, &leaf_path, v, %s, %s);"
                    % (_rust_str(home), const))
            elif kind == "pattern":
                arr = ", ".join("(%s, %s)" % (_rust_str(t), "true" if inv else "false")
                                for t, inv in data)
                lines.append("rt::check_patterns(errors, &leaf_path, v, &[%s]);" % arr)
        return lines

    # ------------------------------------------------------------------
    # Validation code
    def _impl(self, node, name, fields, keys, is_root):
        out = ["impl rt::Validate for %s {" % name]
        key_fields = [f for k in keys for f in fields if f.yang == k]
        if keys and len(key_fields) == len(keys):
            out.append("fn item_label(&self) -> Option<String> {")
            parts = ['self.%s.as_ref().map(|v| rt::key_part("%s", v))' % (f.rust, f.yang)
                     for f in key_fields]
            if len(parts) == 1:
                out.append(parts[0])
            else:
                out.append("[%s]" % ", ".join(parts))
                out.append(".into_iter()")
                out.append(".collect::<Option<Vec<_>>>()")
                out.append('.map(|p| p.join("]["))')
            out.append("}")
            out.append("")

        body = []
        for f in fields:
            body += self._field_checks(f)
        body += self._choice_checks(node)
        if is_root:
            if node.keyword == "container":
                body += self._ref_checks(node, name)
            else:
                for _stack, fld, path in self._refs:
                    self.unchecked.append(
                        "leafref %s:%s (%s): the root is a list"
                        % (fld.node.i_module.arg, fld.yang, path))
            self._refs = []

        used = "path" if body else "_path"
        errs = "errors" if body else "_errors"
        out.append("fn validate_into(&self, %s: &str, %s: &mut Vec<rt::ValidationError>) {"
                   % (used, errs))
        out += body
        out.append("}")
        out.append("}")
        return out

    def _present(self, f):
        if f.kind in ("list", "leaf-list"):
            return "!self.%s.is_empty()" % f.rust
        return "self.%s.is_some()" % f.rust

    def _count_check(self, f):
        if id(f.node) in self._in_choice:
            return []
        mn = f.node.search_one("min-elements")
        mx = f.node.search_one("max-elements")
        low = int(mn.arg) if mn is not None else 0
        high = None
        if mx is not None and mx.arg != "unbounded":
            high = int(mx.arg)
        if not low and high is None:
            return []
        return ['rt::check_count(errors, &rt::join(path, "%s"), self.%s.len(), %d, %s);'
                % (f.yang, f.rust, low,
                   "None" if high is None else "Some(%d)" % high)]

    def _field_checks(self, f):
        p = "self." + f.rust
        if f.kind == "container":
            return ["if let Some(v) = &%s {" % p,
                    'v.validate_into(&rt::join(path, "%s"), errors);' % f.yang,
                    "}"]
        if f.kind == "list":
            out = self._count_check(f)
            if f.node.search_one("key") is not None:
                out.append('rt::check_unique(errors, &rt::join(path, "%s"), '
                           '%s.iter().map(|i| i.item_label()));' % (f.yang, p))
            out += ["for (i, v) in %s.iter().enumerate() {" % p,
                    'v.validate_into(&rt::item_path(path, "%s", v.item_label(), i), errors);'
                    % f.yang,
                    "}"]
            return out
        checks = self._leaf_checks(f)
        if f.kind == "leaf":
            out = []
            if f.mandatory:
                out += ["if %s.is_none() {" % p,
                        'rt::missing(errors, &rt::join(path, "%s"));' % f.yang,
                        "}"]
            if checks:
                out += ["if let Some(v) = &%s {" % p,
                        'let leaf_path = rt::join(path, "%s");' % f.yang]
                out += checks
                out.append("}")
            return out
        # leaf-list
        out = self._count_check(f)
        if checks:
            out += ["for (i, v) in %s.iter().enumerate() {" % p,
                    'let leaf_path = rt::join_index(path, "%s", i);' % f.yang]
            out += checks
            out.append("}")
        return out

    def _choice_checks(self, node):
        out = []
        for ch in self._choices(node):
            out += ["{", "let mut present: Vec<&str> = Vec::new();"]
            for case_name, nodes in ch["cases"]:
                conds = [self._present(self._by_node[id(n)]) for n in nodes
                         if id(n) in self._by_node]
                if conds:
                    out += ["if %s {" % " || ".join(conds),
                            'present.push("%s");' % case_name,
                            "}"]
            out.append('rt::check_choice(errors, path, "%s", &present, %s);'
                       % (ch["name"], "true" if ch["mandatory"] else "false"))
            out.append("}")
        return out

    # ------------------------------------------------------------------
    # leafref: existence check for absolute paths below the same root
    def _note_leafref(self, fld, type_stmt):
        if not self.validate:
            return
        base, _ = _resolve(type_stmt)
        if base.arg != "leafref":
            return
        path = base.search_one("path")
        if path is not None:
            self._refs.append((list(self._stack), fld, path.arg))

    def _resolve_path(self, root_name, segments):
        struct, steps = root_name, []
        for i, seg in enumerate(segments):
            fld = self._schema.get(struct, {}).get(seg)
            if fld is None:
                return None
            steps.append(fld)
            if i < len(segments) - 1:
                if fld.child is None:
                    return None
                struct = fld.child
            elif fld.kind not in ("leaf", "leaf-list"):
                return None
        return steps

    def _walk(self, steps, i, obj, path, handler):
        """Generate nested loops that visit the leaf at the end of steps.

        path is None when the handler does not need the location of the leaf.
        """
        f = steps[i]
        var, pvar, ivar = "o%d" % i, "p%d" % i, "i%d" % i
        if f.kind == "container":
            out = ["if let Some(%s) = &%s.%s {" % (var, obj, f.rust)]
            sub = None
            if path is not None:
                out.append('let %s = rt::join(%s, "%s");' % (pvar, path, f.yang))
                sub = "&" + pvar
            return out + self._walk(steps, i + 1, var, sub, handler) + ["}"]
        if f.kind == "list":
            if path is None:
                out = ["for %s in %s.%s.iter() {" % (var, obj, f.rust)]
                sub = None
            else:
                out = ["for (%s, %s) in %s.%s.iter().enumerate() {" % (ivar, var, obj, f.rust),
                       'let %s = rt::item_path(%s, "%s", %s.item_label(), %s);'
                       % (pvar, path, f.yang, var, ivar)]
                sub = "&" + pvar
            return out + self._walk(steps, i + 1, var, sub, handler) + ["}"]
        if f.kind == "leaf":
            out = ["if let Some(v) = &%s.%s {" % (obj, f.rust)]
            if path is not None:
                out.append('let leaf_path = rt::join(%s, "%s");' % (path, f.yang))
            return out + handler + ["}"]
        if path is None:
            out = ["for v in %s.%s.iter() {" % (obj, f.rust)]
        else:
            out = ["for (j, v) in %s.%s.iter().enumerate() {" % (obj, f.rust),
                   'let leaf_path = rt::join_index(%s, "%s", j);' % (path, f.yang)]
        return out + handler + ["}"]

    def _ref_checks(self, root, root_name):
        out = []
        for stack, fld, path in self._refs:
            where = "%s:%s (%s)" % (fld.node.i_module.arg, fld.yang, path)
            if not path.startswith("/") or "[" in path or "(" in path:
                self.unchecked.append("leafref %s: relative path or predicate" % where)
                continue
            segs = [s.split(":")[-1] for s in path.strip("/").split("/")]
            if segs[0] != root.arg:
                self.unchecked.append(
                    "leafref %s: the target is below another top-level node" % where)
                continue
            target = self._resolve_path(root_name, segs[1:])
            if target is None:
                self.unchecked.append(
                    "leafref %s: the target was not found in the generated structs"
                    % where)
                continue
            out += ["{",
                    "let mut targets: std::collections::HashSet<String> = "
                    "std::collections::HashSet::new();"]
            out += self._walk(target, 0, "self", None,
                              ["targets.insert(format!(\"{:?}\", v));"])
            out += self._walk(
                stack + [fld], 0, "self", "path",
                ["if !targets.contains(&format!(\"{:?}\", v)) {",
                 "errors.push(rt::ValidationError::new(",
                 "leaf_path,",
                 'format!("reference to a non-existent entry: {v:?}"),',
                 "));",
                 "}"])
            out.append("}")
        return out
