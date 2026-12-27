# Two processes on one machine (8a, first part)

Run from the workspace root on Linux or macOS, outside the normal gate.

```sh
cargo run --locked --release -p hgl_net_tcp --example pair
```

The parent starts a copy of itself. Each binds a loopback listener on an
ephemeral port. A pipe barrier holds the first engine turn until both sides
have submitted their dials. The two processes must report the same winning
attempt and session. A second dial or live event fails the program.

Each side sends 4 MiB on one channel and 32 bytes each on 16 others.
The receiver checks every byte and counts each small transfer once, after
the first bulk bytes and before the last. An ordered close and its reply
finish the exchange. Three incoming heartbeats without exchange progress
fail the check and print the channel and transfer counts. Credit alone
does not reset the count. Times and engine turns are printed for comparison.
The program reports the configured heartbeat (2 s), death threshold
(6.25 s) and block size (16 KiB). A busy exchange need not send a heartbeat.

The library entry point is `hgl_net_tcp::peer::Peer`. Its owner supplies
two trusted process identities, a dedicated listener and the peer address.
The dial prefix names the starts. It provides no authentication. The graph
source takes admitted completions from its inbox. Between turns the owner
passes that batch and monotonic time to the peer and limits the next engine
wait to the remaining time to its deadline. There is no socket wait in the
peer and no worker thread. The channel owner consumes payloads and returns
credit. The protocol stays in `hgl_net::session`.

Virtual-time tests cover crossed opens, fragmented confirmation, expired
prefixes, retry, heartbeat and loss. The slow reader, image restart and
killed peer and locator scenarios belong to the next part.
