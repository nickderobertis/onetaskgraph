## What

Teach the copy to carry a review across a tracker's rewrites, so a plan reviewed in its
authoring folder launches from its board copy with no second review.

* Read each record under the digest version it names.
  * A version-1 record is held to the raw body.
  * A version-2 record is held to the body's canonical form.
* Write every new record as version 2, **keeping the kind, the attester and**
  **the bar it was recorded against** exactly as they came.
* Leave `content_digest` and the `task digest` verb answering the bytes they answer today.

The steps run in this order:

3. Parse the body with `pulldown-cmark`.
4. Write its events as tokens, *keeping each* `inline code` *span* byte for byte.
5. Hash the canonical JSON of the whole document.

```rust
fn digest(body: &str) -> String {
    canonical(body)
}
```

```json
{"kind": "plan-review", "digest_version": 2}
```

See the [attestation contract](<https://example.com/contract>) and
the sketch below, kept at [example.com](<http://example.com>) for reference.

![The digest's inputs](https://example.com/inputs.png)

| Member | Kept |
| -- | -- |
| Words | yes |
| Bullets | no |

<!-- reviewer notes: \[kept\] as written, \[\[nested\]\] too -->

## Why

A tracker that only *reformats* what it stores should never cost a plan its review.