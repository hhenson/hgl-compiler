## FN-8

parser: done

- Reads positional and named packs and the `for` and `without` parts of a pack declared for a function.

analyser: partial

- Packs have no defaults, including one written after a glued `>=` (LEX-17), and are not const. A fixed parameter after either pack reports `pack.order`. A named pack names a type pack of its declaration.
- Function and operator calls bind leftover positional and named arguments to their corresponding packs and check the known element type. The HIR keeps each argument's pack slot and position or source name.
- A value pack shared with a forwarding callback is checked against the reflected bounds (GEN-10, GEN-17). A short pack reports at the closing parenthesis and a long one at the first excess argument.
- A native value declaration can borrow a homogeneous positional pack or capture heterogeneous positional and named endpoint packs. Reflected keys and types describe the original payloads (TIME-9).
- A second positional pack or a second named pack in one declaration reports `pack.duplicate` at its parameter name. A pack declared for a function counts as both kinds.
- Positional and named captures of the same type pack require a callback parameter reflecting that pack. Independent captures report local `pack.shared_capture` (GEN-1).
- A dependent call matches the supplied arguments to the selected callback, excluding the parameters named by `without`. A defaulted parameter is reflected and contributes no argument unless supplied. An argument that matches no parameter left, or a generic value rejected in the call's braces (an exclusion given twice), is reported at the call alone; no instance is made, so its body reports nothing that follows (#1628). A mistyped exclusion also leaves a callback's bounded reflected pack unchecked: its cardinality (GEN-10) is checked once the exclusion is known (#1745). A callback argument that fails to read suppresses its reflected pack's `pack.cardinality`; an empty reflection from a callback that reads is still checked (#1762). A failed callback leaves the pack unknown, so a sibling parameter typed `Ps[key]` adds no `pack.name` (ERR-9, #495, #713).
- An operator call matches an argument given by name to the callback's parameter of that name, in whatever order the call writes them: it takes that entry's key and type in a pack the callback names (FN-8b, EXPR-2, #5320).
- A function call reads an argument given by name in the place of the callback's parameter of that name (FN-8b, EXPR-5, #5544, `dependent_packs`).
- A function call checks the tail of a callback that forwards the caller's pack at the input each argument names, and the pack has the callback's order, in whatever order the call writes the names (FN-8b, GEN-7a.1, GEN-17, #5544, `dependent_packs`).
- An operator call gives the pack of a callback that forwards the caller's pack the callback's order, and a `requires` binds from a call's pack in that order, in whatever order the call writes the names (FN-8b, GEN-10b, GEN-17, #5830, `dependent_packs`).
- A call that leaves out a fixed named input of a callback that forwards the caller's pack reports `argument.missing` with the input's name, for functions and operators alike (FN-8b, GEN-17, #5830, `dependent_packs`). This is the rule of hgl_spec#748, in force before its pin by a ruling on #5830. An input with a default is not reported. A function call with a spread is not checked for this, also where the keys of the spread are known.
- Candidate inference reads the default of a `without` parameter before projecting a reflected pack. A written exclusion overrides that default (GEN-8).
- An entry of the enclosing declaration's pack given on to another pack, `inner(n: args["n"])`, has its type in the instance, which resolves that pack (GEN-7, #686).
- An operator call gives each entry of a pack declared for its callback as the callback's call would. A named or anonymous function entry is read against the callback parameter its key reaches. An anonymous entry takes its input types and kind there, and its body can resolve an open result (FN-17c, #3106). A value entry of the wrong type is rejected where the instance gives it on (`type.mismatch`, FN-19). A plain generic function's call reads its entries alike (FN-17e condition 2, #1624). The name of a function parameter of the caller is such an entry too, and is given on (FN-17e condition 1, #5297). In an instance, a call that passes a function parameter on to an operator beside the pack selects by the inputs of the function given, also for each key of a loop over the pack (GEN-7, CTRL-16, #2721). Core's fixed-size `map` passes a function entry on whole through its private `at_position` (FN-17 below).
- Left: align the names given to an ordinary named pack that shares its type pack with a callback (GEN-17, #5669).
- Reading: hgl_spec#748

lowering: partial

- Gives the runtime slots of a native value call with packed inputs, and identifies an instance by its captured types and keys, and by the function where an entry is one given whole (FN-17, #2720). Such an entry takes no slot, and what it captures follows the declaration's parameters (`hgl_lower::instances`).
- Left: a `capture` of a native that takes a pack is reported (`CAPTURE_INSTANCE`).

hgraph: partial

- C++ writes a concrete parameter for each captured argument in value functions, nodes, graphs, and lifted calls.
- FN-19 describes how the body reads and forwards these entries.
- Left: the forms the `lowering` entry reports.
