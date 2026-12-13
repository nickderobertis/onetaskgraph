# Design: a canonical Markdown digest

## Budgets

| Budget | Threshold | Basis |
| :-- | --: | :--: |
| `github-plan-copy-real-seconds-changed` | 3 s | arithmetic |
| Canonical parse | 9 ms | 100 MB/s |

## The form

The body is parsed into **events that say what it means**
**rather than how it is spelled**, and each event is one token.

* Blocks keep their kind and their order.
* Inline text is one run per *stretch of the same* `style` of characters.
+ Code keeps every byte.

```
indented or fenced, the same block
```

<details>
<summary>Why not hash the raw body</summary>

Because a tracker rewrites bullets, fences and emphasis without changing a word.

</details>

1. Parse.
2. Hash.
3. Tokenize, which is where:
   * whitespace collapses;
   * escapes are undone, \*here\* and in `<!-- \[html\] -->`.

See [https://example.com/日本語-design](<https://example.com/%E6%97%A5%E6%9C%AC%E8%AA%9E-design>) for the earlier draft.