use std::time::Duration;

use bia_core::ids::Id;
use bia_core::print::{PrintFailure, PrintJob, PrintRequest, RECEIPT_ROOT_ID};
use bia_core::sync::{LOOPBACK_HOSTS, ServerEvent, event_kinds, fill_path_id, paths};
use leptos::ev;
use leptos::html::Iframe;
use leptos::logging::warn;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::JsCast;
use leptos::wasm_bindgen::closure::Closure;
use web_sys::{EventSource, HtmlIFrameElement, MessageEvent};

use crate::api::{ApiClient, AuthCtx, use_api, use_auth};
use crate::storage::{self, keys};
use crate::ui::{Toast, ToastKind, use_toast};

const REFRESH_INTERVAL: Duration = Duration::from_secs(30);
const MAX_FAILURE_CHARS: usize = 300;
const PAGE_NOT_OPENED: &str = "Không mở được trang hóa đơn";
const PRINT_REFUSED: &str = "Trình duyệt không in được";

pub fn is_loopback_hostname(hostname: &str) -> bool {
    LOOPBACK_HOSTS
        .iter()
        .any(|loopback| loopback.eq_ignore_ascii_case(hostname))
}

pub fn describe_print_failure(request: &PrintRequest) -> &'static str {
    match request {
        PrintRequest::Bill { .. } => "Lỗi in hóa đơn nhưng thanh toán đã thành công",
        PrintRequest::Reprint { .. } => "Lỗi in lại hóa đơn",
        PrintRequest::Temp { .. } => "Lỗi in phiếu tạm tính",
    }
}

pub fn build_receipt_url(job: &PrintJob, token: &str) -> String {
    format!(
        "{}?token={token}&job={}",
        job.request.build_receipt_path(),
        job.id
    )
}

fn list_waiting_jobs(fetched: Vec<PrintJob>, printing_id: Option<&Id>) -> Vec<PrintJob> {
    fetched
        .into_iter()
        .filter(|job| Some(&job.id) != printing_id)
        .collect()
}

fn shorten_failure(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::from(PAGE_NOT_OPENED);
    }
    trimmed.chars().take(MAX_FAILURE_CHARS).collect()
}

pub fn use_submit_print() -> impl Fn(PrintRequest) + Copy + 'static {
    let api = use_api();
    let toast = use_toast();
    move |request: PrintRequest| {
        spawn_local(async move {
            match api.post::<_, PrintJob>(paths::PRINT_JOBS, &request).await {
                Ok(_) => toast.show(
                    String::from("Đã gửi lệnh in tới máy tính"),
                    ToastKind::Success,
                ),
                Err(error) => toast.show(error.to_string(), ToastKind::Error),
            }
        });
    }
}

struct StationEvents {
    source: EventSource,
    _on_message: Closure<dyn FnMut(MessageEvent)>,
    _on_open: Closure<dyn FnMut()>,
}

// The runtime is dropped when the switch unmounts, maybe before its cleanup runs: an open stream
// or a live timer would then call closures and signals that no longer exist.
impl Drop for StationEvents {
    fn drop(&mut self) {
        self.source.close();
    }
}

struct RefreshTimer(IntervalHandle);

impl Drop for RefreshTimer {
    fn drop(&mut self) {
        self.0.clear();
    }
}

#[derive(Default)]
struct StationRuntime {
    events: Option<StationEvents>,
    refresh_timer: Option<RefreshTimer>,
    is_claiming: bool,
}

#[derive(Clone, Copy)]
struct Station {
    api: ApiClient,
    auth: AuthCtx,
    toast: Toast,
    waiting: RwSignal<Vec<PrintJob>>,
    printing: RwSignal<Option<PrintJob>>,
    runtime: StoredValue<StationRuntime, LocalStorage>,
}

impl Station {
    fn new() -> Station {
        Station {
            api: use_api(),
            auth: use_auth(),
            toast: use_toast(),
            waiting: RwSignal::new(Vec::new()),
            printing: RwSignal::new(None),
            runtime: StoredValue::new_local(StationRuntime::default()),
        }
    }

    fn start(&self) {
        self.open_events();
        let has_timer = self
            .runtime
            .with_value(|runtime| runtime.refresh_timer.is_some());
        if !has_timer {
            let station = *self;
            let timer = set_interval_with_handle(move || station.refresh(), REFRESH_INTERVAL)
                .ok()
                .map(RefreshTimer);
            self.runtime
                .update_value(|runtime| runtime.refresh_timer = timer);
        }
        self.refresh();
    }

    fn stop(&self) {
        self.runtime.try_update_value(|runtime| {
            runtime.events = None;
            runtime.refresh_timer = None;
        });
        self.waiting.try_set(Vec::new());
    }

