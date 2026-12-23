use std::collections::BTreeSet;
use std::fmt;
use std::time::Duration;

use bia_core::catalog::Catalog;
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::Op;
use bia_core::outbox::{Outbox, apply_pulled, local_view};
use bia_core::state::{HOT_WINDOW_HOURS, SalesState};
use bia_core::sync::{
    HealthReply, MAX_PUSH_BATCH, OpResult, PullResponse, PushRequest, PushResponse, Snapshot, paths,
};
use leptos::logging::{error, warn};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::JsCast;
use leptos::wasm_bindgen::closure::Closure;
use web_sys::{EventSource, StorageEvent};

use crate::api::{ApiClient, ApiError, AuthCtx, use_api, use_auth};
use crate::app_update;
use crate::components::rejection::describe_refused_action;
use crate::storage::{self, StorageFull, keys};
use crate::ui::{Toast, ToastKind, use_toast};

const HEALTH_RETRY_INTERVAL: Duration = Duration::from_secs(5);
const CLOCK_TICK: Duration = Duration::from_secs(1);
const SLOW_SYNC_DELAY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmitError {
    NotSignedIn,
    StorageFull,
}

impl fmt::Display for SubmitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SubmitError::NotSignedIn => {
                formatter.write_str("Phiên đăng nhập đã hết hạn, vui lòng đăng nhập lại")
            }
            SubmitError::StorageFull => fmt::Display::fmt(&StorageFull, formatter),
        }
    }
}

impl std::error::Error for SubmitError {}

enum PullProgress {
    CaughtUp,
    Behind,
    Diverged,
}

struct EventStream {
    source: EventSource,
    _on_message: Closure<dyn FnMut()>,
    _on_error: Closure<dyn FnMut()>,
}

#[derive(Default)]
struct Runtime {
    is_started: bool,
    is_syncing: bool,
    is_sync_requested: bool,
    events: Option<EventStream>,
    health_retry: Option<TimeoutHandle>,
}

#[derive(Clone, Copy)]
pub struct SyncEngine {
    pub online: RwSignal<bool>,
    pub is_offline: RwSignal<bool>,
    pub is_sync_slow: RwSignal<bool>,
    pub pending: RwSignal<usize>,
    pub oldest_pending_at: RwSignal<Option<UtcMs>>,
    pub last_sync: RwSignal<Option<UtcMs>>,
    pub view: RwSignal<SalesState>,
    pub catalog: RwSignal<Catalog>,
    pub server_offset_ms: RwSignal<i64>,
    auth: AuthCtx,
    api: ApiClient,
    toast: Toast,
    runtime: StoredValue<Runtime, LocalStorage>,
}

impl SyncEngine {
    pub fn provide() -> SyncEngine {
        let engine = SyncEngine {
            online: RwSignal::new(false),
            is_offline: RwSignal::new(false),
            is_sync_slow: RwSignal::new(false),
            pending: RwSignal::new(0),
            oldest_pending_at: RwSignal::new(None),
            last_sync: RwSignal::new(None),
            view: RwSignal::new(SalesState::default()),
            catalog: RwSignal::new(Catalog::default()),
            server_offset_ms: RwSignal::new(0),
            auth: use_auth(),
            api: use_api(),
            toast: use_toast(),
            runtime: StoredValue::new_local(Runtime::default()),
        };
        provide_context(engine);
        engine
    }

    pub fn start(&self) {
        let is_first_start = self
            .runtime
            .try_update_value(|runtime| !std::mem::replace(&mut runtime.is_started, true))
            .unwrap_or(false);
        if is_first_start {
            self.show(load_snapshot(), &load_outbox());
            self.listen_to_other_tabs();
            storage::ask_to_persist();
        }
        self.check_health();
    }

    pub fn now(&self) -> UtcMs {
        UtcMs(js_sys::Date::now() as i64 + self.server_offset_ms.get_untracked())
    }

    pub fn submit(&self, op: Op) -> Result<(), SubmitError> {
        let actor = self
            .auth
            .me
            .with_untracked(|me| me.as_ref().map(|me| me.id.clone()))
            .ok_or(SubmitError::NotSignedIn)?;
        let now = self.now();
        let outbox = change_outbox(|outbox| {
            outbox.enqueue(&actor, op, now);
        })
        .map_err(|_| SubmitError::StorageFull)?;
        self.show(load_snapshot(), &outbox);
        if self.online.get_untracked() {
            self.request_sync();
        }
        Ok(())
    }

