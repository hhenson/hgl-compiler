//! What reaches what in a graph that calls or serves services
//! (`services::flow`; SVC-23, SVC-25, SVC-39).
//!
//! A flow is written as its sources: `keys(quotes)` for what an adaptor
//! reads of `quotes`, and `quotes()` for what a call of it gives. `?` marks
//! one that is only possible, and `~` a timing dependence without a
//! cycle step (SVC-23, SVC-40).

use std::rc::Rc;

use hgl_analyser::Program;

use super::{declaration, program, typed};
use crate::services::BodyId;
use crate::services::flow::{Certainty, Children, Flow, Flows, Source, Summary};

/// The interfaces the adaptors below serve and call, and the functions
/// they wire: `count_of`, `parse` and the rest are nodes, and `first_of`
/// is a graph that leaves out its second argument.
const SHARED: &str = r#"module m
struct Pair { a: i64
 b: i64 }
export feed ticks() -> i64
export feed other() -> i64
export subscribe quotes(symbol: str) -> f64
export subscribe scaled(key: i64) -> i64
export request place{timeout: duration = 5s}(x: i64) -> response<i64, i64>
channel wire(send: i64) -> i64
fn count_of(keys: set<str>) -> i64 { when valid(keys) { return 1 } }
fn pending_of(requests: dict<tuple<requestor_id, request_id>, i64>) -> i64 { when valid(requests) { return 1 } }
fn prices(n: i64) -> dict<str, f64> { when valid(n) { return {:} } }
fn answers(n: i64) -> dict<tuple<requestor_id, request_id>, result<i64, error>> { when valid(n) { return {:} } }
fn one() -> i64 { when { return 1 } }
fn some() -> dict<str, i64> { when { return {:} } }
fn taken(o: result<i64, error>) -> i64 { when valid(o) { return 1 } }
fn on(n: i64) -> bool { when valid(n) { return n > 0 } }
fn both(a: i64, b: i64) -> i64 { when valid(a) && valid(b) { return a + b } }
fn first_of(a: i64, b: i64) -> i64 => a
"#;

/// What `flow` holds, as the module says.
fn text(program: &Program, flows: &Flows<'_>, flow: &Flow) -> String {
    let name = |(module, one): (usize, usize)| &program.modules[module].declarations[one].name;
    let one = |source| {
        let mut text = match source {
            Source::Input(interface) => format!("keys({})", name(interface)),
            Source::Given(call) => format!("{}()", name(flows.call(call).interface)),
            Source::Child => "an open child".to_string(),
        };
        if flow.step(source).is_none() {
            text.push('~');
        }
        if flow.depends(source) == Some(Certainty::Possible) {
            text.push('?');
        }
        text
    };
    let mut sources: Vec<String> = flow.sources().map(one).collect();
    sources.sort();
    sources.dedup();
    sources.join(" ")
}

/// The lines `name = sources` of each output and `-> name = sources` of
/// each send of `summary`, sorted.
fn lines(program: &Program, flows: &Flows<'_>, summary: &Summary) -> Vec<String> {
    let name = |(module, one): (usize, usize)| &program.modules[module].declarations[one].name;
    let line = |name: String, flow| format!("{name} = {}", text(program, flows, flow));
    let outputs = summary.outputs.iter();
    let outputs = outputs.map(|(&id, flow)| line(name(id).clone(), flow));
    let sends = summary.sends.iter();
    let sends =
        sends.map(|(&call, flow)| line(format!("-> {}", name(flows.call(call).interface)), flow));
    let mut lines: Vec<String> = outputs.chain(sends).collect();
    lines.sort();
    lines
}

/// What the adaptor `a` that `text` declares after [`SHARED`] does, with
/// children judged as `children` says.
fn judged(text: &str, children: Children) -> Vec<String> {
    let program = program(&[("m.hgl", &format!("{SHARED}{text}"))]);
    let instances = typed(&program, Default::default());
    let mut flows = Flows::new(&program, &instances, children);
    let module = program.modules.iter().position(|one| one.path == "m");
    let module = module.expect("the fixture's module");
    let a = declaration(&program.modules[module], "a");
    let summary = flows
        .graph(BodyId::Declared((module, a)), &[])
        .expect("a has a body");
    lines(&program, &flows, &summary)
}

