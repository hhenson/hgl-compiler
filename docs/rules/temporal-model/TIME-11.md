## TIME-11

hgraph: done

- The alarm keeps the earliest requested wake (CAP-5). An active publication
  or an active input's loss of its value takes precedence, even when a
  passive input publishes too. A designation switch of an active observed
  fixed list with something to sample also takes precedence (TIME-10).
  An unsubscribed or passivated input alone leaves the wake to the alarm.
  Only the timer's handlers run then (TIME-3).
  Branch entry (CTRL-2), a successful check on a passive argument (ERR-12,
  ERR-15) or a designation refresh (FN-16) requires a due alarm to run its handler.
  A node with no temporal inputs handles the alarm the same way.
- hgraph reports the loss of a scalar cleared in place alone. A node that asks
  what woke it reads every other loss from what its input's data or binding did
  in the cycle: a collection's, a removed key's, a designation's
  (`hglrt::LossWatch`, #1708). A fresh node sees no loss from before its
  start, including on restart after a captured failure (CTRL-2, ERR-8).
  A loss by itself cannot restart the captured part.
  Such a node asks its required inputs' validity in `eval`, so a value lost or
  given while another input holds it back is known there (TIME-4).
