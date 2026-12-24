//! The hgraph target's startup filter for nodes with active `ref` parameters
//! (TIME-3, TIME-10, FN-20; hgl-compiler#2050). The SDK cases live in
//! `hgl_cli`'s `ref_start`.

use super::{Emitted, emit_with};

/// [`emit_with`] for a runtime library that defines every native.
fn emit(files: &[(&str, &str)]) -> Emitted {
    emit_with(files, &|_| true)
}

/// The generated module unit for `demo.ref_start`.
fn unit(emitted: &Emitted) -> &str {
    &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-ref_start.cpp")
        .expect("the module's unit is written")
        .text
}

/// The slice of `unit` from the first `from` to the first `to` after it.
fn between<'u>(unit: &'u str, from: &str, to: &str) -> &'u str {
    let start = unit.find(from).unwrap_or_else(|| panic!("no `{from}`"));
    let end = unit[start..]
        .find(to)
        .unwrap_or_else(|| panic!("no `{to}` after `{from}`"));
    &unit[start..start + end]
}

/// TIME-3, TIME-10, FN-20: an active `ref` follower filters hgraph's
/// `schedule_on_start` callback before input-reading `expect` checks and
/// handlers, omits passive inputs from the startup condition, and leaves
/// passive-`ref` nodes unchanged. The start cycle's initial designation also
/// passes the designation prologue's and failure-watched wake guards
/// (hgl-compiler#2098).
#[test]
fn active_ref_startup_filter_precedes_expect_and_excludes_passive_inputs() {
    let emitted = emit(&[(
        "demo.ref_start.hgl",
        concat!(
            "module demo.ref_start\n",
            "errors { \"review.closed\" }\n",
            "fn permitted(ref x: i64, permit: i64) -> bool\n",
            "    expect permit == 1 raises \"review.closed\"\n",
            "{\n",
            "    when modified(x) && valid([]) { return true }\n",
            "}\n",
            "fn passive_ref(probe: i64, ref x: i64) -> bool {\n",
            "    when modified(probe) { return valid(x) }\n",
            "}\n",
            "fn with_state(ref x: i64, other: i64) -> i64 {\n",
            "    state n: i64 = 0\n",
            "    when modified(other) && valid([]) { n += 1 }\n",
            "    when valid([]) { return n }\n",
            "}\n",
            "fn with_alarm(ref x: i64, const delay: duration) -> i64 {\n",
            "    inject alarm\n",
            "    start { schedule(alarm, delay) }\n",
            "    when scheduled() && modified([]) { return 1 }\n",
            "    when modified(x) && valid([]) { return 2 }\n",
            "}\n",
            "fn with_designated(ref x: i64, y: i64, permit: i64) -> ref i64\n",
            "    expect permit == 1 raises \"review.closed\"\n",
            "{\n",
            "    when modified(x) && valid([]) { return y }\n",
            "}\n",
            "fn watched(ref x: i64, r: i64, permit: i64) -> bool\n",
            "    expect permit == 1 raises \"review.closed\"\n",
            "{\n",
            "    when modified(x) && valid([]) { return true }\n",
            "}\n",
            "fn watching(x: i64, permit: i64, r: i64?) -> bool => watched(x, r, permit)\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = unit(&emitted);

    let permitted = between(unit, "namespace n_::permitted_hgl", "namespace w_");
    assert!(
        permitted.contains("bool ref_start_pending_{true};"),
        "{permitted}"
    );
    assert!(
        permitted.contains("::hgraph::DateTime ref_start_time_{};"),
        "{permitted}"
    );
    assert!(
        permitted.contains("state_.set(state_type_{});"),
        "{permitted}"
    );
    assert!(
        permitted.contains("state_.modify().ref_start_time_ = ref_start_now_;"),
        "{permitted}"
    );
    let filter_pos = permitted
        .find("if (state_.ref().ref_start_pending_)")
        .expect("startup filter emitted");
    let expect_pos = permitted.find("// expect,").expect("expect guard emitted");
    assert!(filter_pos < expect_pos, "{permitted}");
    let filter = &permitted[filter_pos..expect_pos];
    assert!(
        filter.contains("ref_start_.ref_start_pending_ = false;"),
        "{filter}"
    );
    assert!(
        filter.contains("ref_start_now_ == ref_start_.ref_start_time_"),
        "{filter}"
    );
    assert!(
        filter.contains(
            "if (ref_start_now_ == ref_start_.ref_start_time_ && !(ref_start_designated_ || (::hglrt::fn_is_active(x_hgl) && ::hglrt::ticked(x_hgl, input_loss_0_))))"
        ),
        "{filter}"
    );
    // hgl-compiler#2098: the start cycle's initial designation is read
    // before the filter, only while the first evaluation is pending.
    let declared = permitted
        .find(
            "const bool ref_start_designated_ = state_.ref().ref_start_pending_ && \
             ref_start_now_ == state_.ref().ref_start_time_ && \
             ((::hglrt::fn_is_active(x_hgl) && ::hglrt::fn_valid(x_hgl)));",
        )
        .expect("flag declared");
    assert!(declared < filter_pos, "{permitted}");
    assert!(
        !filter.contains("permit_hgl"),
        "passive permit must not wake: {filter}"
    );

    let passive = between(unit, "namespace n_::passive_ref_hgl", "namespace w_");
    assert!(!passive.contains("ref_start_pending_"), "{passive}");

    let stateful = between(unit, "namespace n_::with_state_hgl", "namespace w_");
    assert!(
        stateful.contains("kept_.ref_start_time_ = ref_start_now_;"),
        "{stateful}"
    );
    assert!(
        stateful.contains("if (kept_.ref_start_pending_)"),
        "{stateful}"
    );
    assert!(
        stateful.contains("kept_.ref_start_pending_ = false;"),
        "{stateful}"
    );
    assert!(
        stateful.contains("ref_start_now_ == kept_.ref_start_time_"),
        "{stateful}"
    );
    assert!(
        stateful.contains("::hglrt::fn_is_active(other_hgl) && ::hglrt::ticked(other_hgl, "),
        "{stateful}"
    );

    let alarm = between(unit, "namespace n_::with_alarm_hgl", "namespace w_");
    let alarm_filter = between(alarm, "if (state_.ref().ref_start_pending_)", "// when,");
    assert!(alarm_filter.contains("timer_woke_"), "{alarm_filter}");

    let designated = between(unit, "namespace n_::with_designated_hgl", "namespace w_");
    let des_filter = designated
        .find("if (state_.ref().ref_start_pending_)")
        .expect("startup filter emitted");
    let des_prologue = designated
        .find("::hglrt::after_eval(")
        .expect("designation prologue emitted");
    assert!(des_filter < des_prologue, "{designated}");
    // hgl-compiler#2098: the prologue's wake guard keeps the start cycle's
    // initial designation, before the `expect` check.
    let des_guard = designated
        .find("if (!(::hglrt::ticked(x_hgl, input_loss_0_) || ref_start_designated_))")
        .expect("prologue wake guard keeps the initial designation");
    let des_expect = designated.find("// expect,").expect("expect guard emitted");
    assert!(
        des_prologue < des_guard && des_guard < des_expect,
        "{designated}"
    );

    // hgl-compiler#2098: so does the wake guard of a node with a
    // failure-watched input (ERR-12), the instance `watching` reads.
    let reader = unit
        .match_indices("namespace n_::watched_hgl")
        .map(|(at, _)| &unit[at..])
        .map(|rest| &rest[..rest.find("namespace w_").expect("node ends")])
        .find(|node| node.contains("hgl.failure.input"))
        .expect("the reading instance of `watched`");
    let watched_guard = reader
        .find(
            "if (!(ref_start_designated_ || (::hglrt::fn_is_active(x_hgl) && ::hglrt::ticked(x_hgl, input_loss_0_)) || ",
        )
        .expect("watched wake guard keeps the initial designation");
    let watched_expect = reader.find("// expect,").expect("expect guard emitted");
    assert!(watched_guard < watched_expect, "{reader}");
}

/// Extract the quoted `TypeRegistry` scalar name from a `register_scalar` line.
fn registry_name(line: &str) -> &str {
    let start = line.find("(\"").expect("opening quote") + 2;
    let end = line[start..].find("\");").expect("closing quote");
    &line[start..start + end]
}

/// TIME-3, TIME-10: test-local nodes and module-level operator candidates with
/// the same display name that gain state only for `ref_start_pending_` keep
/// distinct quoted `TypeRegistry` names.
#[test]
fn shared_display_name_active_ref_nodes_register_distinct_state_names() {
    let emitted = emit(&[(
        "demo.ref_start.hgl",
        concat!(
            "module demo.ref_start\n",
            "operator read_ref<T>(value: T) -> i64\n",
            "impl fn read_ref(ref value: i64) -> i64 { when valid([]) { return 1 } }\n",
            "impl fn read_ref(ref value: bool) -> i64 { when valid([]) { return 2 } }\n",
            "fn both_candidates(a: i64, b: bool) -> i64 => read_ref(a) + read_ref(b)\n",
            "test first {\n",
            "    fn awake(ref x: i64) -> bool {\n",
            "        when valid([]) { return modified(x) }\n",
            "    }\n",
            "    assert eval awake(x: [1]) == [true]\n",
            "}\n",
            "test second {\n",
            "    fn awake(ref x: i64) -> bool {\n",
            "        when valid([]) { return modified(x) }\n",
            "    }\n",
            "    assert eval awake(x: [2]) == [true]\n",
            "}\n",
            "test candidates {\n",
            "    assert eval both_candidates(a: [1], b: [true]) == [3]\n",
            "}\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = unit(&emitted);
    let test_names: Vec<&str> = unit
        .lines()
        .filter(|line| line.contains("register_scalar<") && line.contains("awake_hgl"))
        .map(registry_name)
        .collect();
    assert_eq!(test_names.len(), 2, "{test_names:?}");
    assert_ne!(test_names[0], test_names[1], "{test_names:?}");

    let candidate_names: Vec<&str> = unit
        .lines()
        .filter(|line| line.contains("register_scalar<") && line.contains("read_ref"))
        .map(registry_name)
        .collect();
    assert_eq!(candidate_names.len(), 2, "{candidate_names:?}");
    assert_ne!(
        candidate_names[0], candidate_names[1],
        "{candidate_names:?}"
    );
}

/// A controlled view of a node's inputs as its `eval` is entered: which
/// are active, valid and ticked, whether this is the first evaluation of
/// the start cycle, and whether its alarm is due.
struct View<'v> {
    start: bool,
    active: &'v [&'v str],
    valid: &'v [&'v str],
    ticked: &'v [&'v str],
    due: bool,
}

impl View<'_> {
    /// The value of one condition the emitted guards read, or a panic for
    /// one this view does not control.
    fn atom(&self, atom: &str, locals: &[(String, bool)]) -> bool {
        if let Some((_, value)) = locals.iter().rev().find(|(name, _)| name == atom) {
            return *value;
        }
        let call = |prefix: &str| {
            atom.strip_prefix(prefix)
                .and_then(|rest| rest.strip_suffix(')'))
        };
        if let Some(view) = call("::hglrt::fn_is_active(") {
            return self.active.contains(&view);
        }
        if let Some(view) = call("::hglrt::fn_valid(") {
            return self.valid.contains(&view);
        }
        if let Some(view) = call("::hglrt::ticked(") {
            return self.ticked.contains(&view);
        }
        if let Some(view) = atom.strip_suffix(".modified()") {
            return self.ticked.contains(&view);
        }
        if atom.ends_with(".invalidated()") {
            return false;
        }
        if atom.ends_with(".ref_start_pending_") || atom.starts_with("ref_start_now_ == ") {
            return self.start;
        }
        if atom.ends_with(".was_due()") || atom.ends_with(".is_scheduled_now()") {
            return self.due;
        }
        panic!("the view does not control `{atom}`")
    }
}

/// Evaluate the C++ condition `text`, made of `!`, `&&`, `||`,
/// parentheses and the atoms [`View::atom`] knows.
fn condition(text: &str, view: &View, locals: &[(String, bool)]) -> bool {
    // A small recursive-descent reader over the condition's bytes.
    struct Reader<'t> {
        text: &'t str,
        at: usize,
    }
    impl Reader<'_> {
        fn skip(&mut self) {
            while self.text[self.at..].starts_with(' ') {
                self.at += 1;
            }
        }
        fn eat(&mut self, token: &str) -> bool {
            self.skip();
            let found = self.text[self.at..].starts_with(token);
            if found {
                self.at += token.len();
            }
            found
        }
        fn word(&mut self) -> String {
            self.skip();
            let start = self.at;
            let bytes = self.text.as_bytes();
            let named = |byte: u8| byte.is_ascii_alphanumeric() || b"_:.".contains(&byte);
            // A name, a call's parenthesised arguments, and any member
            // read after them: `state_.ref().ref_start_pending_`.
            while self.at < bytes.len() && (named(bytes[self.at]) || bytes[self.at] == b'(') {
                if bytes[self.at] == b'(' {
                    let mut depth = 0;
                    loop {
                        match bytes[self.at] {
                            b'(' => depth += 1,
                            b')' => depth -= 1,
                            _ => {}
                        }
                        self.at += 1;
                        if depth == 0 {
                            break;
                        }
                    }
                } else {
                    self.at += 1;
                }
            }
            assert!(self.at > start, "no atom at `{}`", &self.text[start..]);
            self.text[start..self.at].to_string()
        }
        fn atom(&mut self) -> String {
            let mut atom = self.word();
            if self.eat("==") {
                atom = format!("{atom} == {}", self.word());
            }
            atom
        }
        fn any(&mut self, view: &View, locals: &[(String, bool)]) -> bool {
            let mut value = self.all(view, locals);
            while self.eat("||") {
                value |= self.all(view, locals);
            }
            value
        }
        fn all(&mut self, view: &View, locals: &[(String, bool)]) -> bool {
            let mut value = self.one(view, locals);
            while self.eat("&&") {
                value &= self.one(view, locals);
            }
            value
        }
        fn one(&mut self, view: &View, locals: &[(String, bool)]) -> bool {
            if self.eat("!") {
                return !self.one(view, locals);
            }
            if self.eat("(") {
                let value = self.any(view, locals);
                assert!(self.eat(")"), "unbalanced `{}`", self.text);
                return value;
            }
            let atom = self.atom();
            view.atom(&atom, locals)
        }
    }
    let mut reader = Reader { text, at: 0 };
    let value = reader.any(view, locals);
    reader.skip();
    assert_eq!(reader.at, text.len(), "unread `{}`", &text[reader.at..]);
    value
}

/// Run `eval`, one emitted `eval` hook, on `view` up to its first `expect`
/// line or handler: `None` where a guard returns before it, else the
/// `const bool` locals it read on the way. The designation prologue's
/// refresh, run as `eval` ends, is left out.
fn entered(eval: &str, view: &View) -> Option<Vec<(String, bool)>> {
    let end = ["// expect,", "// when,"]
        .iter()
        .filter_map(|marker| eval.find(marker))
        .min()
        .expect("an `expect` line or a handler");
    let mut prefix = eval[..end].to_string();
    if let Some(from) = prefix.find("::hglrt::after_eval(") {
        let to = from + prefix[from..].find("});").expect("refresh ends") + 3;
        prefix.replace_range(from..to, "");
    }
    let lines: Vec<&str> = prefix.lines().map(str::trim).collect();
    let mut locals = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let line = line.trim_start_matches("[[maybe_unused]] ");
        if let Some(rest) = line.strip_prefix("const bool ") {
            let (name, value) = rest.split_once(" = ").expect("an initialised local");
            let value = condition(value.trim_end_matches(';'), view, &locals);
            locals.push((name.to_string(), value));
        } else if let Some(rest) = line.strip_prefix("if (") {
            let returns = rest.ends_with(") return;")
                || (lines.get(at + 1) == Some(&"{") && lines.get(at + 2) == Some(&"return;"));
            if returns {
                let text = rest
                    .strip_suffix(") return;")
                    .or_else(|| rest.strip_suffix(')'))
                    .expect("a guard's condition");
                if condition(text, view, &locals) {
                    return None;
                }
            }
        }
    }
    Some(locals)
}