    fn request_sync(&self) {
        let was_syncing = self.runtime.try_update_value(|runtime| {
            runtime.is_sync_requested = true;
            std::mem::replace(&mut runtime.is_syncing, true)
        });
        if was_syncing != Some(false) {
            return;
        }
        let engine = *self;
        spawn_local(async move { engine.run_sync_rounds().await });
    }

    async fn run_sync_rounds(self) {
        let slow_sync_timer =
            set_timeout_with_handle(move || self.is_sync_slow.set(true), SLOW_SYNC_DELAY).ok();
        while self.take_sync_request() {
            if let Err(error) = self.sync_once().await {
                self.runtime
                    .update_value(|runtime| runtime.is_sync_requested = false);
                self.handle_sync_error(&error);
            }
        }
        if let Some(timer) = slow_sync_timer {
            timer.clear();
        }
        self.is_sync_slow.set(false);
    }

    fn take_sync_request(&self) -> bool {
        self.runtime
            .try_update_value(|runtime| {
                let is_requested = std::mem::take(&mut runtime.is_sync_requested);
                runtime.is_syncing = is_requested;
                is_requested
            })
            .unwrap_or(false)
    }

    fn handle_sync_error(&self, error: &ApiError) {
        match error {
            ApiError::Network => self.go_offline(),
            ApiError::Http { .. } if error.is_unauthorized() => {
                warn!("Sync stopped: the session expired, signing out");
                self.close_events();
                self.auth.clear();
            }
            ApiError::Http { status, code, .. } => {
                warn!("Sync stopped: server answered {status} {code}");
            }
        }
    }

    async fn sync_once(self) -> Result<(), ApiError> {
        if self.auth.token.with_untracked(Option::is_none) {
            return Ok(());
        }
        self.push_pending().await?;
        self.pull_new().await?;
        self.last_sync.set(Some(self.now()));
        Ok(())
    }

    async fn push_pending(self) -> Result<(), ApiError> {
        loop {
            let outbox = load_outbox();
            let ops = outbox.batch(MAX_PUSH_BATCH);
            if ops.is_empty() {
                return Ok(());
            }
            let batch_size = ops.len();
            let request = PushRequest {
                device_id: outbox.device_id,
                client_now: self.now(),
                ops,
            };
            let response: PushResponse = self.api.post(paths::PUSH, &request).await?;
            self.note_server_now(response.server_now);
            let snapshot = load_snapshot();
            let covered_seq = snapshot.as_ref().map_or(0, |stored| stored.seq);
            let outbox = self.ack(&response.results, covered_seq);
            self.show(snapshot, &outbox);
            if batch_size < MAX_PUSH_BATCH {
                return Ok(());
            }
        }
    }

    async fn pull_new(self) -> Result<(), ApiError> {
        loop {
            let Some(snapshot) = load_snapshot() else {
                return self.fetch_snapshot().await;
            };
            let after = snapshot.seq;
            let pull_path = format!("{}?after={after}", paths::PULL);
            let pull: PullResponse = self.api.get(&pull_path).await?;
            if pull.reset || pull.data_id != snapshot.data_id {
                return self.reset_snapshot().await;
            }
            let catalog = if pull.catalog_version == snapshot.catalog.version {
                None
            } else {
                Some(self.api.get::<Catalog>(paths::CATALOG).await?)
            };
            match self.apply_pull(after, &pull, catalog) {
                PullProgress::CaughtUp => return Ok(()),
                PullProgress::Behind => continue,
                PullProgress::Diverged => return self.fetch_snapshot().await,
            }
        }
    }

    fn apply_pull(
        &self,
        after: i64,
        pull: &PullResponse,
        catalog: Option<Catalog>,
    ) -> PullProgress {
        let Some(mut snapshot) = load_snapshot() else {
            return PullProgress::Diverged;
        };
        let Ok(fresh) = snapshot.filter_unseen_ops(after, &pull.ops) else {
            return PullProgress::Behind;
        };
        let pricing_catalog = catalog.as_ref().unwrap_or(&snapshot.catalog);
        let errors = apply_pulled(&mut snapshot.state, &fresh, pricing_catalog);
        if !errors.is_empty() {
            for (op_id, op_error) in errors {
                warn!("Pulled op {op_id} does not apply on the stored snapshot: {op_error}");
            }
            return PullProgress::Diverged;
        }
        snapshot.seq = fresh.last().map_or(snapshot.seq, |logged| logged.seq);
        if let Some(catalog) = catalog {
            snapshot.catalog = catalog;
        }
        snapshot
            .state
            .prune(self.now().minus_hours(HOT_WINDOW_HOURS));
        let is_behind = snapshot.seq < pull.last_seq;
        let results: Vec<OpResult> = fresh.iter().map(OpResult::from).collect();
        self.keep_snapshot(snapshot, &results);
        if is_behind {
            PullProgress::Behind
        } else {
            PullProgress::CaughtUp
        }
    }

