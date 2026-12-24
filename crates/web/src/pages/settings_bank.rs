use bia_core::money::format_vnd;
use bia_core::perm;
use bia_core::print::{
    BANKS, BankAccount, BankAccountForm, BankSettings, ReceiptQr, describe_bank_ranges,
    find_bank_by_bin,
};
use bia_core::sync::{fill_path_id, paths};
use leptos::ev::{Event, SubmitEvent};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::use_api;
use crate::components::admin_form::{
    DeleteRequest, EditorFooter, EditorState, EntityPaths, RowActions, SaveRequest,
    delete_entity_then, parse_optional_vnd, save_entity_then,
};
use crate::components::load_state::{
    COUNTER_PC_OFF_TEXT, OnlineOnly, describe_counter_error, recheck_connection_when_lost,
    render_online_state,
};
use crate::ui::{ConfirmDialog, Field, RequirePerm, Sheet, ToastKind, use_toast};

const BANK_ACCOUNT_PATHS: EntityPaths = EntityPaths {
    collection: paths::BANK_ACCOUNTS,
    item: paths::BANK_ACCOUNT,
};
const NO_BANK_KEY: &str = "";
const OTHER_BANK_KEY: &str = "other";
const NO_BANK_CHOSEN: &str = "Vui lòng chọn ngân hàng";
const NO_ACCOUNTS_TEXT: &str = "Chưa có tài khoản, hóa đơn sẽ không có mã QR";
const LIMIT_LABEL: &str = "Mức tiền";
const LIMIT_HINT: &str = "Để trống: mọi số tiền lớn hơn các mức khác";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BankForm {
    bank_key: String,
    other_bin: String,
    other_name: String,
    account_no: String,
    account_name: String,
    max_amount: String,
}

fn bank_account_to_form(account: Option<BankAccount>) -> BankForm {
    let Some(account) = account else {
        return BankForm::default();
    };
    let (bank_key, other_bin, other_name) = match find_bank_by_bin(&account.bank_bin) {
        Some(bank) => (bank.bin.to_owned(), String::new(), String::new()),
        None => (
            OTHER_BANK_KEY.to_owned(),
            account.bank_bin,
            account.bank_name,
        ),
    };
    BankForm {
        bank_key,
        other_bin,
        other_name,
        account_no: account.account_no,
        account_name: account.account_name,
        max_amount: account.max_amount.map(format_vnd).unwrap_or_default(),
    }
}

fn form_to_bank_account(form: BankForm) -> Result<BankAccountForm, String> {
    let (bank_bin, bank_name) = if form.bank_key == OTHER_BANK_KEY {
        (form.other_bin, form.other_name)
    } else {
        let bank = find_bank_by_bin(&form.bank_key).ok_or(NO_BANK_CHOSEN)?;
        (bank.bin.to_owned(), bank.short_name.to_owned())
    };
    Ok(BankAccountForm {
        bank_bin,
        bank_name,
        account_no: form.account_no,
        account_name: form.account_name,
        max_amount: parse_optional_vnd(LIMIT_LABEL, &form.max_amount)?,
    })
}

fn name_account(account: &BankAccount) -> String {
    format!("{} {}", account.bank_name, account.account_no)
}

fn describe_delete_question(account: &BankAccount) -> String {
    format!("Xóa tài khoản {}?", name_account(account))
}

#[component]
pub fn BankSettingsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::CAIDAT_THONGTIN>
            <section class="settings-page">
                <header class="page-header">
                    <h1>"Tài khoản ngân hàng"</h1>
                </header>
                <p class="settings-hint">
                    "Hóa đơn chuyển khoản in mã QR của tài khoản đúng mức tiền, để khách quét chuyển đúng số tiền."
                </p>
                <OnlineOnly text=COUNTER_PC_OFF_TEXT>
                    <BankAccountDirectory />
                </OnlineOnly>
            </section>
        </RequirePerm>
    }
}