/// The `eval` hook, among those of the nodes in `unit` whose namespace
/// is `namespace`, whose parameters hold `marker`: an instance of a node
/// given a reader has its own namespace of the same name.
fn eval_with<'u>(unit: &'u str, namespace: &str, marker: &str) -> &'u str {
    unit.match_indices(namespace)
        .map(|(at, _)| &unit[at..])
        .map(|rest| &rest[..rest.find("namespace w_").expect("node ends")])
        .filter_map(|node| node.find("static void eval(").map(|at| &node[at..]))
        .find(|eval| {
            eval.lines()
                .next()
                .is_some_and(|line| line.contains(marker))
        })
        .unwrap_or_else(|| panic!("no `eval` in `{namespace}` with `{marker}`"))
}

/// TIME-3, TIME-10, TIME-11, FN-20 (hgl-compiler#2098): on a controlled view
/// where an active `ref`'s initial designation is valid and has not ticked,
/// and nothing else woke the node, the startup filter, the designation
/// prologue's wake guard and the failure-watched wake guard (ERR-12) each
/// let the start cycle reach its `expect` line or handler, and the
/// designation is an input wake, ahead of a due alarm. After the start
/// cycle the same view returns before them: a designation alone is no wake.
#[test]
fn an_unticked_initial_designation_passes_every_start_guard_on_a_controlled_view() {
    let emitted = emit(&[(
        "demo.ref_start.hgl",
        concat!(
            "module demo.ref_start\n",
            "errors { \"review.closed\" }\n",
            "fn with_designated(ref x: i64, y: i64, permit: i64) -> ref i64\n",
            "    expect permit == 1 raises \"review.closed\"\n",
            "{\n",
            "    when modified(x) && valid([]) { return y }\n",
            "}\n",
            "fn watched(ref x: i64, r: i64, permit: i64) -> bool\n",
            "    expect permit == 1 raises \"review.closed\"\n",
            "{\n",
            "    when modified(x) && valid([]) { return true }\n",
            "}\n",
            "fn watching(x: i64, permit: i64, r: i64?) -> bool => watched(x, r, permit)\n",
            "fn watched_alarm(ref x: i64, r: i64, const delay: duration) -> i64 {\n",
            "    inject alarm\n",
            "    start { schedule(alarm, delay) }\n",
            "    when scheduled() && modified([]) && valid([]) { return 200 }\n",
            "    when valid([]) { if valid(x) { return 1 } }\n",
            "}\n",
            "fn watching_alarm(x: i64, const delay: duration, r: i64?) -> i64 =>\n",
            "    watched_alarm(x, r, delay)\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = unit(&emitted);
    let view = |start: bool, active: &'static [&'static str], due: bool| View {
        start,
        active,
        valid: &["x_hgl", "y_hgl", "permit_hgl"],
        ticked: &[],
        due,
    };

    // The designation prologue's wake guard (`references.rs`).
    let prologue = eval_with(unit, "namespace n_::with_designated_hgl", "designated:y");
    assert!(prologue.contains("::hglrt::after_eval("), "{prologue}");
    assert!(
        entered(prologue, &view(true, &["x_hgl"], false)).is_some(),
        "{prologue}"
    );
    assert!(
        entered(prologue, &view(false, &["x_hgl"], false)).is_none(),
        "{prologue}"
    );

    // The failure-watched wake guard (`nodes.rs`), on `watching`'s instance.
    let reader = eval_with(unit, "namespace n_::watched_hgl", "hgl.failure.input");
    assert!(
        entered(reader, &view(true, &["x_hgl"], false)).is_some(),
        "{reader}"
    );
    assert!(
        entered(reader, &view(false, &["x_hgl"], false)).is_none(),
        "{reader}"
    );

    // TIME-11: with a coincident due alarm, the designation is the input
    // wake, so `when valid([])` runs and the alarm's handler does not.
    let reader = eval_with(unit, "namespace n_::watched_alarm_hgl", "hgl.failure.input");
    let locals = entered(reader, &view(true, &["x_hgl", "r_hgl"], true)).expect("start cycle runs");
    let local = |name: &str| {
        locals
            .iter()
            .find(|(local, _)| local == name)
            .unwrap_or_else(|| panic!("no `{name}`"))
            .1
    };
    assert!(local("input_woke_"), "{reader}");
    assert!(!local("timer_woke_"), "{reader}");
    let locals = entered(reader, &view(false, &["x_hgl", "r_hgl"], true)).expect("alarm runs");
    assert!(
        locals
            .iter()
            .any(|(name, value)| name == "timer_woke_" && *value),
        "{reader}"
    );
}
