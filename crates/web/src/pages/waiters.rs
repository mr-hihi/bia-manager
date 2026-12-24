use bia_core::attendance::{AttendanceRow, Waiter, WaiterPassword};
use bia_core::clock::LocalClock;
use bia_core::ids::UtcMs;
use bia_core::perm;
use bia_core::sync::{fill_path_id, paths};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use super::clock::{
    NOT_WORKING_TEXT, describe_clock_in, describe_clock_out, describe_working_since,
};
use crate::api::use_api;
use crate::components::load_state::{
    COUNTER_PC_OFF_TEXT, OnlineOnly, describe_counter_error, recheck_connection_when_lost,
    render_online_state,
};
use crate::sync::{use_sync, use_ticking_now};
use crate::ui::{Field, PasswordInput, RequirePerm, Sheet, ToastKind, use_toast};

const NO_WAITERS_TEXT: &str = "Chưa có tài khoản nào có vai trò Phục vụ và quyền Chấm công";
const PASSWORD_MISSING: &str = "Vui lòng nhập mật khẩu";

struct WaiterAction {
    path: &'static str,
    label: &'static str,
    describe: fn(&AttendanceRow, &LocalClock) -> String,
}

fn pick_waiter_action(waiter: &Waiter) -> WaiterAction {
    if waiter.working_since.is_some() {
        WaiterAction {
            path: paths::WAITER_CLOCK_OUT,
            label: "Ra về",
            describe: describe_clock_out,
        }
    } else {
        WaiterAction {
            path: paths::WAITER_CLOCK_IN,
            label: "Vào ca",
            describe: describe_clock_in,
        }
    }
}

fn describe_waiter_state(working_since: Option<UtcMs>, now: UtcMs, clock: &LocalClock) -> String {
    working_since.map_or_else(
        || NOT_WORKING_TEXT.to_owned(),
        |since| describe_working_since(since, now, clock),
    )
}

#[component]
pub fn WaitersPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::BANHANG_CHOTCA>
            <section class="waiters-page">
                <header class="page-header">
                    <h1>"Phục vụ"</h1>
                </header>
                <OnlineOnly text=COUNTER_PC_OFF_TEXT>
                    <WaiterBoard />
                </OnlineOnly>
            </section>
        </RequirePerm>
    }
}

#[component]
fn WaiterBoard() -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let now = use_ticking_now();
    let waiters =
        LocalResource::new(move || async move { api.get::<Vec<Waiter>>(paths::WAITERS).await });
    recheck_connection_when_lost(waiters);
    let reload = Callback::new(move |()| waiters.refetch());
    let picked = RwSignal::new(None::<Waiter>);
    let is_form_open = RwSignal::new(false);
    let pick = Callback::new(move |waiter: Waiter| {
        picked.set(Some(waiter));
        is_form_open.set(true);
    });
    let form_title = Signal::derive(move || {
        picked.with(|picked| {
            picked
                .as_ref()
                .map(|waiter| waiter.name.clone())
                .unwrap_or_default()
        })
    });
    let read_clock = move || sync.catalog.with_untracked(|catalog| catalog.clock());
    view! {
        {move || {
            render_online_state(
                COUNTER_PC_OFF_TEXT,
                waiters.get(),
                "Không tải được danh sách phục vụ",
                |waiters| {
                    let clock = read_clock();
                    view! { <WaiterCards waiters clock now pick /> }.into_any()
                },
            )
        }}
        <Sheet open=is_form_open title=form_title>
            {move || {
                picked
                    .get()
                    .filter(|_| is_form_open.get())
                    .map(|waiter| {
                        let clock = read_clock();
                        view! { <WaiterClockForm waiter clock open=is_form_open reload /> }
                    })
            }}
        </Sheet>
    }
}

#[component]
fn WaiterCards(
    waiters: Vec<Waiter>,
    clock: LocalClock,
    now: ReadSignal<UtcMs>,
    pick: Callback<Waiter>,
) -> impl IntoView {
    if waiters.is_empty() {
        return view! { <p class="empty-state">{NO_WAITERS_TEXT}</p> }.into_any();
    }
    let cards = waiters
        .into_iter()
        .map(|waiter| view! { <WaiterCard waiter clock now pick /> })
        .collect_view();
    view! { <ul class="entity-list">{cards}</ul> }.into_any()
}