#[component]
fn BankAccountDirectory() -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let settings =
        LocalResource::new(
            move || async move { api.get::<BankSettings>(paths::BANK_SETTINGS).await },
        );
    recheck_connection_when_lost(settings);
    let reload = Callback::new(move |()| settings.refetch());
    let editing = RwSignal::new(None::<BankAccount>);
    let is_editor_open = RwSignal::new(false);
    let deleting = RwSignal::new(None::<BankAccount>);
    let is_delete_open = RwSignal::new(false);
    let editor_title = Signal::derive(move || {
        String::from(if editing.with(Option::is_some) {
            "Sửa tài khoản"
        } else {
            "Thêm tài khoản"
        })
    });
    let open_editor = move |account: Option<BankAccount>| {
        editing.set(account);
        is_editor_open.set(true);
    };
    let open_edit = Callback::new(move |account: BankAccount| open_editor(Some(account)));
    let open_delete = Callback::new(move |account: BankAccount| {
        deleting.set(Some(account));
        is_delete_open.set(true);
    });
    let delete_message = Signal::derive(move || {
        deleting.with(|account| {
            account
                .as_ref()
                .map(describe_delete_question)
                .unwrap_or_default()
        })
    });
    let confirm_delete = Callback::new(move |()| {
        let Some(account) = deleting.get_untracked() else {
            return;
        };
        delete_entity_then(
            DeleteRequest {
                api,
                toast,
                path: fill_path_id(paths::BANK_ACCOUNT, &account.id),
                done_message: format!("Đã xóa tài khoản {}", name_account(&account)),
            },
            move || {
                reload.try_run(());
            },
        );
    });
    view! {
        <div class="section-toolbar">
            <button
                type="button"
                class="button button-primary"
                on:click=move |_| open_editor(None)
            >
                "Thêm tài khoản"
            </button>
        </div>
        {move || {
            render_online_state(
                COUNTER_PC_OFF_TEXT,
                settings.get(),
                "Không tải được tài khoản ngân hàng",
                |settings| {
                    view! {
                        <BankAccountCards accounts=settings.accounts open_edit open_delete />
                        <ReceiptQrToggle enabled=settings.qr_on_receipt />
                    }
                        .into_any()
                },
            )
        }}
        <Sheet open=is_editor_open title=editor_title>
            <Show when=move || is_editor_open.get()>
                <BankAccountEditor open=is_editor_open editing on_saved=reload />
            </Show>
        </Sheet>
        <ConfirmDialog open=is_delete_open message=delete_message on_confirm=confirm_delete />
    }
}

#[component]
fn BankAccountCards(
    accounts: Vec<BankAccount>,
    open_edit: Callback<BankAccount>,
    open_delete: Callback<BankAccount>,
) -> impl IntoView {
    if accounts.is_empty() {
        return view! { <p class="empty-state">{NO_ACCOUNTS_TEXT}</p> }.into_any();
    }
    let ranges = describe_bank_ranges(&accounts);
    let cards = accounts
        .into_iter()
        .zip(ranges)
        .map(|(account, range)| view! { <BankAccountCard account range open_edit open_delete /> })
        .collect_view();
    view! { <ul class="entity-list">{cards}</ul> }.into_any()
}

#[component]
fn BankAccountCard(
    account: BankAccount,
    range: String,
    open_edit: Callback<BankAccount>,
    open_delete: Callback<BankAccount>,
) -> impl IntoView {
    let edit_target = account.clone();
    let delete_target = account.clone();
    view! {
        <li class="card entity-card">
            <div class="entity-main">
                <span class="entity-name">{account.bank_name}</span>
                <span class="entity-meta">
                    {format!("{} · {}", account.account_no, account.account_name)}
                </span>
                <span class="entity-meta">{range}</span>
            </div>
            <RowActions
                on_edit=Callback::new(move |()| open_edit.run(edit_target.clone()))
                on_delete=Callback::new(move |()| open_delete.run(delete_target.clone()))
            />
        </li>
    }
}