    fn refresh(&self) {
        let station = *self;
        spawn_local(async move {
            let path = format!("{}?status=queued", paths::PRINT_JOBS);
            let fetched = match station.api.get::<Vec<PrintJob>>(&path).await {
                Ok(fetched) => fetched,
                Err(error) => {
                    warn!("Cannot read the print queue: {error}");
                    return;
                }
            };
            let waiting = station.printing.try_with_untracked(|printing| {
                list_waiting_jobs(fetched, printing.as_ref().map(|job| &job.id))
            });
            if let Some(waiting) = waiting {
                station.waiting.try_set(waiting);
                station.print_next();
            }
        });
    }

    fn print_next(&self) {
        let is_busy = self
            .printing
            .try_with_untracked(Option::is_some)
            .unwrap_or(true)
            || self
                .runtime
                .try_with_value(|runtime| runtime.is_claiming)
                .unwrap_or(true);
        if is_busy {
            return;
        }
        let next = self
            .waiting
            .try_update(|waiting| (!waiting.is_empty()).then(|| waiting.remove(0)))
            .flatten();
        let Some(job) = next else {
            return;
        };
        self.runtime
            .try_update_value(|runtime| runtime.is_claiming = true);
        let station = *self;
        spawn_local(async move {
            let claim_path = fill_path_id(paths::PRINT_JOB_CLAIM, &job.id);
            let claimed = station.api.post::<_, bool>(&claim_path, &()).await;
            station
                .runtime
                .try_update_value(|runtime| runtime.is_claiming = false);
            match claimed {
                Ok(true) => {
                    station.printing.try_set(Some(job));
                }
                Ok(false) => station.print_next(),
                Err(error) => warn!("Cannot claim print job {}: {error}", job.id),
            }
        });
    }

    fn receipt_url(&self) -> Option<String> {
        let token = self.auth.token.get()?;
        self.printing
            .with(|printing| printing.as_ref().map(|job| build_receipt_url(job, &token)))
    }

    fn handle_frame_load(&self, frame: &HtmlIFrameElement) {
        let Some(job) = self.printing.get_untracked() else {
            return;
        };
        let Some(window) = frame.content_window() else {
            return self.finish(job, Some(String::from(PAGE_NOT_OPENED)));
        };
        let Ok(loaded_path) = window.location().pathname() else {
            return self.finish(job, Some(String::from(PAGE_NOT_OPENED)));
        };
        if loaded_path != job.request.build_receipt_path() {
            return;
        }
        let document = frame.content_document();
        let has_receipt = document
            .as_ref()
            .and_then(|document| document.get_element_by_id(RECEIPT_ROOT_ID))
            .is_some();
        if !has_receipt {
            let page_text = document
                .and_then(|document| document.body())
                .and_then(|body| body.text_content())
                .unwrap_or_default();
            return self.finish(job, Some(shorten_failure(&page_text)));
        }
        let failure = window.print().err().map(|_| String::from(PRINT_REFUSED));
        self.finish(job, failure);
    }

    fn finish(&self, job: PrintJob, failure: Option<String>) {
        self.printing.set(None);
        if failure.is_some() {
            self.toast.show(
                String::from(describe_print_failure(&job.request)),
                ToastKind::Error,
            );
        }
        let api = self.api;
        spawn_local(async move {
            let reported = match failure {
                None => {
                    let path = fill_path_id(paths::PRINT_JOB_DONE, &job.id);
                    api.post::<_, ()>(&path, &()).await
                }
                Some(error) => {
                    let path = fill_path_id(paths::PRINT_JOB_FAILED, &job.id);
                    api.post::<_, ()>(&path, &PrintFailure { error }).await
                }
            };
            if let Err(error) = reported {
                warn!("Cannot report print job {} to the server: {error}", job.id);
            }
        });
        self.print_next();
    }

    fn open_events(&self) {
        let has_events = self.runtime.with_value(|runtime| runtime.events.is_some());
        let Some(token) = self.auth.token.get_untracked() else {
            return;
        };
        if has_events {
            return;
        }
        let Ok(source) = EventSource::new(&format!("{}?token={token}", paths::EVENTS)) else {
            warn!("Cannot open the server event stream for the print station");
            return;
        };
        let station = *self;
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            let is_print_job = event
                .data()
                .as_string()
                .and_then(|data| serde_json::from_str::<ServerEvent>(&data).ok())
                .is_some_and(|server_event| server_event.kind == event_kinds::PRINT_JOB);
            if is_print_job {
                station.refresh();
            }
        });
        let on_open = Closure::<dyn FnMut()>::new(move || station.refresh());
        source.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        source.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        self.runtime.update_value(|runtime| {
            runtime.events = Some(StationEvents {
                source,
                _on_message: on_message,
                _on_open: on_open,
            });
        });
    }
}