    async fn fetch_snapshot(self) -> Result<(), ApiError> {
        let fetched = self.get_server_snapshot().await?;
        let is_stored_newer = load_snapshot().is_some_and(|stored| stored.seq > fetched.seq);
        if !is_stored_newer {
            self.keep_snapshot(fetched, &[]);
        }
        Ok(())
    }

    async fn reset_snapshot(self) -> Result<(), ApiError> {
        let snapshot = self.get_server_snapshot().await?;
        save_snapshot(&snapshot);
        let outbox = change_outbox_after_reply(Outbox::requeue_sent);
        let has_ops_to_push = !outbox.pending.is_empty();
        self.show(Some(snapshot), &outbox);
        if has_ops_to_push {
            self.request_sync();
        }
        Ok(())
    }

    async fn get_server_snapshot(self) -> Result<Snapshot, ApiError> {
        let snapshot: Snapshot = self.api.get(paths::SNAPSHOT).await?;
        self.note_server_now(snapshot.server_now);
        Ok(snapshot)
    }

    fn keep_snapshot(&self, snapshot: Snapshot, results: &[OpResult]) {
        save_snapshot(&snapshot);
        let outbox = self.ack(results, snapshot.seq);
        self.show(Some(snapshot), &outbox);
    }

    fn ack(&self, results: &[OpResult], covered_seq: i64) -> Outbox {
        let mut rejected = Vec::new();
        let outbox = change_outbox_after_reply(|outbox| {
            rejected = outbox.ack(results);
            outbox.drop_sent_up_to(covered_seq);
        });
        self.tell_refusals(&rejected);
        for result in rejected {
            warn!(
                "Server rejected op {}: {}",
                result.op_id,
                result.reason.unwrap_or_default()
            );
        }
        outbox
    }

    fn tell_refusals(&self, rejected: &[OpResult]) {
        let messages: BTreeSet<String> = rejected
            .iter()
            .map(|result| describe_refused_action(result.reason.as_deref()))
            .collect();
        for message in messages {
            self.toast.show(message, ToastKind::Error);
        }
    }

    fn show(&self, snapshot: Option<Snapshot>, outbox: &Outbox) {
        let (base, base_seq) = match snapshot {
            Some(snapshot) => {
                if self
                    .catalog
                    .with_untracked(|shown| shown != &snapshot.catalog)
                {
                    self.catalog.set(snapshot.catalog);
                }
                (snapshot.state, snapshot.seq)
            }
            None => (SalesState::default(), 0),
        };
        let (view, errors) = self
            .catalog
            .with_untracked(|catalog| local_view(&base, base_seq, outbox, catalog));
        for (op_id, op_error) in errors {
            warn!("Pending op {op_id} does not apply on this device: {op_error}");
        }
        self.view.set(view);
        self.pending.set(outbox.pending.len());
        self.oldest_pending_at.set(outbox.oldest_pending_at());
    }

    fn note_server_now(&self, server_now: UtcMs) {
        self.server_offset_ms
            .set(server_now.0 - js_sys::Date::now() as i64);
    }

    /// Asks the counter PC again a little later, after a request of a page got no answer.
    pub fn recheck_connection(&self) {
        self.schedule_health_check();
    }

    fn check_health(&self) {
        let engine = *self;
        spawn_local(async move {
            match engine.api.get::<HealthReply>(paths::HEALTH).await {
                Ok(reply) => {
                    engine.note_server_now(reply.server_now);
                    engine.go_online();
                }
                Err(_) => engine.go_offline(),
            }
        });
    }

    fn go_online(&self) {
        self.online.set(true);
        self.is_offline.set(false);
        self.open_events();
        self.request_sync();
        app_update::ask_for_shell_check();
    }

    fn go_offline(&self) {
        self.close_events();
        self.online.set(false);
        self.is_offline.set(true);
        self.schedule_health_check();
    }

