# A plan written by onetaskgraph v0.19.2

Written by the released `onetaskgraph 0.19.2` binary (PyPI `onetaskgraph-cli==0.19.2`, the
release before attestation `digest_version`), unedited, into a folder of Markdown configured as
source `notes`: project `launch`, tasks `carry-reviews`, `follow-up` and `launch-it` (depending on
`carry-reviews`), and document `design`, each created with `--body-file`. The project and
`carry-reviews` were then attested `plan-review` by `ada` against bar `bar-1`, so their records
are version 1 as that release writes them, with no `digest_version`. `follow-up` holds a bare
Linear issue address and `design` a bare Linear document address, both of the loopback Linear;
the plan journey swaps that document address for the one its own copy of a reference document
lands at, since `design` carries no record that release wrote.

That release's `task digest` answered, for the files as they are here:

| Task | `content_digest` |
| --- | --- |
| `notes:carry-reviews` | `sha256:6cb882ce2b5ae589e9e3f339d5a38a7edecd88c1f71fad28f548d9ce64e0f72d` |
| `notes:follow-up` | `sha256:48b20c1d079ccb76dc715ee1d1e3869e3f323ba7c1a2991f272e7c721879f2d0` |
| `notes:launch-it` | `sha256:98bc7fa216692d1d5431a582fbcb5121637fa8d294b92c3ba43ebde7114580fa` |

and recorded the project's at `sha256:f90634d5b06b529b4a5a09506c761aa632da170e8b028134b2dc619eb28a71c4`.
`attestations.rs` puts the files back under `projects/`, `tasks/` and `documents/` and holds
every later release to those values.