#[component]
fn WaiterCard(
    waiter: Waiter,
    clock: LocalClock,
    now: ReadSignal<UtcMs>,
    pick: Callback<Waiter>,
) -> impl IntoView {
    let name = waiter.name.clone();
    let working_since = waiter.working_since;
    view! {
        <li>
            <button
                type="button"
                class="card entity-card waiter-card"
                on:click=move |_| pick.run(waiter.clone())
            >
                <span class="entity-name">{name}</span>
                <span class="entity-meta">
                    {move || describe_waiter_state(working_since, now.get(), &clock)}
                </span>
            </button>
        </li>
    }
}

#[component]
fn WaiterClockForm(
    waiter: Waiter,
    clock: LocalClock,
    open: RwSignal<bool>,
    reload: Callback<()>,
) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let password = RwSignal::new(String::new());
    let error_message = RwSignal::new(None::<String>);
    let is_sending = RwSignal::new(false);
    let WaiterAction {
        path,
        label,
        describe,
    } = pick_waiter_action(&waiter);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let request = WaiterPassword {
            password: password.get_untracked(),
        };
        if request.password.is_empty() {
            error_message.set(Some(PASSWORD_MISSING.to_owned()));
            return;
        }
        let path = fill_path_id(path, &waiter.id);
        let name = waiter.name.clone();
        password.set(String::new());
        error_message.set(None);
        is_sending.set(true);
        spawn_local(async move {
            match api.post::<_, AttendanceRow>(&path, &request).await {
                Ok(row) => {
                    toast.show(
                        format!("{name} · {}", describe(&row, &clock)),
                        ToastKind::Success,
                    );
                    open.set(false);
                }
                Err(error) => error_message.set(Some(describe_counter_error(&error))),
            }
            is_sending.set(false);
            // A refusal means the list is out of date as well: another device clocked first. The
            // page may be gone by now, and `run` panics on a disposed callback.
            reload.try_run(());
        });
    };
    view! {
        <form novalidate on:submit=submit>
            <Field label="Mật khẩu">
                <PasswordInput value=password name="waiter_password" />
            </Field>
            {move || {
                error_message
                    .get()
                    .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
            }}
            <button
                type="submit"
                class="button button-primary button-block"
                disabled=move || is_sending.get()
            >
                {label}
            </button>
        </form>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ids::Id;
    use bia_core::testkit::local_time;

    use super::super::clock::tests::row;
    use super::*;

    fn waiter(working_since: Option<UtcMs>) -> Waiter {
        Waiter {
            id: Id::from("staff-1"),
            name: String::from("Chi"),
            working_since,
        }
    }

    #[test]
    fn a_waiter_who_is_not_working_may_only_clock_in_and_one_who_is_may_only_leave() {
        let clock = LocalClock::default();
        let came_at = local_time(20, 0);
        let offers = [
            (None, row(None, None)),
            (Some(came_at), row(Some(local_time(23, 0)), None)),
        ]
        .map(|(working_since, answer)| {
            let action = pick_waiter_action(&waiter(working_since));
            (
                action.path,
                action.label,
                (action.describe)(&answer, &clock),
            )
        });
        assert_eq!(
            offers,
            [
                (
                    paths::WAITER_CLOCK_IN,
                    "Vào ca",
                    String::from("Đã chấm giờ vào · 20:00")
                ),
                (
                    paths::WAITER_CLOCK_OUT,
                    "Ra về",
                    String::from("Đã chấm giờ về · 3 giờ")
                ),
            ]
        );
    }

    #[test]
    fn a_card_says_since_when_the_waiter_works_or_that_they_do_not() {
        let clock = LocalClock::default();
        assert_eq!(
            [None, Some(local_time(20, 0))].map(|since| describe_waiter_state(
                since,
                local_time(23, 0),
                &clock
            )),
            ["Chưa vào ca", "Đang làm từ 20:00"]
        );
    }
}