fn is_loopback_page() -> bool {
    web_sys::window()
        .and_then(|window| window.location().hostname().ok())
        .is_some_and(|hostname| is_loopback_hostname(&hostname))
}

fn load_station_setting() -> bool {
    storage::load::<bool>(keys::PRINT_STATION).unwrap_or(false)
}

#[component]
pub fn PrintStation() -> impl IntoView {
    is_loopback_page().then(|| view! { <StationSwitch /> })
}

#[component]
fn StationSwitch() -> impl IntoView {
    let auth = use_auth();
    let toast = use_toast();
    let station = Station::new();
    let is_enabled = RwSignal::new(load_station_setting());
    let frame = NodeRef::<Iframe>::new();
    let other_tab_listener = window_event_listener(ev::storage, move |event| {
        if event.key().as_deref() == Some(keys::PRINT_STATION) {
            is_enabled.set(load_station_setting());
        }
    });
    Effect::new(move |_| {
        if is_enabled.get() && auth.token.with(Option::is_some) {
            station.start();
        } else {
            station.stop();
        }
    });
    on_cleanup(move || {
        other_tab_listener.remove();
        station.stop();
    });
    let toggle = move |event: web_sys::Event| {
        let is_checked = event_target_checked(&event);
        is_enabled.set(is_checked);
        if let Err(error) = storage::save(keys::PRINT_STATION, &is_checked) {
            toast.show(error.to_string(), ToastKind::Error);
        }
    };
    view! {
        <label class="print-station">
            <input type="checkbox" prop:checked=move || is_enabled.get() on:change=toggle />
            <span>"Máy này in hóa đơn"</span>
        </label>
        <iframe
            class="print-frame"
            title="Hóa đơn đang in"
            aria-hidden="true"
            tabindex="-1"
            node_ref=frame
            src=move || station.receipt_url()
            on:load=move |_| {
                if let Some(frame) = frame.get_untracked() {
                    station.handle_frame_load(&frame);
                }
            }
        ></iframe>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ids::UtcMs;

    use super::*;

    fn job(id: &str, request: PrintRequest) -> PrintJob {
        PrintJob {
            id: Id::from(id),
            ..PrintJob::new_queued(request, UtcMs(1))
        }
    }

    fn bill_job(id: &str) -> PrintJob {
        job(
            id,
            PrintRequest::Bill {
                bill_id: Id::from("bill-7"),
            },
        )
    }

    fn waiting_ids(printing_id: Option<&str>) -> Vec<Id> {
        let printing_id = printing_id.map(Id::from);
        list_waiting_jobs(
            vec![bill_job("job-1"), bill_job("job-2")],
            printing_id.as_ref(),
        )
        .into_iter()
        .map(|waiting| waiting.id)
        .collect()
    }

    #[test]
    fn only_the_pc_itself_counts_as_a_print_station() {
        assert_eq!(
            [
                "localhost",
                "127.0.0.1",
                "[::1]",
                "LOCALHOST",
                "192.168.1.15"
            ]
            .map(is_loopback_hostname),
            [true, true, true, true, false]
        );
    }

    #[test]
    fn a_failed_payment_print_says_the_payment_still_went_through() {
        assert_eq!(
            [
                PrintRequest::Bill {
                    bill_id: Id::from("b-1")
                },
                PrintRequest::Reprint {
                    bill_id: Id::from("b-1")
                },
                PrintRequest::Temp {
                    session_id: Id::from("s-1")
                },
            ]
            .map(|request| describe_print_failure(&request)),
            [
                "Lỗi in hóa đơn nhưng thanh toán đã thành công",
                "Lỗi in lại hóa đơn",
                "Lỗi in phiếu tạm tính"
            ]
        );
    }

    #[test]
    fn each_job_opens_its_own_receipt_url_with_the_token() {
        assert_eq!(
            build_receipt_url(&bill_job("job-1"), "tok"),
            "/print/bill/bill-7?token=tok&job=job-1"
        );
    }

    #[test]
    fn the_job_being_printed_does_not_wait_again() {
        assert_eq!(
            [waiting_ids(None), waiting_ids(Some("job-1"))],
            [
                vec![Id::from("job-1"), Id::from("job-2")],
                vec![Id::from("job-2")]
            ]
        );
    }

    #[test]
    fn a_failure_text_is_trimmed_and_never_empty() {
        assert_eq!(
            [
                shorten_failure("  {\"code\":\"not_found\"}  "),
                shorten_failure(" "),
                shorten_failure(&"x".repeat(400)),
            ]
            .map(|text| text.chars().count()),
            [20, PAGE_NOT_OPENED.chars().count(), MAX_FAILURE_CHARS]
        );
    }
}