#[track_caller]
fn followed(text: &str, expected: &[&str]) {
    assert_eq!(judged(text, Children::Followed), expected, "{text}");
}

#[track_caller]
fn whole(text: &str, expected: &[&str]) {
    assert_eq!(judged(text, Children::Whole), expected, "{text}");
}

/// SVC-23 item 1: a path to an assigned output, and none through a channel
/// call (SVC-25). An argument that a graph leaves out reaches nothing.
#[test]
fn an_output_depends_on_what_reaches_it() {
    followed(
        "adaptor a serves quotes { quotes = prices(count_of(quotes.keys)) }\n",
        &["quotes = keys(quotes)"],
    );
    followed(
        "adaptor a serves quotes { quotes = prices(wire(count_of(quotes.keys))) }\n",
        &["-> wire = keys(quotes)", "quotes = "],
    );
    followed(
        "adaptor a serves quotes { quotes = prices(first_of(one(), count_of(quotes.keys))) }\n",
        &["quotes = "],
    );
    followed(
        "adaptor a serves quotes { quotes = prices(first_of(count_of(quotes.keys), one())) }\n",
        &["quotes = keys(quotes)"],
    );
}

/// SVC-23 item 1: "A call that the body makes of a `subscribe` or of a
/// `request` is a step of such a path, from its argument to its result."
/// In a run's graph it is none: the argument goes to what serves it.
#[test]
fn a_call_of_a_service_is_a_step_of_a_dependence() {
    followed(
        "adaptor a serves scaled {
    let up = quotes(\"x\")
    scaled = map(fn(k: i64) => taken(place(k).outcome), some_keys(count(scaled.keys)))
}
fn count(keys: set<i64>) -> i64 { when valid(keys) { return 1 } }
fn some_keys(n: i64) -> dict<i64, i64> { when valid(n) { return {:} } }
",
        &[
            "-> place = keys(scaled)",
            "-> quotes = ",
            "scaled = keys(scaled) place()",
        ],
    );
    // One call takes the key and nothing reads it; the other's result is
    // assigned.
    followed(
        "adaptor a serves ticks, scaled {
    let read = place(count(scaled.keys))
    ticks = taken(place(one()).outcome)
    scaled = known(taken(read.outcome))
}
fn count(keys: set<i64>) -> i64 { when valid(keys) { return 1 } }
fn known(n: i64) -> dict<i64, i64> { when valid(n) { return {:} } }
",
        &[
            "-> place = ",
            "-> place = keys(scaled)",
            "scaled = keys(scaled)~ place()",
            "ticks = place()",
        ],
    );
    // A graph called at two places composes its call twice.
    followed(
        "adaptor a serves ticks, scaled {
    ticks = asked(one())
    scaled = known(asked(count(scaled.keys)))
}
fn asked(x: i64) -> i64 => taken(place(x).outcome)
fn count(keys: set<i64>) -> i64 { when valid(keys) { return 1 } }
fn known(n: i64) -> dict<i64, i64> { when valid(n) { return {:} } }
",
        &[
            "-> place = keys(scaled)",
            "scaled = keys(scaled)~ place()",
            "ticks = place()",
        ],
    );
}

