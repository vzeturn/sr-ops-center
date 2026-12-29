# ADR-0001: Browser pages in plain JavaScript

**Context.** The product is written in Rust. Its pages run in a browser, among them the browsers of TVs that are several years old and show one page for months.

**Choice.** The part that runs in the browser is plain JavaScript, HTML and CSS, compiled into the Rust program as text. No packages, no build step, no framework. The server writes every sentence and every figure; the browser only draws.

**Refused.** Rust as WebAssembly: larger files, no direct access to the page, and more to go wrong in an old TV browser. A framework with a build step: packages to watch and update, for eight pages.

**Consequences.** Files live in `crates/*/static/`. They must run in Chromium 85 (TVs of 2022), which rules out newer language and style features. Everything outside these folders stays Rust.