    fn schedule_health_check(&self) {
        let is_scheduled = self
            .runtime
            .with_value(|runtime| runtime.health_retry.is_some());
        if is_scheduled {
            return;
        }
        let engine = *self;
        let retry = set_timeout_with_handle(
            move || {
                engine
                    .runtime
                    .update_value(|runtime| runtime.health_retry = None);
                engine.check_health();
            },
            HEALTH_RETRY_INTERVAL,
        );
        self.runtime
            .update_value(|runtime| runtime.health_retry = retry.ok());
    }

    fn open_events(&self) {
        let Some(token) = self.auth.token.get_untracked() else {
            return;
        };
        if self.runtime.with_value(|runtime| runtime.events.is_some()) {
            return;
        }
        let Ok(source) = EventSource::new(&format!("{}?token={token}", paths::EVENTS)) else {
            warn!("Cannot open the server event stream");
            return;
        };
        let engine = *self;
        let on_message = Closure::<dyn FnMut()>::new(move || engine.request_sync());
        // Going offline drops this closure, and a closure must not be dropped while it runs.
        let on_error =
            Closure::<dyn FnMut()>::new(move || spawn_local(async move { engine.go_offline() }));
        source.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        source.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        self.runtime.update_value(|runtime| {
            runtime.events = Some(EventStream {
                source,
                _on_message: on_message,
                _on_error: on_error,
            });
        });
    }

    fn close_events(&self) {
        let events = self
            .runtime
            .try_update_value(|runtime| runtime.events.take())
            .flatten();
        if let Some(events) = events {
            events.source.close();
        }
    }

    fn listen_to_other_tabs(&self) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let engine = *self;
        let on_storage = Closure::<dyn FnMut(StorageEvent)>::new(move |event: StorageEvent| {
            let is_sync_key = event
                .key()
                .is_none_or(|key| key == keys::OUTBOX || key == keys::SNAPSHOT);
            if is_sync_key {
                engine.show(load_snapshot(), &load_outbox());
            }
        });
        window.set_onstorage(Some(on_storage.as_ref().unchecked_ref()));
        on_storage.forget();
    }
}

pub fn use_sync() -> SyncEngine {
    expect_context::<SyncEngine>()
}

pub fn use_submit_op() -> impl Fn(Op) -> bool + Copy + Send + Sync + 'static {
    let sync = use_sync();
    let toast = use_toast();
    move |op| match sync.submit(op) {
        Ok(()) => true,
        Err(error) => {
            toast.show(error.to_string(), ToastKind::Error);
            false
        }
    }
}

pub fn use_ticking_now() -> ReadSignal<UtcMs> {
    let sync = use_sync();
    let (now, set_now) = signal(sync.now());
    match set_interval_with_handle(move || set_now.set(sync.now()), CLOCK_TICK) {
        Ok(handle) => on_cleanup(move || handle.clear()),
        Err(_) => warn!("Cannot start the one-second clock"),
    }
    now
}

pub fn load_or_create_device_id() -> Id {
    if let Some(device_id) = storage::load::<Id>(keys::DEVICE) {
        return device_id;
    }
    let device_id = Id::new_v7();
    if storage::save(keys::DEVICE, &device_id).is_err() {
        error!("Cannot save the device id on this device");
    }
    device_id
}

fn load_snapshot() -> Option<Snapshot> {
    storage::load(keys::SNAPSHOT)
}

fn save_snapshot(snapshot: &Snapshot) {
    if storage::save(keys::SNAPSHOT, snapshot).is_err() {
        error!("Cannot save the sales snapshot on this device");
    }
}

pub fn load_outbox() -> Outbox {
    storage::load_or_set_aside(keys::OUTBOX)
        .unwrap_or_else(|| Outbox::new(load_or_create_device_id()))
}

// Every tab of this browser shares bm.outbox: read it, change it and save it with no await in
// between, or one tab overwrites the ops of another and both hand out the same device_seq.
fn change_outbox(change: impl FnOnce(&mut Outbox)) -> Result<Outbox, StorageFull> {
    let mut outbox = load_outbox();
    change(&mut outbox);
    storage::save(keys::OUTBOX, &outbox)?;
    Ok(outbox)
}

fn change_outbox_after_reply(change: impl FnOnce(&mut Outbox)) -> Outbox {
    change_outbox(change).unwrap_or_else(|_| {
        error!("Cannot save the outbox after the server answered");
        load_outbox()
    })
}