/// EXPR-7: a child selected by structure is followed alone, through a
/// graph, a `let` and a fixed list. A node joins what it takes.
#[test]
fn a_child_selected_by_structure_is_followed_alone() {
    let a = |ticks: &str| {
        format!(
            "adaptor a serves quotes, ticks {{
    let n = count_of(quotes.keys)
    let pair = Pair(a: n, b: one())
    quotes = prices(one())
    ticks = {ticks}
}}
fn swapped(p: Pair) -> Pair => Pair(a: p.b, b: p.a)
fn kept(p: Pair) -> Pair {{ when all_valid(p) {{ return p }} }}
fn sum(p: Pair) -> i64 {{ when all_valid(p) {{ return p.a }} }}
fn entry(entries: list<i64, 3>) -> i64 => entries[-1]
"
        )
    };
    let reached = "ticks = keys(quotes)";
    for (ticks, expected) in [
        ("pair.a", reached),
        ("pair.b", "ticks = "),
        ("swapped(pair).a", "ticks = "),
        ("swapped(pair).b", reached),
        ("kept(pair).b", reached),
        ("sum(pair)", reached),
        ("(n, one())[1]", "ticks = "),
        ("entry([n, one(), one()])", "ticks = "),
        ("entry([n, n, one()])", "ticks = "),
        ("entry([one(), one(), n])", reached),
        (
            "entry([for i in 0..<3: if i == 1 { n } else { one() }])",
            "ticks = ",
        ),
        (
            "entry([for i in 0..<3: if i == 2 { n } else { one() }])",
            reached,
        ),
        // EXPR-9: the connected literal itself has two fixed positions.
        ("[n, one()][0]", reached),
        ("[n, one()][1]", "ticks = "),
    ] {
        followed(&a(ticks), &["quotes = ", expected]);
    }
}

/// EXPR-3, CTRL-15: a variable is what its last assignment gave, in a
/// loop too, where a pass reads what the one before assigned.
#[test]
fn a_variable_is_what_it_was_last_assigned() {
    let a = |body: &str| {
        format!("adaptor a serves quotes, ticks {{\n    quotes = prices(one())\n{body}}}\n")
    };
    followed(
        &a("    var x = count_of(quotes.keys)
    let before = x
    x = one()
    ticks = x
"),
        &["quotes = ", "ticks = "],
    );
    for (passes, expected) in [
        (1, "ticks = "),
        (2, "ticks = keys(quotes)"),
        (3, "ticks = "),
    ] {
        followed(
            &a(&format!(
                "    var x = one()
    var y = count_of(quotes.keys)
    var z = one()
    for i in 0..<{passes} {{
        let held = z
        z = x
        x = y
        y = held
    }}
    ticks = z
"
            )),
            &["quotes = ", expected],
        );
    }
}

/// CTRL-1, CTRL-2: the condition of a temporal `if` or the selector of a
/// `switch` leads to all that its children give and send.
#[test]
fn a_selector_leads_to_what_its_children_give_and_send() {
    followed(
        "adaptor a serves quotes, ticks {
    let open = on(count_of(quotes.keys))
    quotes = prices(one())
    ticks = if open { wire(1) } else { other() }
}
",
        &[
            "-> wire = keys(quotes)",
            "quotes = ",
            "ticks = keys(quotes) other()",
        ],
    );
    // What a branch does not assign goes past the selection.
    followed(
        "adaptor a serves quotes, ticks {
    var x = one()
    var y = one()
    switch count_of(quotes.keys) {
        case 1: x = other()
        default: { }
    }
    quotes = prices(x)
    ticks = y
}
",
        &["quotes = keys(quotes) other()", "ticks = "],
    );
}

/// CTRL-5: what follows a temporal `if` that may return is in the other
/// branch, so the condition leads to it.
#[test]
fn what_follows_a_temporal_return_is_under_its_condition() {
    let early = |rest: &str| {
        format!(
            "adaptor a serves quotes, ticks {{
    quotes = prices(one())
    ticks = early(on(count_of(quotes.keys)))
}}
fn early(open: bool) -> i64 {{
{rest}}}
"
        )
    };
    followed(
        &early(
            "    if open { return one() }
    return taken(place(other()).outcome)
",
        ),
        &[
            "-> place = keys(quotes) other()",
            "quotes = ",
            "ticks = keys(quotes) other()~ place()",
        ],
    );
    followed(
        &early(
            "    let first = place(other())
    if open { return one() }
    return 1
",
        ),
        &["-> place = other()", "quotes = ", "ticks = keys(quotes)"],
    );
}

