# langhub

A **generic language-proposal hub**. Store change packages (SLPs), discussion, revision history, and **spec snapshots** in SurrealDB. Any constructed language can use it; the hub does not know how to parse or prove a language.

A **prover** (for example the Kernel-0 checker in [sejlang](../sejlang)) is a separate program that:

1. Depends on this crate.
2. Loads a `(language, branch)` snapshot from the hub.
3. Interprets `snapshot.spec` (opaque JSON) and the gold / ill-formed corpus.
4. Interprets an SLP `delta` and, if the try is clean, writes a **new** snapshot.

Git holds hub code and your prover. The living spec lives in the database.

## What the hub stores

| Table | Role |
| --- | --- |
| `slp` | Language-change proposal (meta + delta + notes) |
| `revision` | Numbered snapshot of an SLP after each write (`n` 1-based, `slp` record link) |
| `comment` | Discussion on an SLP: optional `path` into a revision, `parent` replies, record links to `slp` / `revision` |
| `event` | try / apply / accept / comment |
| `language` | Languages this hub hosts |
| `branch` | Named line (`main`, experiments) → head version |
| `snapshot` | Spec JSON + corpus at one `(language, branch, version)` |
| `lang:current` | Living identity + `major.minor.patch` |
| `user` | Account (password hash stays in the store) |
| `session` | Web login token |

Tables are **SCHEMALESS**. Rust types in this crate are the type contract: extra DB fields are ignored on read; writes store the document the workbench understands.

## Versioning

`change` on an SLP:

| `change` | Meaning | Version bump on apply |
| --- | --- | --- |
| `additive` | Non-conflicting addition | minor+1 |
| `incompatible` | Breaks previous utterances of the **same** identity | major+1 |
| `generation` | New language identity | identity = SLP `language`, reset to `1.0.0` |

The hub does not apply deltas. A prover calls `Store::put_snapshot` with the next version.

## Connect

SurrealDB 3.2, for example:

```text
surreal start --user root --pass … ws://0.0.0.0:8000
```

Copy `.env.example` → `.env`. Precedence: already-exported shell env → `.env` → `langhub.toml`.

| Variable | Meaning |
| --- | --- |
| `LANGHUB_DB_URL` | `ws://host:8000` or `wss://host` |
| `LANGHUB_DB_USER` | user (default `root`) |
| `LANGHUB_DB_PASSWORD` | password (`LANGHUB_DB_PASS` also accepted) |
| `LANGHUB_DB_NS` | namespace (default `langhub`) |
| `LANGHUB_DB_NAME` | database (default `hub`) |

Aliases `SEJ_DB_*` and `sej.toml` are also read so an existing Sejlang workbench keeps working.

## Library

```rust
use langhub::{DbSettings, Store, Snapshot, LanguageInfo};

let store = Store::open_blocking(&DbSettings::from_root(root).unwrap())?;
let snap = store.get_snapshot_blocking("my-lang", "main", None)?;
```

Seed **your** bootstrap SLPs and first snapshot from the prover crate. langhub does not ship a language.

```text
store.migrate_blocking(&my_bootstrap_proposals())?;
store.put_snapshot_blocking(&my_first_snapshot)?;
```

## CLI

Hub operations only (no parser, no proofs):

```text
cargo run -- db
cargo run -- init
cargo run -- language list
cargo run -- snapshot get my-lang main
cargo run -- proposal list
cargo run -- proposal show SLP-0001
cargo run -- proposal comment SLP-0001 -m "…"
cargo run -- proposal comment SLP-0001 -m "on the root" --path delta.add_root.id=SAY
cargo run -- proposal comments SLP-0001
cargo run -- proposal history SLP-0001
```

`langhub` walks up from the current directory looking for `langhub.toml` or `.env`, or uses `--root` / `LANGHUB_ROOT`.

## Web UI

Public read; proposing and commenting require an account. First registered user is a maintainer.

```text
# terminal 1 — API (uses the same .env as the CLI)
cargo run --bin langhub-web -- --root .

# terminal 2 — Vite (proxies /api → :3000)
cd web
npm install
npm run dev
```

Open http://localhost:5173. The UI is React + Tailwind + shadcn-style primitives in `web/src/components/ui` (`components.json` is in place so later `npx shadcn add …` works). Restyle by changing CSS variables in `web/src/index.css`.

Production: `npm run build` in `web/`, then `langhub-web` serves `web/dist` and `/api`.

## Spec JSON

`snapshot.spec` is opaque. Index SLP tags anywhere in it with `SpecIndex::from_json`. A typical atom is an object with an `"slp"` string field.

The default `Delta` vocabulary (letters, roles, roots, slot values, gold, ill-formed) is a convenient change-package shape for slot-and-filler languages. Other families can leave those fields empty and put their own structure in `spec` plus comments on the SLP.

## Comments

`proposal comment` takes `--path` (part of the SLP document) and `--rev` (revision number from `proposal history`). Replies use `--parent`. Record links: `comment.slp` → `slp`, `comment.revision` → `revision`, `comment.parent_ref` → `comment`. Natural keys (`slp_id`, …) stay on the document so queries stay simple. Tables remain SCHEMALESS; extra `*_ref` fields are ignored on read.
