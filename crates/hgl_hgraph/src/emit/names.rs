//! Writes every C++ name the generated code gives: modules' namespaces,
//! declarations, tests, parameters and locals, and the names of the
//! runtime library's natives. Part of the transpiler, the last stage.
//!
//! An HGL name becomes a C++ one through [`identifier`] alone, which
//! gives no two HGL names one C++ name, never a name the C++ standard
//! or a platform's headers keep, and the same name on every run. Every
//! HGL name ends with `_hgl` (or `_1hgl` after underscore escaping), so
//! no C++ keyword, library macro or platform header macro can take one
//! and generated files need no `#undef` list. The target's own names,
//! such as `m_`, `t_`, `impl_`, `out_` and `wiring_`, end with `_`, a
//! form [`identifier`] gives no HGL name.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

use hgl_analyser::hir::{Local, LocalId};
use hgl_analyser::{Declaration, DeclarationKind, Detail, Program, Test};
use hgl_lower::operations::{Declared, Form, OPERATIONS, Operation, Operations};

/// An HGL name (LEX-1: an ASCII letter or `_`, then letters, digits and
/// `_`) as a C++ identifier.
///
/// Every HGL name takes a collision-proof suffix so that no C++ keyword,
/// alternative token, attribute token, standard library macro, platform
/// header macro, runtime hook (`hgl_enum`, `hgl_name`) or target-owned
/// name (`m_`, `t_`, `impl_`, `out_`, `wiring_`, ...) can match it:
///
/// - A *simple* name — starting with an ASCII letter, not ending with
///   `_`, and containing no `__` — is written as `{written}_hgl` (for
///   example `total_hgl`, `count_publications_hgl`, `int_hgl`,
///   `EOF_hgl`, `issubnormal_hgl`).
/// - Every other name (starting with `_`, ending with `_`, or containing
///   `__`) replaces each `_` with `_1` and appends `_1hgl` (for example
///   `_kept` is `_1kept_1hgl`, `add_` is `add_1_1hgl`, `a__b` is
///   `a_1_1b_1hgl`).
///
/// No two names give one identifier: simple names end in `_hgl` and
/// escaped names end in `_1hgl` (whose last four bytes are `1hgl`, not
/// `_hgl`), and replacing `_` with `_1` is invertible left to right. No
/// identifier contains `__` or begins with `_` followed by an uppercase
/// letter, which C++ reserves; one that starts with `_1` is written only
/// inside the target's namespaces, where C++ reserves no such name. No
/// HGL identifier ends with `_`, so target-owned names ending in `_` are
/// disjoint and suffixes such as `_place_` or `_read_0_` never create
/// `__`.
pub(crate) fn identifier(written: &str) -> String {
    if let Some(held) = written.strip_prefix(hgl_analyser::hir::FIELD_LOOP_LOCAL_PREFIX) {
        return format!("field_loop_0{held}_");
    }
    if let Some(entry) = written.strip_prefix(hgl_analyser::hir::PACK_ENTRY_LOCAL_PREFIX) {
        // The suffix has the reserved form of a generated temporary.
        return format!("pack_entry_0{entry}_");
    }
    let simple = written.starts_with(|first: char| first.is_ascii_alphabetic())
        && !written.ends_with('_')
        && !written.contains("__");
    if simple {
        format!("{written}_hgl")
    } else {
        format!("{}_1hgl", written.replace('_', "_1"))
    }
}

/// Precomputed duplicate-name flags for one body's local table (UNIT-10,
/// UNIT-12). Built once per body in linear time and shared with child scopes
/// via `Rc` so every declaration and read resolves its C++ name in O(1).
#[derive(Clone, Default)]
pub(crate) struct LocalNames {
    duplicated: Rc<[bool]>,
}

impl LocalNames {
    /// Scans `locals` once to mark bindings whose source spelling appears
    /// more than once in the body.
    pub(crate) fn of(locals: &[Local]) -> Self {
        let duplicated = repeated(locals.iter().map(|declared| Some(declared.name.as_str())));
        Self {
            duplicated: duplicated.into(),
        }
    }

    /// The names of `locals`, whose first `parameters` are the parameters
    /// of a body that `body` names: each parameter is named as the body
    /// names it, and each other local by `locals` alone. The locals of a
    /// declaration's `expect` lines (FN-20) are read so, beside its body.
    pub(crate) fn with_parameters(body: &LocalNames, parameters: usize, locals: &[Local]) -> Self {
        let own = Self::of(locals);
        let duplicated: Rc<[bool]> = own
            .duplicated
            .iter()
            .enumerate()
            .map(|(id, &duplicated)| {
                if id < parameters {
                    body.duplicated.get(id).copied().unwrap_or(false)
                } else {
                    duplicated
                }
            })
            .collect();
        Self { duplicated }
    }