/// MAP-1: a `map`'s function calls a service, reads the entry it is given
/// and captures of the graph around it. The keys decide its children.
#[test]
fn a_map_is_followed_into_its_function() {
    followed(
        "adaptor a serves quotes, ticks {
    let n = count_of(quotes.keys)
    let all = map(fn(v: i64) => first_of(ask(v), n), some())
    quotes = prices(one())
    ticks = size(all)
}
fn ask(v: i64) -> i64 => taken(place(both(v, ticks())).outcome)
fn size(d: dict<str, i64>) -> i64 { when valid(d) { return 1 } }
",
        &[
            "-> place = ticks()",
            "quotes = ",
            "ticks = place() ticks()~",
        ],
    );
    // A service given as the function (SVC-3a).
    followed(
        "adaptor a serves quotes, scaled {
    quotes = map(quotes, names(count_of(quotes.keys)))
    scaled = folded(ticks())
}
fn names(n: i64) -> dict<str, str> { when valid(n) { return {:} } }
fn folded(n: i64) -> dict<i64, i64> { when valid(n) { return {:} } }
",
        &[
            "-> quotes = keys(quotes)",
            "quotes = keys(quotes) quotes()",
            "scaled = ticks()",
        ],
    );
}

/// ERR-7: a capture's `.value` is what the call gives, and `.error` comes
/// of whatever a node inside it takes.
#[test]
fn a_captures_error_comes_of_what_its_nodes_take() {
    let a = |read: &str| {
        format!(
            "adaptor a serves quotes, ticks {{
    let n = count_of(quotes.keys)
    let seen = capture(inside, other(), n)
    quotes = prices(one())
    ticks = {read}
}}
fn inside(a: i64, b: i64) -> i64 {{
    let unread = both(b, 1)
    return a
}}
fn failed(e: error) -> i64 {{ when valid(e) {{ return 1 }} }}
"
        )
    };
    followed(&a("seen.value"), &["quotes = ", "ticks = other()"]);
    followed(
        &a("failed(seen.error)"),
        &["quotes = ", "ticks = keys(quotes)"],
    );
}

/// A graph that calls itself is followed to the depth it is given, and
/// where that is not known settles on what every depth of it gives.
#[test]
fn a_recursive_graph_settles() {
    let a = |step: &str, depth: &str| {
        format!(
            "adaptor a{{depth: i64}} serves quotes, ticks {{
    let n = count_of(quotes.keys)
    quotes = prices(one())
    ticks = down(other(), n, {depth})
}}
fn down(x: i64, y: i64, const left: i64) -> i64 {{
    if left > 0 {{ return down({step}, left - 1) }}
    return x
}}
"
        )
    };
    for (step, depth, expected) in [
        ("x, y", "3", "ticks = other()"),
        ("x, y", "depth", "ticks = other()"),
        ("y, x", "2", "ticks = other()"),
        ("y, x", "3", "ticks = keys(quotes)"),
        ("y, x", "depth", "ticks = keys(quotes)? other()?"),
        ("x, y", "1000", "ticks = other()"),
        ("y, x", "1000", "ticks = keys(quotes)? other()?"),
        ("both(x, y), y", "depth", "ticks = keys(quotes)? other()"),
    ] {
        followed(&a(step, depth), &["quotes = ", expected]);
    }
}

