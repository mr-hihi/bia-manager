# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

Management app for a billiard club. One Rust binary (`bia-manager`) runs on the counter PC, stores the data in SQLite and serves a web UI to that PC and to staff phones on the club's Wi-Fi. Phones keep working while the PC is off and sync back later. `README.md` covers running on the counter PC, the Windows build, the firewall and the phone certificate setup.

All UI text and API error messages are Vietnamese; code, comments, logs and docs are English.

<!-- BEGIN AUTO-MANAGED: business-docs (/ba-add) -->
## Business domain docs — MUST READ BEFORE ANY WORK

Each domain has a feature map (what exists), test cases (the detailed spec: fields, rules,
statuses, API, permissions) and a test script (the test cases, executable). They are the
**source of truth**; code is the implementation, not the spec.

**Mandatory protocol — before writing, editing, reviewing or testing ANY code:**

1. Open the index `docs/business.md` and identify which domain(s) the task touches.
2. Read the feature map of every touched domain to find the features involved.
3. Read the test case groups of those features — a group is headed by the feature's name.
4. If code and test cases disagree → STOP and ask. Never silently treat the code as the spec.
5. If the change alters behavior → update the test cases and their scripted tests in the SAME
   change, and the feature map when a feature is added, renamed or removed. Specs describe the
   current state; they are never a changelog.
6. To test, run the test script: `cargo test -p bia-server --test <script>`, plus a test case ID
   such as `tc_sha_19` for one case. Never replay a test case file step by step.

| # | Domain | Feature map | Test cases | Test script |
|---|---|---|---|---|
| 1 | Giao ca & chấm công (Shift handover & attendance) | `docs/business/1-shift-attendance.md` | `docs/test-cases/1-shift-attendance.md` | `crates/server/tests/shift_attendance.rs` |
| 2 | Tính lương (Payroll) | `docs/business/2-payroll.md` | `docs/test-cases/2-payroll.md` | `crates/server/tests/payroll.rs` |
| 3 | Bán hàng (Sales) | `docs/business/3-sales.md` | `docs/test-cases/3-sales.md` | `crates/server/tests/sales.rs` |
| 4 | Thực đơn (Menu) | `docs/business/4-menu.md` | `docs/test-cases/4-menu.md` | `crates/server/tests/menu.rs` |
| 5 | Báo cáo doanh thu (Revenue report) | `docs/business/5-revenue-report.md` | `docs/test-cases/5-revenue-report.md` | `crates/server/tests/revenue_report.rs` |

Skip only for: typo / formatting fixes, dependency bumps, and pure read-only questions.
<!-- END AUTO-MANAGED: business-docs -->

## Commands

Toolchain: Rust stable ≥ 1.89 (edition 2024), `rustup target add wasm32-unknown-unknown`, `cargo install trunk --version 0.22.2 --locked`.

| Command | Use |
|---|---|
| `scripts/check.sh` | The gate: `cargo fmt --check`, clippy `-D warnings` for the host and for wasm32, all tests, the web build. Run before calling work done. |
| `scripts/build-web.sh` | `trunk build --release` into `crates/web/dist/`. |
| `scripts/dev.sh --data-dir /abs/path` | Builds the web UI, then runs the server with `--no-browser` on `http://localhost:8686/`. Extra arguments pass through (`--http-port`, `--https-port`, `--lan-mode https\|http`). The script runs from the repository root, so `--data-dir` must be absolute; without it the real per-user data folder is used. |
| `scripts/build-windows.sh` | Windows only (Git Bash + llvm-mingw); see `README.md`. |

Single crate or test:

```sh
cargo test -p bia-core
cargo test -p bia-core pricing::             # unit tests of one module
cargo test -p bia-server --test bills        # one integration test file in crates/server/tests/
cargo test -p bia-server --test bills <name> # one test
cargo clippy -p bia-web --target wasm32-unknown-unknown -- -D warnings
```

`bia-server` embeds `crates/web/dist/` at compile time (`rust-embed` in `crates/server/src/assets.rs`), and that folder is git-ignored. Run `scripts/build-web.sh` before building or testing `bia-server` on a fresh checkout, and again to see a web change through the server.

## Architecture

Three crates in one workspace:

- `crates/core` (`bia-core`) — domain rules with no I/O. Builds for the host and for `wasm32-unknown-unknown`, so the server and an offline phone compute the same result. Anything both sides must agree on lives here: ids, money (`Vnd = i64`), the club clock and business day, pricing, bill computation, permission codes (`perm.rs`), API path constants and wire types (`sync.rs`).
- `crates/server` (`bia-server`, binary `bia-manager`) — axum over HTTP and HTTPS, SQLite through `rusqlite`, embedded web assets.
- `crates/web` (`bia-web`) — Leptos client-side-rendered UI, built by trunk, plus the service worker `sw.js` that caches the app shell.