    /// The C++ identifier of local binding `id` within `locals` (UNIT-10,
    /// UNIT-12).
    ///
    /// When `locals` has only one binding with `locals[id].name`, this is
    /// [`identifier`]. When two distinct bindings in the same body share a
    /// source spelling — for example a branch-local binding and the enclosing
    /// `let` it initializes — each takes an `_l{id}_` suffix so generated
    /// selection children keep them separate even across nested captures.
    ///
    /// No disambiguated name collides with [`identifier`] (which ends with
    /// `hgl`), [`temporary`] (`_0{n}_`), [`input_watch`] (`input_watch_{n}_`), [`input_observer`] (`input_observer_{n}_`), [`input_count`], [`input_held`],
    /// [`template_parameter`] (`_p_`), `candidate_identifier` (`_d{n}_`), or
    /// fixed target-owned names.
    pub(crate) fn local(&self, locals: &[Local], id: LocalId) -> String {
        let base = identifier(&locals[id].name);
        if self.duplicated.get(id).copied().unwrap_or(false) {
            if base.ends_with('_') {
                format!("{base}l{id}_")
            } else {
                format!("{base}_l{id}_")
            }
        } else {
            base
        }
    }

    /// The `hgraph::Scalar` field label for a captured configuration local in
    /// a generated child graph. When `locals` holds more than one binding
    /// with the same source spelling, include the binding identity so two
    /// captured configurations cannot collide in the child's scalar bundle.
    pub(crate) fn scalar_label(&self, locals: &[Local], id: LocalId) -> String {
        string(&self.label(locals, id))
    }

    /// The text of [`LocalNames::scalar_label`], not yet a C++ literal.
    pub(crate) fn label(&self, locals: &[Local], id: LocalId) -> String {
        let duplicated = self.duplicated.get(id).copied().unwrap_or(false);
        label(&locals[id].name, id, duplicated)
    }
}

/// The label of the field at `position` that is written `name`, which
/// says its position where another field is written so too (UNIT-12). No
/// HGL name holds a `#`.
fn label(name: &str, position: usize, duplicated: bool) -> String {
    if duplicated {
        format!("{name}#l{position}")
    } else {
        name.to_string()
    }
}

/// For each of `names`, whether another of them is the same. `None` is a
/// position with no name.
fn repeated<'a>(names: impl Iterator<Item = Option<&'a str>> + Clone) -> Vec<bool> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for name in names.clone().flatten() {
        *counts.entry(name).or_insert(0) += 1;
    }
    names
        .map(|name| name.is_some_and(|name| counts[name] > 1))
        .collect()
}

/// The label of each of `names`, the fields of one bundle by position, no
/// two the same, as [`LocalNames::label`] gives those of a body's locals.
/// `None` is a position that is no field, and has none.
pub(crate) fn distinct_labels<'a>(
    names: impl Iterator<Item = Option<&'a str>> + Clone,
) -> Vec<Option<String>> {
    let duplicated = repeated(names.clone());
    names
        .zip(duplicated)
        .enumerate()
        .map(|(position, (name, duplicated))| Some(label(name?, position, duplicated)))
        .collect()
}

/// The C++ namespace module `path` is written in, qualified from the
/// global one: `demo.calc` is `::hgl::demo_hgl::calc_hgl::m_`. Each part
/// of the path is an [`identifier`], and the module's own declarations
/// are in `m_`, apart from the modules under it: a declaration `calc` of
/// module `demo` is `::hgl::demo_hgl::m_::calc_hgl`, and module
/// `demo.calc` is `::hgl::demo_hgl::calc_hgl::m_`.
pub(crate) fn module_namespace(path: &str) -> String {
    let parts: Vec<String> = path.split('.').map(identifier).collect();
    format!("::hgl::{}::m_", parts.join("::"))
}

/// The C++ namespace of the provider of the module at `path`: that of
/// `std.text` is `hgl_native::std_hgl::text_hgl::n_`. It hangs on the path
/// alone, and is no part of the generated code's. The `n_` at its end keeps
/// a function of `std` apart from the module `std.text` of the same name.
pub(crate) fn provider_namespace(path: &str) -> String {
    let parts: Vec<String> = path.split('.').map(identifier).collect();
    format!("hgl_native::{}::n_", parts.join("::"))
}

/// The C++ namespace the named tests of module `path` are written in,
/// qualified from the global one: `::hgl::demo_hgl::calc_hgl::m_::t_`.
/// A test and a declaration may have one name (TST-1 keeps the two apart).
pub(crate) fn test_namespace(path: &str) -> String {
    format!("{}::t_", module_namespace(path))
}

/// A test's C++ symbol. Only generated symbols end with `_`:
/// [`identifier`] ends with `hgl` for every written HGL name.
pub(crate) fn test_identifier(test: &Test, index: usize) -> String {
    if test.documentation_example {
        format!("hgl_example_{index}_")
    } else {
        identifier(&test.name)
    }
}

/// A type as part of a native function's name: `i64` as it is, and any
/// other character than a letter or a digit as `_`. The runtime
/// library's natives are named so.
fn mangled(ty: &str) -> String {
    ty.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '_'
            }
        })
        .collect()
}