#[component]
fn ReceiptQrToggle(enabled: bool) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let is_enabled = RwSignal::new(enabled);
    let is_saving = RwSignal::new(false);
    let change = move |event: Event| {
        let wanted = event_target_checked(&event);
        is_enabled.set(wanted);
        is_saving.set(true);
        spawn_local(async move {
            let choice = ReceiptQr {
                qr_on_receipt: wanted,
            };
            match api.put::<_, ReceiptQr>(paths::BANK_SETTINGS, &choice).await {
                Ok(_) => toast.show(
                    String::from(if wanted {
                        "Đã bật in QR trên mọi hóa đơn"
                    } else {
                        "Đã tắt in QR trên mọi hóa đơn"
                    }),
                    ToastKind::Success,
                ),
                Err(error) => {
                    is_enabled.set(!wanted);
                    toast.show(describe_counter_error(&error), ToastKind::Error);
                }
            }
            is_saving.set(false);
        });
    };
    view! {
        <label class="checkbox-field">
            <input
                type="checkbox"
                name="qr_on_receipt"
                prop:checked=move || is_enabled.get()
                disabled=move || is_saving.get()
                on:change=change
            />
            <span>"In QR trên mọi hóa đơn (cả tiền mặt và phiếu tạm tính)"</span>
        </label>
    }
}

