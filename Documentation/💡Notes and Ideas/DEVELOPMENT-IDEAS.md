# Development ideas in PLUGIN.NDI

← [Notes and Ideas](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

These are directions that the code and its history show. This page holds no to-do list. Roadmap items live only in the monorepo `roadmap.htm`.

## Be useful without the SDK

The crate does the parts that need no proprietary library: finding, configuration and path arithmetic. What needs a decoded frame is refused, not estimated.

## Policy as a file

`diff` exits 1 on drift, so it can be a check in a script.

## A tool that became a service

The same discovery code now runs as a standing agent (PLAN-3405.01). The command-line tools stay unchanged in the same image.

*Part of APK.audio. MIT Licence.*