/// A native's name in the runtime library, with any leading template
/// arguments that its declaration does not give.
pub(crate) type Provider = (String, &'static [&'static str]);

/// The runtime library's name for one of core's operations, as the pinned
/// core declares it (NATIVE-7): the functions that bind to another operation
/// are private there.
pub(crate) fn operation(row: &Operation) -> Provider {
    // COLL-1, CORE-11: only a registered signature can use a size provider.
    if row.form == Form::Function {
        let provider = match row.name {
            "_list_len" => Some("len_list_T_"),
            "_set_len" => Some("len_set_T_"),
            "_dict_len" => Some("len_dict_K__V_"),
            _ => None,
        };
        if let Some(provider) = provider {
            return (provider.into(), &[]);
        }
    }
    named(row.form, row.name, row.parameters, row.result, true)
}

/// True where `name` is the library's name for an operation of the list.
pub(crate) fn listed(name: &str) -> bool {
    // `LazyLock` works its value out the first time it is read, and
    // keeps it for every read after.
    static LISTED: LazyLock<HashSet<String>> =
        LazyLock::new(|| OPERATIONS.iter().map(|row| operation(row).0).collect());
    LISTED.contains(name)
}

/// The runtime library's name for the native function `declaration` of
/// `module`, where it is core's. `None` for any other, and for one whose name
/// the library has for an operation of the list with other types: a call of
/// it would take what that one takes and gives (NATIVE-7).
///
/// One that the list does not know is named all the same: a program can hold
/// another core than the pinned one, and whether the runtime has the native
/// is for `provides` to say.
pub(super) fn provider(
    program: &Program,
    operations: &Operations,
    module: usize,
    declaration: usize,
) -> Option<Provider> {
    let written = program.modules[module].declarations.get(declaration)?;
    let private = !written.exported && !written.test_only;
    if let Some(id) = operations.get(module, declaration) {
        let row = id.get();
        return Some(if private {
            operation(row)
        } else {
            named(row.form, row.name, row.parameters, row.result, false)
        });
    }
    let native = Declared::of(program, module, declaration)?;
    let found = named(
        native.form,
        &native.name,
        &native.parameters,
        native.result.as_deref(),
        private,
    );
    (!listed(&found.0)).then_some(found)
}

/// The library's name for a native of these types. A candidate's is its name
/// and then the types of its parameters, each after a `_`: `add_(i64, i64)`
/// is `add__i64_i64`. A function's is `fn_` and its name. A `private` one of
/// core can bind to the operation that a candidate stands for, without
/// selecting an HGL operator (GEN-5).
fn named(
    form: Form,
    name: &str,
    parameters: &[impl AsRef<str>],
    result: Option<&str>,
    private: bool,
) -> Provider {
    if form == Form::Function {
        return match name {
            // IDX-4, ERR-6: preserve the whole result, including a successful null.
            "_dict_get" if private => ("get_dict_result".into(), &[]),
            // COLL-3, COLL-11: use the same key check and lookup as set membership.
            "_set_has" if private => ("has_set_T__T".into(), &[]),
            "_set_insert" if private => ("insert_set_member".into(), &[]), // COLL-8, COLL-11
            "_dict_keys" if private => ("keys_dict_K__V_".into(), &[]),    // SET-1
            "_store_put" if private => ("put_GlobalState_str_V".into(), &[]), // CAP-6
            // TEN-8, TYPE-7: read the declared number from the generated
            // enum metadata. The provider deduces Rolling from the value.
            "rolling_number" if private => ("convert_E".into(), &["::hgraph::Int"]),
            _ => (format!("fn_{name}"), &[]),
        };
    }
    let types: Vec<_> = parameters.iter().map(|ty| mangled(ty.as_ref())).collect();
    let candidate = format!("{name}_{}", types.join("_"));
    if form == Form::Wired {
        return (format!("wire_{candidate}"), &[]);
    }
    // ERR-6 and CAP-6: the native returns the whole result.
    // A recorded HIR read applies the form independently of the lookup.
    let whole = result.is_some_and(|ty| ty.starts_with("result<"));
    let name = match candidate.as_str() {
        "get_GlobalState_str" if whole => "get_store_result".into(),
        "get_dict_K__T__K" if whole => "get_dict_result".into(),
        _ => candidate,
    };
    (name, &[])
}

/// A native as the generated code calls it, qualified from the global
/// namespace: `::hglrt::add__i64_i64`.
pub(super) fn native(name: &str) -> String {
    format!("::{}::{name}", crate::runtime::NAMESPACE)
}

/// A name of the runtime library's test host, qualified from the global
/// namespace: `::hglrt::testing::check`.
pub(crate) fn testing(name: &str) -> String {
    format!("::{}::{name}", crate::runtime::TESTING)
}