/// CTRL-1: a value chooses what is composed. Where it is known one branch
/// is, and where it is not, only what both give is certain.
#[test]
fn a_value_chooses_what_is_composed() {
    let a = |option: &str, n: &str| {
        format!(
            "adaptor a{option} serves quotes, ticks {{
    let k = count_of(quotes.keys)
    quotes = prices({n})
    ticks = one()
}}
fn chosen{{const deep: bool}}(x: i64) -> i64 {{
    if deep {{ return x }}
    return one()
}}
fn followed{{deep: bool}}(x: i64) -> i64 {{
    if deep {{ return x }}
    return one()
}}
"
        )
    };
    let verbose = "{verbose: bool}";
    for (option, n, expected) in [
        ("", "if true { k } else { one() }", "quotes = keys(quotes)"),
        ("", "if 1 > 2 { k } else { one() }", "quotes = "),
        ("", "chosen{deep: true}(k)", "quotes = keys(quotes)"),
        ("", "chosen{deep: false}(k)", "quotes = "),
        // FN-18: without the mark it is a connection, which chooses later.
        ("", "followed{deep: false}(k)", "quotes = keys(quotes)"),
        (
            verbose,
            "if verbose { k } else { one() }",
            "quotes = keys(quotes)?",
        ),
        (
            verbose,
            "chosen{deep: verbose}(k)",
            "quotes = keys(quotes)?",
        ),
        (
            verbose,
            "if verbose { k } else { both(k, 1) }",
            "quotes = keys(quotes)",
        ),
        (
            verbose,
            "both(k, if verbose { k } else { one() })",
            "quotes = keys(quotes)",
        ),
    ] {
        followed(&a(option, n), &[expected, "ticks = "]);
    }
}

/// CTRL-15: a loop whose number of passes an option gives composes each
/// of them only where there is one.
#[test]
fn the_passes_of_an_option_are_possible() {
    followed(
        "adaptor a{depth: i64} serves quotes, ticks {
    var x = one()
    for i in 0..<depth { x = first_of(taken(place(count_of(quotes.keys)).outcome), x) }
    quotes = prices(one())
    ticks = x
}
",
        &[
            "-> place = keys(quotes)?",
            "quotes = ",
            "ticks = keys(quotes)~? place()?",
        ],
    );
}

/// The value of an adaptor's option, where its `bind` gives one that is
/// known, decides what the adaptor composes.
#[test]
fn a_known_option_decides_what_is_composed() {
    let text = "adaptor a{verbose: bool} serves quotes {
    quotes = prices(if verbose { count_of(quotes.keys) } else { one() })
}
const YES: bool = true
const NO: bool = false
";
    let program = program(&[("m.hgl", &format!("{SHARED}{text}"))]);
    let instances = typed(&program, Default::default());
    let mut flows = Flows::new(&program, &instances, Children::Followed);
    let module = program.modules.iter().position(|one| one.path == "m");
    let module = module.expect("the fixture's module");
    let named = |name: &str| declaration(&program.modules[module], name);
    let quotes = Source::Input((module, named("quotes")));
    let mut with = |option: Option<&str>| {
        let value = option.map(|option| {
            let value = program.modules[module].constants[named(option)].as_ref();
            &value.expect("a typed constant").value
        });
        let options: Vec<_> = value
            .map(|value| (0, Rc::new(value.clone())))
            .into_iter()
            .collect();
        let summary = flows.graph(BodyId::Declared((module, named("a"))), &options);
        let summary = summary.expect("a has a body");
        summary.outputs[&(module, named("quotes"))].depends(quotes)
    };
    assert_eq!(with(None), Some(Certainty::Possible));
    assert_eq!(with(Some("YES")), Some(Certainty::Certain));
    assert_eq!(with(Some("NO")), None);
}

/// SVC-49 item 7, SVC-39 item 1: a channel's `status` and `error`, and what
/// an HGL adaptor sets, are no steps. What is sent on a served channel is
/// an input like another (SVC-32).
#[test]
fn a_status_is_no_step() {
    followed(
        "adaptor a serves ticks, quotes {
    quotes = prices(wire(count_of(quotes.keys)))
    ticks = told(wire.status)
}
fn told(s: channel_status) -> i64 { when valid(s) { return 1 } }
",
        &["-> wire = keys(quotes)", "quotes = ", "ticks = "],
    );
    followed(
        "adaptor a serves wire, ticks {
    wire = 0
    wire.status = link(wire.send)
    ticks = both(wire.send, 1)
}
fn link(sent: i64) -> result<channel_status, error> { when valid(sent) { } }
",
        &["ticks = keys(wire)", "wire = "],
    );
}

