# Copied plan reviews survive a tracker's rewrites

This project lands the version-2 attestation digest and the copy that writes it.

## Goals

* A review recorded on a plan stays valid on a copy whose body differs only by presentation.
* A change a reviewer would care about still voids it:
  1. a word of prose;
  2. a link's destination;
  3. a byte of code.
* Every record written before this release checks exactly as it did.

## Non-goals

> A tracker that changes the words it is sent is not reformatting, and its copy
> is reviewed again.

---

**Owner:** the attestation module, with *the copy* carrying records across.

```
cargo test -p onetaskgraph-core attestation
```

Further reading: [https://example.com/notes](<https://example.com/notes>) and the [design](<design.md>).