/// The C++ identifier of one HGL candidate (GEN-4, GEN-5). Its declared
/// parameter types make the name readable. Its declaration index keeps
/// it distinct even when two candidates have the same parameter types
/// or those types have the same spelling after mangling. The module's
/// namespace supplies the other half of the declaration's identity.
fn candidate_identifier(name: &str, detail: Option<&Detail>, declaration: usize) -> String {
    let types: Vec<_> = match detail {
        Some(Detail::Callable(signature)) => signature
            .parameters
            .iter()
            .map(|parameter| mangled(&parameter.ty.to_string()))
            .collect(),
        _ => Vec::new(),
    };
    let stem = identifier(&format!("{name}_{}", types.join("_")));
    let stem = stem.trim_end_matches('_');
    format!("{stem}_d{declaration}_")
}

/// Where a function of the program is defined: the namespace it is in,
/// under its module's ([`module_namespace`]), and its name there. A value
/// function is named as [`identifier`] gives its name, `total`. Each HGL
/// candidate of an operator has its own name in `c_` (GEN-4, GEN-5).
/// An instance of a generic declaration (GEN-2) is named by its suffix
/// in a namespace of its declaration's own under `i_`:
/// `i_::spread::of_f64`, `c_::i_::candidate_name::of_f64`. `c_` and `i_`
/// have the form the target's own names have, which no HGL name gives.
/// Named-test helpers use a namespace for the owning test (TST-1). The
/// same placement is used for their value, wiring and node definitions.
pub(super) fn placed(
    program: &Program,
    module: usize,
    declaration: usize,
    instance: Option<&str>,
) -> (Option<String>, String) {
    let unit = &program.modules[module];
    let declared = &unit.declarations[declaration];
    let candidate = matches!(declared.kind, DeclarationKind::Implementation(..));
    let name = if candidate {
        candidate_identifier(&declared.name, unit.details.get(declaration), declaration)
    } else {
        identifier(&declared.name)
    };
    let namespace = match (declared.test_owner, candidate) {
        (Some(test), true) => Some(format!("t_::{}::c_", temporary("helpers", test))),
        (Some(test), false) => Some(format!("t_::{}", temporary("helpers", test))),
        (None, true) => Some("c_".to_string()),
        (None, false) => None,
    };
    match (namespace, instance) {
        (namespace, None) => (namespace, name),
        (None, Some(suffix)) => (Some(format!("i_::{name}")), instance_name(suffix)),
        (Some(namespace), Some(suffix)) => (
            Some(format!("{namespace}::i_::{name}")),
            instance_name(suffix),
        ),
    }
}

/// A test-local type has its own C++ name even where another test uses
/// the same source name (TST-1). Its index identifies it within its module.
pub(super) fn declared_type(declared: &Declaration, index: usize) -> String {
    if declared.test_owner.is_some() {
        temporary("test_type", index)
    } else {
        identifier(&declared.name)
    }
}

/// The name of the instance whose suffix is `suffix` (`hgl_lower`'s:
/// its generic arguments, each character that is no letter or digit as
/// `_`): `of_` and the suffix, as [`identifier`] writes it, `of_f64`,
/// `of_3`. A suffix may start with a digit, which no C++ name does.
fn instance_name(suffix: &str) -> String {
    identifier(&format!("of_{suffix}"))
}

/// A function of the program, or an instance of one, as a call names
/// it, qualified from the global namespace:
/// `::hgl::demo::calc::m_::total`, `::hgl::demo::m_::i_::spread::f64`
/// ([`placed`]). A constant is named as a function of its value is.
pub(super) fn function(
    program: &Program,
    module: usize,
    declaration: usize,
    instance: Option<&str>,
) -> String {
    let (namespace, name) = placed(program, module, declaration, instance);
    let module = module_namespace(&program.modules[module].path);
    match namespace {
        Some(namespace) => format!("{module}::{namespace}::{name}"),
        None => format!("{module}::{name}"),
    }
}

/// A name the generated code makes for what it holds while a statement
/// runs, `word` and its number in the piece: `argument_00_`,
/// `propagated_01_`. Its number is written after a `0`, a form no name
/// [`identifier`] gives has: a name it escapes has `_1` for each `_` but
/// the last, and a plain one does not end with `_`.
pub(super) fn temporary(word: &str, number: usize) -> String {
    format!("{word}_0{number}_")
}

/// The unchecked input that watches `local` for failure (ERR-12, ERR-15).
/// It ends in `_` and contains `_w`, which [`identifier`] never does
/// in a name ending in `_`.
pub(super) fn input_watch(local: usize) -> String {
    format!("input_watch_{local}_")
}

/// The unchecked `REF` input that observes which list `local` designates
/// (TIME-10, TYPE-16e.1). It ends in `_` and contains `_o`, which
/// [`identifier`] never does in a name ending in `_`.
pub(super) fn input_observer(local: usize) -> String {
    format!("input_observer_{local}_")
}

/// The passive input of a node that counts the designations made of `local`
/// (TIME-10), including the cycle's own.
pub(super) fn input_count(local: usize) -> String {
    format!("input_count_{local}_")
}

