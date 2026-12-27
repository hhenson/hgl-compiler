# Message frames

Messages put together from the pieces of a socket's read, where the pieces
of several messages are mixed and the last may be cut short.

## Problem

A link carries several messages at once. Each piece names the slot of its
message and says how many octets it has. One read ends where the socket's
buffer does, so its last piece may not be whole. A reader wants each
message's octets so far, and nothing of a piece it has only a part of.

## Features

- Slices of a `bytes` ([EXPR-35][expressions]), and a whole number read from
  one ([OPS-7][operators]).
- `bytes` built in place, piece by piece ([TYPE-1][types],
  [TYPE-24][types]).
- A compound assignment to an element of a list ([EXPR-18][expressions]).
- An `if` as a value, one branch of which leaves the function
  ([CTRL-10][control]).
- A list comprehension over a range ([EXPR-16][expressions],
  [EXPR-17][expressions]).

## How it works

`pieces_of` cuts what was read into pieces. The octets from 1 to 5 are the
size, and the piece is as many after them:

```hgl
while len(rest) >= 5 {
    let size: i64 = convert<i64>{invalid: .fail}(rest[1:5])
    append(pieces, Piece(slot: rest[0], size: size, octets: rest[5:5 + size]))
    rest = rest[5 + size:]
}
```

A slice takes what there is and fails for no end ([EXPR-35][expressions]),
so a last piece that is cut short is shorter than its size. The slices
can share the memory of `read` ([TYPE-24][types]).

A piece has its slot, the size its header gives, and the octets that came:

```hgl
export struct Piece {
    slot: i64
    size: i64
    octets: bytes
}
```

`assembled` starts each message empty and adds each piece to its own:

```hgl
export const fn assembled(pieces: list<Piece>, slots: i64) -> list<bytes> {
    var messages = [for slot in 0..<slots: convert<bytes>("")]
    for piece in pieces {
        messages[piece.slot] += if len(piece.octets) < piece.size {
            return messages
        } else {
            piece.octets
        }
    }
    return messages
}
```

The right side is evaluated before the message is looked up
([EXPR-18][expressions]). So where a piece is not whole the `return` leaves
with every message as it was, and nothing of that piece is added:

```hgl
let read = [piece(0, 3, "BUY"), piece(1, 4, "SE"), piece(0, 4, " 100")]
assert assembled(read, 2) == [convert<bytes>("BUY"), convert<bytes>("")]
```

A `bytes` keeps the pieces in blocks of memory, so a long message is not
copied again for each piece ([TYPE-24][types]).

## Run it

```console
$ hgl test . --target hgraph
passed   executable  examples.message_frames::pieces_of_two_messages_are_mixed
passed   executable  examples.message_frames::a_piece_that_is_not_whole_ends_the_reading
passed   executable  examples.message_frames::a_read_is_cut_into_its_pieces
passed   executable  examples.message_frames::a_size_counts_octets_and_not_characters
rejection cases: 0 passed, 0 failed
executable cases: 4 passed, 0 failed, 0 not run
```

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[operators]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[control]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