### Sales are an operation log

Table and bill activity is never written by a per-action REST endpoint. Each action is an `Op` (`crates/core/src/ops.rs`) wrapped in an `OpEnvelope` with a client-made `op_id`, `device_id` and `device_seq`. `SalesState::apply` (`crates/core/src/state.rs`) is the single reducer, used by both sides:

- **Phone / browser** (`crates/web/src/sync.rs`, `crates/core/src/outbox.rs`): an action goes into the outbox in `localStorage` (`bm.outbox`) and the screen shows `local_view` = the last server snapshot + the ops sent but not yet pulled back + the pending ops. The sync engine pushes batches to `paths::PUSH`, pulls the log after its sequence number from `paths::PULL`, falls back to `paths::SNAPSHOT`, and listens to server-sent events on `paths::EVENTS` to know when to pull.
- **Data import** (`crates/server/src/data_transfer.rs`): replaces the whole database in place and sets a new `data_id` in `meta`. Pull and snapshot answers carry it; a phone whose stored snapshot has another `data_id` reloads the snapshot, since its sequence number belongs to another log.
- **Server** (`crates/server/src/sync.rs`): `write_batch` holds the `sales` lock, applies each op to the in-memory `SalesState`, stores the op with its accepted / rejected status in the op log and the resulting rows in the sales tables, then publishes an event. A repeated `op_id` returns the stored result, so a phone can resend safely. An action the server takes itself (admin edit, booking, cancel a bill) goes through the same path as `write_server_op` with device id `server`.

Adding a sales action therefore means: a new `Op` variant and its `apply` arm in core, its permission check and storage on the server, and a caller in the web UI — not a new route.

The server keeps only a hot window in memory (`HOT_WINDOW_HOURS` = 48 h of open or recent sessions, loaded by `store::sales::load_hot`); reports, tax books and bill lists read SQLite.

### Server state and write rules

`AppState` (`crates/server/src/app.rs`) holds the `Db`, the in-memory `Catalog` (`RwLock`), the in-memory `SalesState` (`Mutex`), the `EventHub`, the config and the live LAN/TLS view.

- `Db::call` runs a closure on the one SQLite connection in a blocking task. `store/` holds the SQL, `routes/` the handlers, `reports/`, `tax/`, `inventory/` and `print/` the feature logic.
- A handler that commits to SQLite and then updates `AppState` must run its body through `app::run_to_completion`. The web client gives up after 5 s (`REQUEST_TIMEOUT_MS` in `crates/web/src/api.rs`); hyper then drops the handler future, yet a queued `Db::call` still commits, so the memory update after the `await` would be skipped and memory would drift from the database.
- Catalog edits (tables, price bands, menu, club settings, roles) go through `catalog_change::commit_catalog_change` / `commit_catalog_outcome`: one transaction, a `catalog_version` bump, a reload of the in-memory catalog and a `catalog` event. Return `CatalogOutcome::Unchanged` for a save that changes nothing so the version does not move.
- Handlers take `CurrentStaff` and call `staff.require(perm::…)`; the codes are the constants in `crates/core/src/perm.rs`.
- Schema changes are a new `crates/server/migrations/000N_*.sql` appended to `MIGRATIONS` in `crates/server/src/db.rs`; the applied count is kept in `PRAGMA user_version`. Never edit a migration that has shipped.
- On its first start the server seeds the club's tables, prices, menu and roles from `<data-dir>/shop-config.json`, or from the made-up sample `crates/server/seed/shop-config.json` when that file is missing.
- Never put real club details (name, phone, address, menu, prices), personal emails or private links in code, seeds, tests, docs or screenshots. They are settings: the director fills them in on the settings pages, or they come from `<data-dir>/shop-config.json`.

### Network layout

HTTP on 8686 and, in the default `--lan-mode https`, HTTPS on 8687 with a certificate signed by a local authority the server creates under `<data-dir>/tls/`. In that mode the HTTP listener redirects requests addressed to a LAN IP to HTTPS, except the phone onboarding paths (`/setup`, `/ca.crt`, health), and keeps serving loopback hosts; `hostguard.rs` also rejects any request whose `Host` is neither loopback nor one of the PC's current LAN IPs. A phone needs the secure origin for the service worker, which is what lets it open the app while the PC is off.

### Tests

- Core: unit tests beside the code, with builders in `bia_core::testkit` (feature `testkit`): a sample catalog, op builders, `state_after(ops)`.
- Server: integration tests in `crates/server/tests/`, driven through `common::Shop`, which opens a temp-dir state, issues director and cashier tokens and sends requests to the router in-process. Unit tests use `app::test_support::open_test_state`.
- Web: `cargo test -p bia-web` covers the non-DOM logic on the host.
