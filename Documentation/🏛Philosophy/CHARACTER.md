# The character of PLUGIN.NDI

← [Philosophy](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

## What it cares about

It cares that it never states what it did not measure. It cares that thirty computers agree on one policy.

## Its voice

The code explains why it prints its own ignorance: "a validator that silently omits the audio channel count reads as a validator that checked it and found nothing wrong" (`src/validate.rs:23`).

On a flat network and a routed one: "which reads identically to a camera being off" (`src/discovery.rs`, header).

On bandwidth guidance: the figures are "the wrong thing to quote as an observation" (`src/validate.rs`).

## Odd choices, and the scars behind them

- **Three sources of truth.** mDNS, the Discovery Server and a sweep. The difference between them is the finding.
- **A square root.** Linear scaling predicts 500 Mbps for UHD and "condemns links that work" (`src/validate.rs`).
- **A vendor tree, not a protocol tree.** The sources publish under `System/Vendors/NDI` so that a research agent does not clear the retained keys of a shipping agent (`src/mqtt.rs`, header).
- **Empty means absent.** A skipped key would leave the old value in the retained state.
- **The fleet view.** NDI's own dialog works on one computer. The tool diffs and writes a policy.

*Part of APK.audio. MIT Licence.*
