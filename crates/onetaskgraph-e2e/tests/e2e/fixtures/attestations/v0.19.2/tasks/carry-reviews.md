---
title: Carry reviews
status: todo
project: launch
metadata:
  "onetaskgraph.attestations": {"plan-review":{"kind":"plan-review","by":"ada","at":"2026-12-12T16:00:04Z","content_digest":"sha256:6cb882ce2b5ae589e9e3f339d5a38a7edecd88c1f71fad28f548d9ce64e0f72d","bar":"bar-1"}}
---
## What

- Read each record under the version it names.
- Write every new record **under the canonical
  digest**, keeping its kind.

~~~sh
onetaskgraph project copy notes:launch --to linear
~~~