/// What the entry of a run sends: the client of SVC-39's fifth rejection.
#[test]
fn a_runs_entry_is_followed_from_its_call() {
    let program = program(&[(
        "m.hgl",
        &format!(
            "{SHARED}fn client(x: i64) -> i64 => taken(place(both(x, ticks())).outcome)\n\
             test t {{ assert eval client([1]) == [1] }}\n"
        ),
    )]);
    let instances = typed(&program, Default::default());
    let mut flows = Flows::new(&program, &instances, Children::Followed);
    let module = program.modules.iter().find(|one| one.path == "m");
    let body = module.and_then(|one| one.test_bodies[0].as_ref());
    let mut entry = None;
    for statement in &body.expect("the test is typed").statements {
        let hgl_analyser::hir::Stmt::Assert { condition, .. } = statement else {
            continue;
        };
        condition.walk(&mut |value| {
            if let hgl_analyser::hir::ExprKind::Eval { call, .. } = &value.kind {
                entry = Some((**call).clone());
            }
        });
    }
    let summary = flows.entry(&entry.expect("the test has an eval"));
    assert_eq!(lines(&program, &flows, &summary), ["-> place = ticks()"]);
}

/// The second check of a run judges an outermost temporal child whole: all
/// it reads leads to all it gives and sends.
#[test]
fn a_child_judged_whole_joins_what_it_reads() {
    let text = "adaptor a serves quotes, ticks {
    let open = on(one())
    var x = one()
    var y = one()
    if open {
        x = ticks()
        y = taken(place(count_of(quotes.keys)).outcome)
    }
    quotes = prices(x)
    ticks = other()
}
";
    followed(
        text,
        &[
            "-> place = keys(quotes)",
            "quotes = ticks()",
            "ticks = other()",
        ],
    );
    whole(
        text,
        &[
            "-> place = keys(quotes) place() ticks()",
            "quotes = keys(quotes) place() ticks()",
            "ticks = other()",
        ],
    );
}

/// The rest of a body after a temporal return is in the child (CTRL-5).
#[test]
fn a_child_judged_whole_holds_what_follows_a_return() {
    whole(
        "adaptor a serves quotes, ticks {
    quotes = prices(one())
    ticks = early(on(one()), count_of(quotes.keys))
}
fn early(open: bool, n: i64) -> i64 {
    if open { return n }
    return taken(place(other()).outcome)
}
",
        &[
            "-> place = keys(quotes) other() place()",
            "quotes = ",
            "ticks = keys(quotes) other() place()",
        ],
    );
}

/// SVC-40 item 6: both arguments count for timing. Only the argument
/// made inside the child is a rank dependency through it.
#[test]
fn a_send_from_outside_stands_beside_a_child_judged_whole() {
    let a = |sent: &str| {
        format!(
            "adaptor a serves quotes, ticks {{
    let n = count_of(quotes.keys)
    quotes = prices(one())
    ticks = if on(one()) {{ both(wire({sent}), ticks()) }} else {{ 1 }}
}}
"
        )
    };
    whole(
        &a("n"),
        &[
            "-> wire = keys(quotes)",
            "quotes = ",
            "ticks = keys(quotes)~ ticks()",
        ],
    );
    whole(
        &a("both(n, 1)"),
        &[
            "-> wire = keys(quotes) ticks()",
            "quotes = ",
            "ticks = keys(quotes) ticks()",
        ],
    );
}