#[component]
fn BankAccountEditor(
    open: RwSignal<bool>,
    #[prop(into)] editing: Signal<Option<BankAccount>>,
    on_saved: Callback<()>,
) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let editor = EditorState::new(open);
    let form = bank_account_to_form(editing.get_untracked());
    let bank_key = RwSignal::new(form.bank_key);
    let other_bin = RwSignal::new(form.other_bin);
    let other_name = RwSignal::new(form.other_name);
    let account_no = RwSignal::new(form.account_no);
    let account_name = RwSignal::new(form.account_name);
    let max_amount = RwSignal::new(form.max_amount);
    let is_other_bank = move || bank_key.with(|key| key == OTHER_BANK_KEY);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let form = match form_to_bank_account(BankForm {
            bank_key: bank_key.get_untracked(),
            other_bin: other_bin.get_untracked(),
            other_name: other_name.get_untracked(),
            account_no: account_no.get_untracked(),
            account_name: account_name.get_untracked(),
            max_amount: max_amount.get_untracked(),
        }) {
            Ok(form) => form,
            Err(problem) => return editor.reject(problem),
        };
        save_entity_then(
            editor,
            SaveRequest {
                api,
                toast,
                paths: BANK_ACCOUNT_PATHS,
                editing_id: editing.get_untracked().map(|account| account.id),
                saved_message: format!("Đã lưu tài khoản {}", form.bank_name.trim()),
                form,
            },
            move || {
                on_saved.try_run(());
            },
        );
    };
    let bank_options = BANKS
        .iter()
        .map(|bank| {
            view! {
                <option value=bank.bin selected=move || bank_key.with(|key| key == bank.bin)>
                    {format!("{} — {}", bank.short_name, bank.name)}
                </option>
            }
        })
        .collect_view();
    view! {
        <form novalidate on:submit=submit>
            <Field label="Ngân hàng">
                <select name="bank" on:change=move |event| bank_key.set(event_target_value(&event))>
                    <option value=NO_BANK_KEY selected=move || bank_key.with(|key| key == NO_BANK_KEY)>
                        "Chọn ngân hàng"
                    </option>
                    {bank_options}
                    <option value=OTHER_BANK_KEY selected=is_other_bank>
                        "Ngân hàng khác (nhập mã BIN)"
                    </option>
                </select>
            </Field>
            <Show when=is_other_bank>
                <Field label="Mã BIN ngân hàng (6 số)">
                    <input type="text" name="bank_bin" inputmode="numeric" maxlength="6" bind:value=other_bin />
                </Field>
                <Field label="Tên ngân hàng">
                    <input type="text" name="bank_name" bind:value=other_name />
                </Field>
            </Show>
            <Field label="Số tài khoản">
                <input type="text" name="account_no" inputmode="numeric" required bind:value=account_no />
            </Field>
            <Field label="Chủ tài khoản">
                <input type="text" name="account_name" required bind:value=account_name />
            </Field>
            <Field label="Dùng cho hóa đơn đến (đ)">
                <input type="text" name="max_amount" inputmode="numeric" bind:value=max_amount />
            </Field>
            <p class="settings-hint">{LIMIT_HINT}</p>
            <EditorFooter editor submit_label="Lưu tài khoản" />
        </form>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::ids::Id;
    use bia_core::money::Vnd;

    use super::*;

    fn account_form(bank_bin: &str, bank_name: &str, max_amount: Option<Vnd>) -> BankAccountForm {
        BankAccountForm {
            bank_bin: bank_bin.to_owned(),
            bank_name: bank_name.to_owned(),
            account_no: String::from("0011001234567"),
            account_name: String::from("NGUYEN VAN A"),
            max_amount,
        }
    }

    fn opened_form(form: BankAccountForm) -> BankForm {
        bank_account_to_form(Some(form.into_account(Id::from("bank-1"))))
    }

    #[test]
    fn a_listed_bank_is_picked_from_the_list() {
        let account = account_form("970422", "MB", None);
        let form = opened_form(account.clone());
        assert_eq!(
            (form.bank_key.as_str(), form.other_bin.as_str()),
            ("970422", "")
        );
        assert_eq!(form_to_bank_account(form), Ok(account));
    }

    #[test]
    fn an_unlisted_bank_keeps_its_typed_bin_and_name() {
        let account = account_form("970448", "OCB", None);
        let form = opened_form(account.clone());
        assert_eq!(
            (
                form.bank_key.as_str(),
                form.other_bin.as_str(),
                form.other_name.as_str()
            ),
            (OTHER_BANK_KEY, "970448", "OCB")
        );
        assert_eq!(form_to_bank_account(form), Ok(account));
    }

    #[test]
    fn a_new_account_starts_with_no_bank_chosen() {
        let form = bank_account_to_form(None);
        assert_eq!(form, BankForm::default());
        assert_eq!(
            form_to_bank_account(form),
            Err(String::from(NO_BANK_CHOSEN))
        );
    }

    #[test]
    fn a_listed_bank_is_saved_under_its_short_name() {
        let form = BankForm {
            other_name: String::from("ignored"),
            ..opened_form(account_form("970436", "Vietcombank", None))
        };
        assert_eq!(
            form_to_bank_account(form).map(|saved| saved.bank_name),
            Ok(String::from("Vietcombank"))
        );
    }

    #[test]
    fn the_limit_opens_grouped_and_saves_as_the_same_amount() {
        let account = account_form("970436", "Vietcombank", Some(1_000_000));
        let form = opened_form(account.clone());
        assert_eq!(form.max_amount, "1.000.000");
        assert_eq!(form_to_bank_account(form), Ok(account));
    }

    #[test]
    fn an_empty_limit_takes_every_amount_and_an_unreadable_one_is_refused() {
        let limit_of = |max_amount: &str| {
            form_to_bank_account(BankForm {
                max_amount: max_amount.to_owned(),
                ..opened_form(account_form("970436", "Vietcombank", Some(200_000)))
            })
            .map(|saved| saved.max_amount)
        };
        assert_eq!(
            ["", "200000", "hai trăm"].map(limit_of),
            [
                Ok(None),
                Ok(Some(200_000)),
                Err(String::from("Mức tiền không hợp lệ")),
            ]
        );
    }

    #[test]
    fn the_delete_question_names_the_bank_and_the_number() {
        let account = account_form("970436", "Vietcombank", None).into_account(Id::from("bank-1"));
        assert_eq!(
            describe_delete_question(&account),
            "Xóa tài khoản Vietcombank 0011001234567?"
        );
    }
}
