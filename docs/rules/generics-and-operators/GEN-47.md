## GEN-47

analyser: partial

- An order condition is judged also where its comparison states no `requires` (GEN-45, #5218).
- A plain ordering requirement that repeats through a comparison guard records the guard for replay before ordinary candidate exclusion (GEN-16f, `requirements::a_nested_guard_repeat_can_remove_the_outer_order`).
- Order tests recognise positive repeats, reject a repeat through a negation, and leave a recursively required order out of a comparison guard. Replays from the outer order test when a guard repeats either the outer or a nested operand pair. Compares requirement verdicts along the replay path, including a requirement used through negation that can add the outer order when it fails. A positive repeat through plain Core ordering requirements is counted before ordinary requirement-cycle candidate exclusion. The pinned `examples.no_order` covers recursion through a tree.