/// The adaptors of SVC-39's deliberate rejections, each as its table has
/// it, with this file's interfaces for the table's.
#[test]
fn the_adaptors_of_the_rejected_cycles_are_followed() {
    for (adaptor, expected) in [
        // `first`, and `own`, which calls what it serves.
        ("ticks { ticks = other() + 1 }", vec!["ticks = other()"]),
        ("ticks { ticks = ticks() + 1 }", vec!["ticks = ticks()"]),
        // `a1`: the cycle is through no output.
        (
            "scaled {
    let u = quotes(symbol_of(scaled.keys))
    scaled = {:}
}",
            vec!["-> quotes = keys(scaled)", "scaled = "],
        ),
        // `caller` and `stub`: the path is through the channel.
        (
            "quotes { quotes = prices(wire(count_of(quotes.keys))) }",
            vec!["-> wire = keys(quotes)", "quotes = "],
        ),
        (
            "wire { wire = rounded(quotes(name_of(wire.send))) }",
            vec!["-> quotes = keys(wire)", "wire = keys(wire)~ quotes()"],
        ),
        // `spy` and its `caller`.
        (
            "wire, other {
    wire = 0
    other = wire.send + 1
}",
            vec!["other = keys(wire)", "wire = "],
        ),
        (
            "place { place = answers(wire(pending_of(place.requests))) }",
            vec!["-> wire = keys(place)", "place = "],
        ),
        // `first` and `second` of the cycle of calls.
        (
            "held { held = place(1).outcome }",
            vec!["-> place = ", "held = place()"],
        ),
        (
            "place { place = answer(place.requests, held()) }",
            vec!["place = held() keys(place)"],
        ),
    ] {
        followed(
            &format!(
                "feed held() -> result<i64, error>
adaptor a serves {adaptor}
fn symbol_of(keys: set<i64>) -> str {{ when valid(keys) {{ return \"x\" }} }}
fn name_of(n: i64) -> str {{ when valid(n) {{ return \"x\" }} }}
fn rounded(price: f64) -> i64 {{ when valid(price) {{ return 1 }} }}
fn answer(requests: dict<tuple<requestor_id, request_id>, i64>, h: result<i64, error>) -> dict<tuple<requestor_id, request_id>, result<i64, error>> {{ when valid(requests) && valid(h) {{ return {{:}} }} }}
"
            ),
            &expected,
        );
    }
}

/// SVC-24: `fix` of the model as the table's three lines write it, whose
/// replies come back through a channel.
#[test]
fn the_three_rows_of_a_request_are_told_apart() {
    let sent = "-> wire = keys(place)";
    for (serves, body, expected) in [
        ("place", "place = answers(replies)", vec![sent, "place = "]),
        (
            "place, ticks",
            "place = answers(replies)
    ticks = pending_of(place.requests)",
            vec![sent, "place = ", "ticks = keys(place)"],
        ),
        (
            "place",
            "place = answers(both(replies, pending_of(place.requests)))",
            vec![sent, "place = keys(place)"],
        ),
    ] {
        followed(
            &format!(
                "adaptor a serves {serves} {{
    let replies = wire(pending_of(place.requests))
    {body}
}}
"
            ),
            &expected,
        );
    }
}

/// RED-5: a fold's combiner reads the members, what the one before gave
/// and its captures, and may leave out any of them.
#[test]
fn a_reduce_is_followed_into_its_combiner() {
    for (combiner, expected) in [
        ("acc + member + bias", "ticks = keys(quotes) other()"),
        ("acc + member", "ticks = keys(quotes)"),
    ] {
        followed(
            &format!(
                "adaptor a serves quotes, ticks {{
    let bias = other()
    quotes = prices(one())
    ticks = reduce(fn(acc: i64, member: i64) => {combiner}, row(count_of(quotes.keys)), 0)
}}
fn row(n: i64) -> list<i64> {{ when valid(n) {{ return [n] }} }}
"
            ),
            &["quotes = ", expected],
        );
    }
}

/// MESH-3, SVC-23: the key is sent through feedback. The host gives
/// the current result, with a dependence on the key for adaptor timing.
#[test]
fn an_outside_ask_keeps_its_key_and_result_separate() {
    followed(
        "mesh price(id: i64) -> result<i64, error> => ok(1)
adaptor a serves quotes { quotes = prices(taken(price(count_of(quotes.keys)))) }
",
        &["-> price = keys(quotes)", "quotes = keys(quotes)~ price()"],
    );
}