/// The local of an evaluation that is true where the node's observer of `local`
/// held a designation before this cycle's.
pub(super) fn input_held(local: usize) -> String {
    format!("input_held_{local}_")
}

/// The state's member that keeps whether `local` was valid while active as
/// the node's last evaluation ended (TIME-3, END-4). It ends in `_` and
/// contains `_v`, which [`identifier`] never does in a name ending in `_`.
pub(super) fn input_was_valid(local: usize) -> String {
    format!("input_valid_{local}_")
}

/// The local of an evaluation that says whether `local` lost its value since
/// the last (TIME-3, END-4).
pub(super) fn input_loss(local: usize) -> String {
    format!("input_loss_{local}_")
}

/// The suffix that distinguishes a physical reader variant (ERR-15).
/// The final `_` cannot occur in a name from [`identifier`]. When
/// `after_underscore` is true (such as a candidate ending in `_d0_`),
/// the leading `_` is omitted so no `__` is formed.
pub(super) fn reader_suffix(number: usize, after_underscore: bool) -> String {
    if after_underscore {
        format!("read_{number}_")
    } else {
        format!("_read_{number}_")
    }
}

/// The name of a node's dual-route wiring helper (FN-16, TIME-10).
/// Omits the leading `_` when `base` already ends in `_` (for example a
/// candidate ending in `_d0_` or a reader variant ending in `_read_0_`)
/// so no C++ reserved `__` is formed.
pub(super) fn split_refs_name(base: &str) -> String {
    if base.ends_with('_') {
        format!("{base}refs_")
    } else {
        format!("{base}_refs_")
    }
}

#[cfg(test)]
mod split_refs_tests {
    use super::split_refs_name;

    #[test]
    fn avoids_double_underscore_after_trailing_underscore() {
        assert_eq!(split_refs_name("route_pair_hgl"), "route_pair_hgl_refs_");
        assert_eq!(
            split_refs_name("route_pair_i64_Pair_i64_d0_"),
            "route_pair_i64_Pair_i64_d0_refs_"
        );
        assert_eq!(
            split_refs_name("route_pair_hgl_read_0_"),
            "route_pair_hgl_read_0_refs_"
        );
    }
}

/// The alias for a source's mixed whole and delta payload (TIME-7).
/// Its final `_` and internal `_t` cannot occur together in a name
/// from [`identifier`].
pub(super) fn source_payload_type() -> &'static str {
    "payload_type_"
}

/// A struct's generic parameter `written` (GEN-1) as its C++ template's
/// parameter: the name with each `_` as `_1`, then `_p_`, a form no other
/// name the target writes takes: [`identifier`] gives a `_` before
/// nothing but `1` and its last, and a [`temporary`] has a `_0`. So no
/// name the template declares inside it, a field of the parameter's name,
/// a function's argument or the hash's `value`, shadows it (UNIT-12: "A
/// member name is not a binding and may match any name").
pub(super) fn template_parameter(written: &str) -> String {
    format!("{}_p_", written.replace('_', "_1"))
}

/// ERR-16, LEX-24: a decoded code for a C++ string view or string.
/// A literal alone would end at the first zero byte.
pub(super) fn error_code(code: &str) -> String {
    let literal = string(code);
    if code.contains('\0') {
        format!("::std::string_view{{{literal}, {}}}", code.len())
    } else {
        literal
    }
}

