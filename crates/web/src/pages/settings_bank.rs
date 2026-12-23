use bia_core::perm;
use bia_core::print::{BANKS, BankAccount, find_bank_by_bin};
use bia_core::sync::paths;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::use_api;
use crate::shell::{Banner, BannerKind};
use crate::ui::{Field, RequirePerm, ToastKind, use_toast};

const NO_BANK_KEY: &str = "";
const OTHER_BANK_KEY: &str = "other";
const NO_BANK_CHOSEN: &str = "Vui lòng chọn ngân hàng";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BankForm {
    bank_key: String,
    other_bin: String,
    other_name: String,
    account_no: String,
    account_name: String,
    qr_on_receipt: bool,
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
        qr_on_receipt: account.qr_on_receipt,
    }
}

fn form_to_bank_account(form: BankForm) -> Result<BankAccount, &'static str> {
    let (bank_bin, bank_name) = if form.bank_key == OTHER_BANK_KEY {
        (form.other_bin, form.other_name)
    } else {
        let bank = find_bank_by_bin(&form.bank_key).ok_or(NO_BANK_CHOSEN)?;
        (bank.bin.to_owned(), bank.short_name.to_owned())
    };
    Ok(BankAccount {
        bank_bin,
        bank_name,
        account_no: form.account_no,
        account_name: form.account_name,
        qr_on_receipt: form.qr_on_receipt,
    })
}

#[component]
pub fn BankSettingsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::CAIDAT_THONGTIN>
            <BankSettings />
        </RequirePerm>
    }
}

#[component]
fn BankSettings() -> impl IntoView {
    let api = use_api();
    let account = LocalResource::new(move || async move {
        api.get::<Option<BankAccount>>(paths::BANK_SETTINGS).await
    });
    view! {
        <section class="settings-page">
            <header class="page-header">
                <h1>"Tài khoản ngân hàng"</h1>
            </header>
            <p class="settings-hint">
                "Hóa đơn chuyển khoản in mã QR theo tài khoản này để khách quét chuyển đúng số tiền."
            </p>
            {move || match account.get() {
                None => view! { <p class="empty-state">"Đang tải…"</p> }.into_any(),
                Some(Err(error)) => {
                    let message = Some((
                        format!("Không tải được tài khoản ngân hàng: {error}"),
                        BannerKind::Error,
                    ));
                    view! { <Banner message=Signal::stored(message) /> }.into_any()
                }
                Some(Ok(account)) => {
                    view! { <BankAccountForm form=bank_account_to_form(account) /> }.into_any()
                }
            }}
        </section>
    }
}

#[component]
fn BankAccountForm(form: BankForm) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let bank_key = RwSignal::new(form.bank_key);
    let other_bin = RwSignal::new(form.other_bin);
    let other_name = RwSignal::new(form.other_name);
    let account_no = RwSignal::new(form.account_no);
    let account_name = RwSignal::new(form.account_name);
    let qr_on_receipt = RwSignal::new(form.qr_on_receipt);
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    let is_other_bank = move || bank_key.with(|key| key == OTHER_BANK_KEY);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let form = BankForm {
            bank_key: bank_key.get_untracked(),
            other_bin: other_bin.get_untracked(),
            other_name: other_name.get_untracked(),
            account_no: account_no.get_untracked(),
            account_name: account_name.get_untracked(),
            qr_on_receipt: qr_on_receipt.get_untracked(),
        };
        let account = match form_to_bank_account(form) {
            Ok(account) => account,
            Err(problem) => {
                error_message.set(Some(problem.to_owned()));
                return;
            }
        };
        is_saving.set(true);
        error_message.set(None);
        spawn_local(async move {
            match api
                .put::<_, BankAccount>(paths::BANK_SETTINGS, &account)
                .await
            {
                Ok(saved) => {
                    account_no.set(saved.account_no);
                    account_name.set(saved.account_name);
                    toast.show(
                        String::from("Đã lưu tài khoản ngân hàng"),
                        ToastKind::Success,
                    );
                }
                Err(error) => error_message.set(Some(error.to_string())),
            }
            is_saving.set(false);
        });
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
        <form class="card settings-form" novalidate on:submit=submit>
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
            <label class="checkbox-field">
                <input type="checkbox" name="qr_on_receipt" bind:checked=qr_on_receipt />
                <span>"In QR trên mọi hóa đơn (cả tiền mặt và phiếu tạm tính)"</span>
            </label>
            {move || {
                error_message
                    .get()
                    .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
            }}
            <button type="submit" class="button button-primary" disabled=move || is_saving.get()>
                "Lưu"
            </button>
        </form>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(bank_bin: &str, bank_name: &str) -> BankAccount {
        BankAccount {
            bank_bin: bank_bin.to_owned(),
            bank_name: bank_name.to_owned(),
            account_no: String::from("0011001234567"),
            account_name: String::from("NGUYEN VAN A"),
            qr_on_receipt: true,
        }
    }

    fn round_trip(bank_bin: &str, bank_name: &str) -> Result<BankAccount, &'static str> {
        form_to_bank_account(bank_account_to_form(Some(account(bank_bin, bank_name))))
    }

    #[test]
    fn a_listed_bank_is_picked_from_the_list() {
        let form = bank_account_to_form(Some(account("970422", "MB")));
        assert_eq!(
            (form.bank_key.as_str(), form.other_bin.as_str()),
            ("970422", "")
        );
        assert_eq!(round_trip("970422", "MB"), Ok(account("970422", "MB")));
    }

    #[test]
    fn an_unlisted_bank_keeps_its_typed_bin_and_name() {
        let form = bank_account_to_form(Some(account("970448", "OCB")));
        assert_eq!(
            (
                form.bank_key.as_str(),
                form.other_bin.as_str(),
                form.other_name.as_str()
            ),
            (OTHER_BANK_KEY, "970448", "OCB")
        );
        assert_eq!(round_trip("970448", "OCB"), Ok(account("970448", "OCB")));
    }

    #[test]
    fn a_club_without_an_account_starts_with_no_bank_chosen() {
        let form = bank_account_to_form(None);
        assert_eq!(form, BankForm::default());
        assert_eq!(form_to_bank_account(form), Err(NO_BANK_CHOSEN));
    }

    #[test]
    fn a_listed_bank_is_saved_under_its_short_name() {
        let form = BankForm {
            bank_key: String::from("970436"),
            other_name: String::from("ignored"),
            ..bank_account_to_form(Some(account("970436", "Vietcombank")))
        };
        assert_eq!(
            form_to_bank_account(form).map(|saved| saved.bank_name),
            Ok(String::from("Vietcombank"))
        );
    }
}
