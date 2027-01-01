## GEN-28

analyser: done

- A type pack's name among type arguments outside an expansion, `tuple<Ts>`, `Pair<Ts>`, `echo<Ts>(x)` and a reference `echo<Ts>`, is `pack.unexpanded` at the name. The pack an enclosing expansion's pattern takes is one type there.