/// A string as a C++ narrow string literal.
pub(crate) fn string(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            printable if printable.is_ascii_graphic() || printable == ' ' => out.push(printable),
            // Any other character as its UTF-8 bytes, each in octal,
            // which no character after it can extend.
            other => {
                let mut bytes = [0; 4];
                for byte in other.encode_utf8(&mut bytes).bytes() {
                    out.push_str(&format!("\\{byte:03o}"));
                }
            }
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
#[path = "../../tests/emit/input.rs"]
mod input;

#[cfg(test)]
mod tests {
    use super::{identifier, module_namespace, string};

    /// Every simple HGL name takes the `_hgl` suffix, including words
    /// that C++ or a platform's headers reserve or define as macros.
    #[test]
    fn a_simple_name_takes_the_hgl_suffix() {
        for name in [
            "total",
            "count_publications",
            "x1",
            "camelCase",
            "m",
            "t",
            "int",
            "errno",
            "likely",
            "EOF",
            "N",
            "MAX_SIZE",
            "FMT_BASE_H",
            "hgl_enum",
            "hgl_name",
            "linux",
            "typeof",
            "issubnormal",
            "htobe16",
            "min",
            "interface",
            "major",
            "minor",
            "alloca",
            "timerclear",
        ] {
            assert_eq!(identifier(name), format!("{name}_hgl"));
        }
    }

    /// Names starting or ending with `_`, or containing `__`, escape each
    /// `_` as `_1` and end with `_1hgl`, never producing `__` or `_`
    /// followed by an uppercase letter.
    #[test]
    fn an_underscore_boundary_name_is_escaped() {
        assert_eq!(identifier("_kept"), "_1kept_1hgl");
        assert_eq!(identifier("_A"), "_1A_1hgl");
        assert_eq!(identifier("add_"), "add_1_1hgl");
        assert_eq!(identifier("a__b"), "a_1_1b_1hgl");
        assert_eq!(identifier("_"), "_1_1hgl");
        assert_eq!(identifier("__"), "_1_1_1hgl");
        assert_eq!(identifier("_1_"), "_11_1_1hgl");
        for name in [
            "_kept", "_A", "add_", "a__b", "int", "EOF", "_", "__", "_1_", "a_hgl_",
        ] {
            let written = identifier(name);
            assert!(!written.contains("__"), "{name} -> {written}");
            assert!(!written.ends_with('_'), "{name} -> {written}");
            assert!(
                !written
                    .strip_prefix('_')
                    .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase())),
                "{name} -> {written}"
            );
        }
    }

    /// No two names give one identifier, and none collides with the
    /// target's own names (`m_`, `t_`, `impl_`, `out_`, `wiring_`, ...).
    #[test]
    fn no_two_names_give_one_identifier() {
        let names = [
            "a", "a_", "a_1", "a_1_", "a__", "_a", "a__1", "a_hgl", "a_hgl_", "a_1hgl", "a_1hgl_",
            "m", "m_", "t", "t_", "out", "out_", "impl", "impl_", "wiring", "wiring_", "int",
            "int_", "N", "N_", "_1", "__1", "_", "x_y", "x_1y", "x__y",
        ];
        let mut given: Vec<String> = names.iter().map(|name| identifier(name)).collect();
        given.extend(
            [
                "m_", "t_", "c_", "i_", "n_", "w_", "d_", "impl_", "out_", "wiring_", "state_",
                "kept_", "hgl_enum", "hgl_name",
            ]
            .into_iter()
            .map(str::to_string),
        );
        let mut unique = given.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), given.len(), "{given:?}");
    }

    /// A module's namespace is under `hgl`, with its own declarations in
    /// `m_`.
    #[test]
    fn a_module_is_a_namespace_of_its_own() {
        assert_eq!(
            module_namespace("demo.calc"),
            "::hgl::demo_hgl::calc_hgl::m_"
        );
        assert_eq!(module_namespace("a._b"), "::hgl::a_hgl::_1b_1hgl::m_");
        assert_eq!(module_namespace("a_.b"), "::hgl::a_1_1hgl::b_hgl::m_");
    }

    #[test]
    fn a_string_is_a_literal() {
        assert_eq!(string("demo.calc::sums"), "\"demo.calc::sums\"");
        assert_eq!(string("a\"b\\c\né"), "\"a\\\"b\\\\c\\n\\303\\251\"");
    }

    /// ERR-16, LEX-24: count decoded UTF-8 bytes, including U+0000.
    #[test]
    fn a_code_with_a_zero_byte_has_an_explicit_length() {
        assert_eq!(
            super::error_code("a\0é"),
            r#"::std::string_view{"a\000\303\251", 4}"#
        );
    }

    /// NATIVE-7: a named operator takes one `_` before its parameter types
    /// (`sqrt_f64`, NUM-14), and a symbol's, whose HGL name ends with `_`, two
    /// (`neg__f64`). Two operations share a name only where the library's
    /// template tells them apart by what they give or by a policy (OPS-4,
    /// NUM-3), or where both do the same.
    #[test]
    fn an_operation_is_named_by_what_it_takes() {
        let names: Vec<_> = hgl_lower::operations::OPERATIONS
            .iter()
            .map(|row| (super::operation(row).0, row))
            .collect();
        for expected in [
            "sqrt_f64",
            "neg__f64",
            "add__i64_i64",
            "eq__i64_i64_f64_f64",
        ] {
            assert!(names.iter().any(|(name, _)| name == expected), "{expected}");
        }
        for (index, (name, row)) in names.iter().enumerate() {
            for (_, other) in names[..index].iter().filter(|(other, _)| other == name) {
                let same = |private: &str, public: &str| {
                    [row.name, other.name] == [private, public]
                        || [row.name, other.name] == [public, private]
                };
                assert!(
                    (row.name, row.parameters) == (other.name, other.parameters)
                        || same("_dict_get", "get")
                        || (row.parameters == other.parameters
                            && (same("_list_len", "len")
                                || same("_set_len", "len")
                                || same("_dict_len", "len")))
                        || same("_set_has", "has")
                        || same("_dict_keys", "keys")
                        || same("_store_put", "put")
                        || same("rolling_number", "convert"),
                    "{name}: {row:?} and {other:?}"
                );
            }
        }
    }

    /// COLL-1, FN-15, NATIVE-7: a private provider requires its declared
    /// parameter modes, generic binders and result.
    #[test]
    fn private_providers_require_their_declared_contracts() {
        for (name, signature, matched, fallback) in [
            (
                "_set_insert",
                "<T>(var values: set<T>, member: T)",
                true,
                None,
            ),
            ("_set_insert", "<T>(values: set<T>, member: T)", false, None),
            (
                "_set_insert",
                "<T>(var values: set<T>, var member: T)",
                false,
                None,
            ),
            ("_list_len", "<Item>(values: list<Item>) -> i64", true, None),
            (
                "_list_len",
                "<T>(values: list<T>) -> bool",
                false,
                Some("fn__list_len"),
            ),
            (
                "_list_len",
                "<T>(const values: list<T>) -> i64",
                false,
                Some("fn__list_len"),
            ),
            (
                "_list_len",
                "<T, const N: i64>(values: list<T>) -> i64",
                false,
                Some("fn__list_len"),
            ),
        ] {
            let source =
                format!("module core part provider_contract\nnative const fn {name}{signature}\n");
            let (sources, program, diagnostics) =
                super::input::read_bundled_program(&[("provider_contract.hgl", &source)]);
            assert!(
                !diagnostics.has_errors(),
                "{}",
                hgl_diagnostics::render::to_string(&sources, &diagnostics)
            );
            let core = program.core().unwrap();
            let declaration = program.modules[core]
                .declarations
                .iter()
                .position(|item| item.name == name)
                .unwrap();
            let operations = super::Operations::of(&program);
            assert_eq!(
                operations.get(core, declaration).is_some(),
                matched,
                "{source}"
            );
            if let Some(fallback) = fallback {
                let (provider, _) =
                    super::provider(&program, &operations, core, declaration).unwrap();
                assert_eq!(provider, fallback, "{source}");
            }
        }
    }

    /// GEN-8, NATIVE-7: renaming the type parameters of these native
    /// candidates retains their operation rows and runtime providers.
    #[test]
    fn renamed_core_candidates_keep_their_runtime_providers() {
        use super::input::{read_bundled_program, read_program};
        use super::{Declared, Operations, provider};
        use hgl_analyser::CORE_FILES;
        use hgl_diagnostics::render;

        let declarations = [
            (
                "capabilities.hgl",
                "native impl const fn put<V>(store: GlobalState, const key: str, value: V)",
            ),
            (
                "collection_operations.hgl",
                "native impl const fn len<T>(values: list<T>) -> i64",
            ),
            (
                "collection_operations.hgl",
                "native impl const fn len<T>(values: set<T>) -> i64\n\
                 native impl const fn len<K, V>(values: dict<K, V>) -> i64",
            ),
            (
                "collection_operations.hgl",
                "native impl const fn has<K, V>(store: dict<K, V>, key: K) -> bool\n\
                 native impl const fn has<T>(store: set<T>, key: T) -> bool",
            ),
            (
                "collection_operations.hgl",
                "native impl const fn remove<K, V>(var values: dict<K, V>, key: K)\n\
                 native impl const fn remove<T>(var values: set<T>, key: T)",
            ),
            (
                "key_sets.hgl",
                "native impl const fn keys<K, V>(dictionary: dict<K, V>) -> set<K>\n\
                 native impl fn keys<K, V>(dictionary: dict<K, V>) -> set<K>",
            ),
            (
                "mapping.hgl",
                "native impl fn reduce<V, const associative: bool = associative(f)>(
    f: fn(V, V) -> V, items: list<V>, zero: V? = null) -> V
    requires associative",
            ),
            (
                "mapping.hgl",
                "native impl fn reduce<V,
    const associative: bool = associative(f),
    const commutative: bool = commutative(f),
>(f: fn(V, V) -> V, items: set<V>, zero: V? = null) -> V
    requires associative && commutative",
            ),
            (
                "mapping.hgl",
                "native impl fn reduce<K, V,
    const associative: bool = associative(f),
    const commutative: bool = commutative(f),
>(f: fn(V, V) -> V, items: dict<K, V>, zero: V? = null) -> V
    requires associative && commutative",
            ),
            (
                "mapping.hgl",
                "native impl fn reduce<L, R, const associative: bool = associative(f)>(
    f: fn(L, R) -> L, items: list<R>, zero: L) -> L
    requires !associative",
            ),
            (
                "scalar_operators.hgl",
                "native impl const fn eq_<T>(lhs: T, rhs: T) -> bool
    requires !compare_(T, T)",
            ),
        ];
        let files = [("m.hgl", "module m\n")];
        let (sources, baseline, diagnostics) = read_bundled_program(&files);
        assert!(
            !diagnostics.has_errors(),
            "{}",
            render::to_string(&sources, &diagnostics)
        );

        let mut patched = CORE_FILES.map(|(path, text)| (path, text.replace("\r\n", "\n")));
        for (file, declaration) in declarations {
            let path = format!("<core>/native/{file}");
            let (_, text) = patched.iter_mut().find(|(name, _)| *name == path).unwrap();
            assert_eq!(
                text.matches(declaration).count(),
                1,
                "{file}: {declaration}"
            );
            let mut renamed = String::new();
            let separator = |c: char| !c.is_ascii_alphanumeric() && c != '_';
            for part in declaration.split_inclusive(separator) {
                let word = part.trim_end_matches(separator);
                renamed.push_str(match word {
                    "K" => "Key",
                    "V" => "Value",
                    "T" => "Item",
                    "L" => "Left",
                    "R" => "Right",
                    _ => word,
                });
                renamed.push_str(&part[word.len()..]);
            }
            *text = text.replacen(declaration, &renamed, 1);
        }
        let (sources, renamed, diagnostics) = read_program(
            files
                .into_iter()
                .chain(patched.iter().map(|(path, text)| (*path, text.as_str()))),
        );
        assert!(
            !diagnostics.has_errors(),
            "{}",
            render::to_string(&sources, &diagnostics)
        );

        let core = baseline.core().unwrap();
        let renamed_core = renamed.core().unwrap();
        let count = baseline.modules[core].declarations.len();
        assert_eq!(count, renamed.modules[renamed_core].declarations.len());
        let baseline_ops = Operations::of(&baseline);
        let renamed_ops = Operations::of(&renamed);
        // These substitutions preserve declaration order. Comparing every
        // listed native also checks the untouched overloads and private alias.
        let mut changed_providers = Vec::new();
        for index in 0..count {
            let Some(before) = Declared::of(&baseline, core, index) else {
                continue;
            };
            let after = Declared::of(&renamed, renamed_core, index).unwrap();
            let id = baseline_ops.get(core, index).unwrap();
            assert_eq!(renamed_ops.get(renamed_core, index), Some(id), "{after:?}");
            assert_eq!(before.form, after.form, "{after:?}");
            let pinned = provider(&baseline, &baseline_ops, core, index).unwrap();
            assert_eq!(
                provider(&renamed, &renamed_ops, renamed_core, index),
                Some(pinned.clone()),
                "{after:?}"
            );
            if before.name == "_store_put" {
                assert_eq!(before, after);
                assert_eq!(pinned.0, "put_GlobalState_str_V");
            }
            if before != after {
                changed_providers.push(pinned.0);
            }
        }
        assert_eq!(changed_providers.len(), 15);
        for pinned in [
            "put_GlobalState_str_V",
            "len_list_T_",
            "wire_keys_dict_K__V_",
        ] {
            assert!(
                changed_providers.iter().any(|name| name == pinned),
                "{pinned}"
            );
        }
    }

    /// UNIT-10, UNIT-12 (#1506): unique locals keep their plain `identifier`,
    /// while distinct locals sharing a source spelling take disjoint `_l{id}_`
    /// names and scalar labels without creating `__` or reserved prefixes.
    #[test]
    fn duplicate_locals_get_distinct_identity_names() {
        use hgl_analyser::hir::{Local, ValueCategory};
        use hgl_analyser::{LocalKind, Scalar, Type};
        use hgl_diagnostics::Location;
        use hgl_source::{SourceMap, Span};

        let mut sources = SourceMap::new();
        let file = sources.add("test.hgl", "").expect("test file");
        let make = |name: &str| Local {
            name: name.to_string(),
            kind: LocalKind::Let,
            ty: Type::Scalar(Scalar::I64),
            at: Location::new(file, Span::new(0, 0)),
            category: ValueCategory::Connection,
            holds: None,
        };
        let locals = vec![
            make("unique"),
            make("answer"),
            make("answer"),
            make("_x"),
            make("_x"),
            make("a__b"),
            make("a__b"),
            make("answer_l1"),
        ];
        let names = super::LocalNames::of(&locals);
        assert_eq!(names.local(&locals, 0), "unique_hgl");
        assert_eq!(names.local(&locals, 1), "answer_hgl_l1_");
        assert_eq!(names.local(&locals, 2), "answer_hgl_l2_");
        assert_eq!(names.local(&locals, 3), "_1x_1hgl_l3_");
        assert_eq!(names.local(&locals, 4), "_1x_1hgl_l4_");
        assert_eq!(names.local(&locals, 5), "a_1_1b_1hgl_l5_");
        assert_eq!(names.local(&locals, 6), "a_1_1b_1hgl_l6_");
        assert_eq!(names.local(&locals, 7), "answer_l1_hgl");

        assert_eq!(names.scalar_label(&locals, 0), "\"unique\"");
        assert_eq!(names.scalar_label(&locals, 1), "\"answer#l1\"");
        assert_eq!(names.scalar_label(&locals, 2), "\"answer#l2\"");

        let mut given: Vec<String> = (0..locals.len())
            .map(|id| names.local(&locals, id))
            .collect();
        for written in &given {
            assert!(!written.contains("__"), "{written}");
            assert!(
                !written
                    .strip_prefix('_')
                    .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase())),
                "{written}"
            );
        }
        given.extend([
            super::temporary("answer", 1),
            super::input_watch(1),
            super::input_observer(1),
            super::input_count(1),
            super::input_held(1),
            super::template_parameter("answer"),
        ]);
        let mut unique = given.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), given.len(), "{given:?}");
    }
}
