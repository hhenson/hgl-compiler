fn plain_widened_inside(open: bool, x: i64, probe: i64) -> bool {
    if open { presence_opt(probe, x) }
}

fn plain_widened_call(open: bool, x: i64, probe: i64) -> bool {
    if open { presence_opt(probe, widen_i64(x)) }
}

fn plain_widened_let(open: bool, x: i64, probe: i64) -> bool {
    if open {
        let y: i64? = x
        presence_opt(probe, y)
    }
}

fn mixed_plain_and_widened(open: bool, x: i64, probe: i64) -> bool {
    if open { presence(probe, x) } else { presence_opt(probe, x) }
}

fn route_list(idx: i64, ref items: list<i64, 3>) -> ref i64 {
    when valid(idx) { return items[idx] }
}

fn presence_list2(probe: i64, ref items: list<i64, 2>) -> bool {
    when modified(probe) { return valid(items) }
}

fn presence_list3(probe: i64, ref items: list<i64, 3>) -> bool {
    when modified(probe) { return valid(items) }
}

fn route_list_branch(open: bool, idx: i64, items: list<i64, 3>) -> i64 {
    if open { route_list(idx, items) }
}

fn route_pair(probe: i64, ref p: Pair, fallback: i64) -> ref i64 {
    when modified(probe) {
        if valid(p) { return p.left }
        return fallback
    }
}

fn route_pair_branch(open: bool, sel: i64, raw: Pair, fallback: i64, probe: i64) -> i64 {
    let p = pick_pair(sel, raw)
    if open { route_pair(probe, p, fallback) }
}

fn route_pair_choice(open: bool, sel: i64, raw: Pair, fallback: i64, probe: i64, const use_p: bool) -> i64 {
    let p = pick_pair(sel, raw)
    if open { route_pair(probe, if use_p { p } else { raw }, fallback) }
}

fn project_choice_in_branch(open: bool, sel: i64, raw: Pair, probe: i64, const use_p: bool) -> bool {
    let p = pick_pair(sel, raw)
    if open {
        presence(probe, (if use_p { p } else { raw }).left)
    } else {
        presence_pair(probe, p)
    }
}

fn route2(probe: i64, ref a: Pair, ref b: Pair) -> ref i64 {
    when modified(probe) {
        if valid(a) { return a.left }
        return b.left
    }
}

fn visit_pair(p: Pair) -> Pair {
    inject global_state
    let count = get<i64>(global_state, "visits") + 1
    put(global_state, "visits", count)
    return p
}

