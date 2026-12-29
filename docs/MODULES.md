# Writing a module

A module is one crate that hands the base one description, `base::Module`. The base calls what is in the description and knows no module by name. A module is part of the program that is built; nothing is loaded while the program runs.

## Steps
1. Make the crate `crates/<id>` with `pub const MODULE: Module`.
2. Name it in the two lists `modules()`: `crates/web/src/main.rs` and `crates/service/src/main.rs`. No other file changes. `crates/base/tests/modules.rs` adds a third module this way and fails if the base needs to know more.

## The description
| Field | Meaning |
|---|---|
| `id` | Short name. The tables, jobs, settings and CSS of the module start with it. |
| `name` | Vietnamese and English. |
| `migrations` | One SQL text per step. A released step is never changed; a new one is added. |
| `wall` | What it shows on a TV; `None` if nothing. |
| `jobs` | Short work that repeats, or a task that runs all the time. The service runs them, the web program never does. A short job that runs at least once a minute feeds the wall: when it has not ended well for a while, the pages of the module say so instead of showing old news. |

## The wall part
- `pages`: each builds one or more scenes from `Ctx` (database, time, language). `usual: false` means that the page is shown only on a screen for which the administrator chose it. All pages are built in one read transaction, so their numbers agree.
- `script` calls `wall.page(kind, d => html)` for every kind of scene it uses. Every text goes through `wall.h`. No style in the HTML: a size that comes from data stands in `data-css`. The code must run in Chromium 85.
- `today`: its share of the page "today". `Tone::None` means "nothing to say".
- `alarm`: a scene that takes the whole screen until it is over.
- `steps`: what people did about something another module raised, asked by its reference ("fault:12").
- `seen`: time of the newest data and the age at which it is too old. Older data turns the page grey.

A wall page never carries the name, the address or an account of a device, the title of a risk or the name of a person. `crates/web/tests/wall.rs` looks for them in every page and state.

## Modules and each other
A module does not read the tables of another one. It writes an event with `db::event(db, now, kind, reference, data)` in the transaction of what happened. Another module reads events with `job::events` in a job of its own; each event reaches it exactly once.

| Event | Written by | Data |
|---|---|---|
| `fault.began` | monitor | began, place, major, everything, devices |
| `fault.major` | monitor | place, everything |
| `fault.joined` | monitor | into (the reference of the fault it now belongs to) |
| `fault.ended` | monitor | ended |

## Errors and switching off
An error or a panic in a page, a job or a share of "today" stays with that part: the others go on and the reason is kept on the server. With the setting `module.<id>` = `off` a module has no page and no job; its data stays.
