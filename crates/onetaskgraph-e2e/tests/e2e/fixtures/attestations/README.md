# Released board-review fixtures

`v0.19.2-board.json` and `v0.20.0-board.json` contain the unchanged items and private
local Markdown files written by those released binaries on 2026-12-15. Each binary
attested A and B (`plan-review`, by `ada`, bar `bar-1`), then copied the project from
private `authoring` to public `plans` through the loopback GitHub Projects store.
B depends on A and carries a repository and caller-owned quote metadata. The captured
copy report identifies every destination item; `items` are the board's persisted records
and `files` are the authoring store after its correspondence writes.

The CLI compatibility journey restores these records verbatim and the board's native
B-to-A edge. It checks the legacy reviews with and without authoring, independently
changes each authored input, and records one fresh board review after removing the
authoring records. No historical digest is recomputed when loading a fixture.
