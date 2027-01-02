## GEN-15

parser: partial

- Negation binds tighter than conjunction, which binds tighter than disjunction. The new `any` form and named Boolean terms await #367.

analyser: partial

- GEN-15b: a repeat under a `!` (GEN-16e), and a requirement that holds only with a repeat left out (GEN-16f, GEN-10g), has no answer. An `||` with a side that holds and an `&&` with one that does not are settled without it, in either order, and so are an `any` and an `each` over the elements they ask. `requires.cycle` is reported only where the answer needs it. Tests in `requirements::cycles` (#2386, #2449)
- The signature stage keeps the parts that one run of `&&` or `||` joins in written order, without the parentheses around them, and `!` around its operand. Tests in `requires_tree` (#5619)
- Left: this page does not yet list what the analyser does for the rest of GEN-15
