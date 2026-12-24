//! Scripted tests of `docs/test-cases/3-sales.md`: one module per feature, one test per test case,
//! joined by the test case ID.

mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use axum::http::{Method, StatusCode};
use bia_core::bill::{BillDraft, compute_bill};
use bia_core::catalog::Catalog;
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{Op, ResumeTable};
use bia_core::state::SalesState;
use bia_core::sync::{fill_path_id, paths};
use bia_core::testkit;
use bia_server::clock;
use common::club::{CASHIER_ROLE, Club, Member, WAITER_ROLE, day_before_today, local_time_on};
use serde_json::{Value, json};

const DEVICE: &str = "dev-phone";
const SESSION: &str = "sess-a";
const NOTE: &str = "Ít đá";
const SPECIAL_PRICE: i64 = 35_000;

/// The seeded club with An at the counter and two products of the seeded menu.
struct Floor {
    club: Club,
    an: Member,
    catalog: Catalog,
    table_1: String,
    drink: String,
    biscuit: String,
    next_seq: AtomicU64,
}

impl Floor {
    async fn open() -> Floor {
        let club = Club::open().await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let catalog = club.state.catalog.read().await.clone();
        let product_named = |name: &str| {
            catalog
                .products
                .iter()
                .find(|product| product.name == name)
                .map(|product| product.id.to_string())
                .unwrap()
        };
        let table_1 = catalog
            .tables
            .iter()
            .find(|table| table.name == "Bàn 1")
            .map(|table| table.id.to_string())
            .unwrap();
        Floor {
            table_1,
            drink: product_named("Nước tăng lực"),
            biscuit: product_named("Bánh quy"),
            club,
            an,
            catalog,
            next_seq: AtomicU64::new(1),
        }
    }

    async fn open_with_table_1_running_since(opened_at: UtcMs) -> Floor {
        let floor = Floor::open().await;
        let result = floor.push(floor.open_table_1(SESSION, opened_at)).await;
        assert_eq!(result["status"], "applied");
        floor
    }

    fn open_table_1(&self, session: &str, at: UtcMs) -> Op {
        testkit::open_table(&self.catalog, session, &self.table_1, at)
    }

    fn resume_table_1(&self, segment_number: u32, at: UtcMs) -> Op {
        Op::ResumeTable(ResumeTable {
            session_id: Id::from(SESSION),
            segment_id: testkit::segment_id(SESSION, segment_number),
            rate: testkit::rate_of(&self.catalog, &self.table_1),
            at,
        })
    }

    fn add_items(&self, session: &str, items: &[(&str, i32)], at: UtcMs) -> Op {
        testkit::add_items(&self.catalog, session, items, at)
    }

    /// The operation as a phone sends it, so a test can change fields of its JSON.
    fn wrap(&self, actor: &Member, op: Op) -> Value {
        let seq = self.next_seq.fetch_add(1, Ordering::SeqCst);
        serde_json::to_value(testkit::env(DEVICE, seq, &actor.id, op)).unwrap()
    }

    async fn send_as(&self, actor: &Member, env: &Value) -> Value {
        let (status, body) = self
            .club
            .send(
                Method::POST,
                paths::PUSH,
                &actor.token,
                Some(json!({
                    "device_id": DEVICE,
                    "client_now": clock::now(),
                    "ops": [env],
                })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "the push answered {body}");
        body["results"][0].clone()
    }

    async fn push(&self, op: Op) -> Value {
        self.send_as(&self.an, &self.wrap(&self.an, op)).await
    }

    async fn push_items_with_notes(
        &self,
        items: &[(&str, i32)],
        notes: &[&str],
        at: UtcMs,
    ) -> Value {
        let mut env = self.wrap(&self.an, self.add_items(SESSION, items, at));
        for (index, note) in notes.iter().enumerate() {
            env["op"]["lines"][index]["note"] = Value::from(*note);
        }
        self.send_as(&self.an, &env).await
    }

    async fn sales(&self) -> Value {
        self.club.get(paths::SNAPSHOT).await["state"].clone()
    }

    async fn sales_state(&self) -> SalesState {
        serde_json::from_value(self.sales().await).unwrap()
    }

    async fn session(&self, session: &str) -> Value {
        self.sales().await["sessions"][session].clone()
    }

    async fn lines(&self, session: &str) -> Vec<Value> {
        self.session(session).await["lines"]
            .as_array()
            .unwrap()
            .clone()
    }

    async fn status(&self) -> Value {
        self.session(SESSION).await["status"].clone()
    }

    async fn bill_draft(&self, at: UtcMs) -> BillDraft {
        let state = self.sales_state().await;
        compute_bill(&state.sessions[&Id::from(SESSION)].bill_input(&self.catalog, at))
    }

    async fn pay(&self, at: UtcMs) -> Id {
        let state = self.sales_state().await;
        let result = self
            .push(testkit::pay_cash(&state, &self.catalog, SESSION, at))
            .await;
        assert_eq!(result["status"], "applied", "the payment gave {result}");
        testkit::bill_id(SESSION, at)
    }

    async fn printed(&self, template: &str, id: &Id) -> String {
        let page = self
            .club
            .download(&fill_path_id(template, id), &self.an.token)
            .await;
        assert_eq!(page.status, StatusCode::OK);
        String::from_utf8(page.bytes).unwrap()
    }
}

/// 14:00 of yesterday: outside the cheaper hours of the morning, inside the window kept in memory.
fn two_in_the_afternoon() -> UtcMs {
    local_time_on(day_before_today(1), 14, 0)
}

fn half_an_hour_ago() -> UtcMs {
    clock::now().minus_hours(1).plus_minutes(30)
}

fn notes_of(lines: &[Value]) -> Vec<&Value> {
    lines.iter().map(|line| &line["note"]).collect()
}

mod table_cards {
    use super::*;

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_01_the_card_of_each_state() {}

    #[tokio::test]
    async fn tc_sal_02_the_amounts_of_a_card_are_those_of_the_payment_panel() {
        let opened_at = two_in_the_afternoon();
        let floor = Floor::open_with_table_1_running_since(opened_at).await;
        let items = floor.add_items(
            SESSION,
            &[(&floor.drink, 2), (&floor.biscuit, 1)],
            opened_at.plus_minutes(5),
        );
        floor.push(items).await;
        let draft = floor.bill_draft(opened_at.plus_minutes(72)).await;
        assert_eq!(
            (draft.total_game, draft.total_product, draft.total),
            (69_000, 110_000, 179_000)
        );
    }

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_03_a_table_with_two_sessions() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_04_cards_on_a_phone() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_42_the_empty_area_of_a_card_opens_the_detail_page() {}
}

mod status_filter {
    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_05_filter_the_tables_by_state() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_06_state_and_table_type_together() {}
}

mod table_buttons {
    use super::*;

    #[tokio::test]
    async fn tc_sal_07_turn_a_free_table_on_from_its_card() {
        let floor = Floor::open().await;
        let result = floor.push(floor.open_table_1(SESSION, clock::now())).await;
        let sales = floor.sales().await;
        let session = &sales["sessions"][SESSION];
        assert_eq!(result["status"], "applied");
        assert_eq!(sales["sessions"].as_object().unwrap().len(), 1);
        assert_eq!(
            [
                &session["table_id"],
                &session["status"],
                &session["opened_by"]
            ],
            [floor.table_1.as_str(), "running", floor.an.id.as_str()]
        );
    }

    #[tokio::test]
    async fn tc_sal_08_pause_and_continue() {
        let opened_at = two_in_the_afternoon();
        let floor = Floor::open_with_table_1_running_since(opened_at).await;
        floor
            .push(testkit::pause_table(SESSION, 1, opened_at.plus_minutes(30)))
            .await;
        assert_eq!(floor.status().await, "paused");
        floor
            .push(floor.resume_table_1(2, opened_at.plus_minutes(40)))
            .await;
        assert_eq!(floor.status().await, "running");
        let draft = floor.bill_draft(opened_at.plus_minutes(50)).await;
        let minutes: Vec<u32> = draft.play_lines.iter().map(|line| line.minutes).collect();
        assert_eq!(minutes, [30, 10]);
    }

    #[tokio::test]
    async fn tc_sal_09_turn_off_then_on_again() {
        let opened_at = two_in_the_afternoon();
        let floor = Floor::open_with_table_1_running_since(opened_at).await;
        floor
            .push(testkit::stop_table(SESSION, 1, opened_at.plus_minutes(30)))
            .await;
        assert_eq!(floor.status().await, "awaiting_payment");
        floor
            .push(floor.resume_table_1(2, opened_at.plus_minutes(35)))
            .await;
        let sales = floor.sales().await;
        assert_eq!(sales["sessions"].as_object().unwrap().len(), 1);
        assert_eq!(sales["sessions"][SESSION]["status"], "running");
    }

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_10_the_buttons_follow_the_state() {}

    #[test]
    #[ignore = "manual: dialog of the page"]
    fn tc_sal_11_a_table_held_for_a_booking() {}

    #[tokio::test]
    async fn tc_sal_12_staff_without_the_permission_are_refused_by_the_server() {
        let floor = Floor::open().await;
        floor.club.revoke(WAITER_ROLE, "BANHANG.MOBAN").await;
        let chi = floor.club.hire_and_sign_in("chi", "Chi", WAITER_ROLE).await;
        let env = floor.wrap(&chi, floor.open_table_1(SESSION, clock::now()));
        let result = floor.send_as(&chi, &env).await;
        assert_eq!(
            [&result["status"], &result["reason"]],
            ["rejected", "missing permission BANHANG.MOBAN"]
        );
        assert_eq!(floor.sales().await["sessions"], json!({}));
    }

    #[test]
    #[ignore = "manual: message of the page"]
    fn tc_sal_13_the_app_says_why_an_action_was_refused() {}
}

mod order_panel {
    use super::*;

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_14_open_and_leave_the_panel() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_15_the_tables_beside_the_open_panel() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_16_the_panel_on_a_laptop() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_17_the_panel_on_a_phone() {}

    #[tokio::test]
    async fn tc_sal_18_items_go_to_the_session_that_was_chosen() {
        let opened_at = half_an_hour_ago();
        let floor = Floor::open_with_table_1_running_since(opened_at).await;
        floor
            .push(floor.open_table_1("sess-b", opened_at.plus_minutes(1)))
            .await;
        floor
            .push(floor.add_items("sess-b", &[(&floor.drink, 1)], clock::now()))
            .await;
        let ordered = [
            floor.lines(SESSION).await.len(),
            floor.lines("sess-b").await.len(),
        ];
        assert_eq!(ordered, [0, 1]);
    }

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_41_the_panel_asks_for_the_session() {}
}

mod switching_tables {
    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_19_switch_beside_the_open_panel() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_20_previous_and_next_table_on_a_phone() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_21_choose_any_table_on_a_phone() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_22_each_table_keeps_its_own_picked_items() {}
}

mod product_picking {
    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_23_find_a_product() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_24_change_the_quantity_on_a_product() {}
}

mod selected_items {
    use super::*;

    #[tokio::test]
    async fn tc_sal_25_add_the_picked_items_to_the_table() {
        let floor = Floor::open_with_table_1_running_since(half_an_hour_ago()).await;
        let result = floor
            .push(floor.add_items(
                SESSION,
                &[(&floor.drink, 2), (&floor.biscuit, 1)],
                clock::now(),
            ))
            .await;
        let lines: Vec<Value> = floor
            .lines(SESSION)
            .await
            .iter()
            .map(|line| {
                json!([
                    line["name"],
                    line["qty"],
                    line["unit_price"],
                    line["added_by"]
                ])
            })
            .collect();
        assert_eq!(result["status"], "applied");
        assert_eq!(
            lines,
            [
                json!(["Nước tăng lực", 2, 40_000, floor.an.id]),
                json!(["Bánh quy", 1, 30_000, floor.an.id]),
            ]
        );
    }

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_26_the_panel_stays_open_after_adding() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_27_huy_drops_every_item_not_added_yet() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_28_xoa_tat_ca_clears_only_the_table_shown() {}

    #[tokio::test]
    async fn tc_sal_29_items_added_while_the_phone_is_offline() {
        let opened_at = half_an_hour_ago();
        let floor = Floor::open_with_table_1_running_since(opened_at).await;
        let added_at = opened_at.plus_minutes(10);
        let env = floor.wrap(
            &floor.an,
            floor.add_items(SESSION, &[(&floor.drink, 2)], added_at),
        );
        let first = floor.send_as(&floor.an, &env).await;
        let again = floor.send_as(&floor.an, &env).await;
        let lines = floor.lines(SESSION).await;
        assert_eq!(
            [&first["status"], &again["status"]],
            ["applied", "duplicate"]
        );
        assert_eq!(lines.len(), 1);
        assert_eq!(
            [&lines[0]["qty"], &lines[0]["added_at"]],
            [&json!(2), &json!(added_at)]
        );
    }

    #[tokio::test]
    async fn tc_sal_30_the_table_was_paid_on_another_device_meanwhile() {
        let opened_at = half_an_hour_ago();
        let floor = Floor::open_with_table_1_running_since(opened_at).await;
        floor.pay(opened_at.plus_minutes(20)).await;
        assert_eq!(floor.status().await, "paid");
        let result = floor
            .push(floor.add_items(SESSION, &[(&floor.drink, 1)], clock::now()))
            .await;
        assert_eq!(
            [&result["status"], &result["reason"]],
            ["flagged", "line_after_payment"]
        );
        assert_eq!(floor.status().await, "awaiting_payment");
        assert_eq!(floor.lines(SESSION).await[0]["billed_in"], Value::Null);
    }
}

mod free_table {
    use super::*;

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_31_turn_the_table_on_inside_the_panel() {}

    #[tokio::test]
    async fn tc_sal_32_no_items_without_a_session() {
        let floor = Floor::open().await;
        let result = floor
            .push(floor.add_items(SESSION, &[(&floor.drink, 1)], clock::now()))
            .await;
        assert_eq!(
            [&result["status"], &result["reason"]],
            ["rejected", "unknown session"]
        );
        assert_eq!(floor.sales().await["sessions"], json!({}));
    }
}

mod kitchen_note {
    use super::*;

    #[tokio::test]
    async fn tc_sal_33_a_note_goes_with_its_item() {
        let floor = Floor::open_with_table_1_running_since(half_an_hour_ago()).await;
        let result = floor
            .push_items_with_notes(
                &[(&floor.drink, 2), (&floor.biscuit, 1)],
                &["  Ít đá  ", ""],
                clock::now(),
            )
            .await;
        assert_eq!(result["status"], "applied");
        assert_eq!(notes_of(&floor.lines(SESSION).await), [NOTE, ""]);
    }

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_34_notes_on_the_detail_page() {}

    #[tokio::test]
    async fn tc_sal_35_the_longest_note() {
        let opened_at = half_an_hour_ago();
        let floor = Floor::open_with_table_1_running_since(opened_at).await;
        let longest = "ớ".repeat(100);
        let too_long = "ớ".repeat(101);
        let kept = floor
            .push_items_with_notes(&[(&floor.drink, 1)], &[&longest], opened_at.plus_minutes(5))
            .await;
        let refused = floor
            .push_items_with_notes(
                &[(&floor.biscuit, 1)],
                &[&too_long],
                opened_at.plus_minutes(6),
            )
            .await;
        assert_eq!(
            [&kept["status"], &refused["status"]],
            ["applied", "rejected"]
        );
        assert_eq!(notes_of(&floor.lines(SESSION).await), [&longest]);
    }

    #[tokio::test]
    async fn tc_sal_36_a_phone_that_still_runs_the_version_without_notes() {
        let floor = Floor::open_with_table_1_running_since(half_an_hour_ago()).await;
        let mut env = floor.wrap(
            &floor.an,
            floor.add_items(SESSION, &[(&floor.drink, 1)], clock::now()),
        );
        env["op"]["lines"][0]
            .as_object_mut()
            .unwrap()
            .remove("note");
        let result = floor.send_as(&floor.an, &env).await;
        assert_eq!(result["status"], "applied");
        assert_eq!(notes_of(&floor.lines(SESSION).await), [""]);
    }

    #[tokio::test]
    async fn tc_sal_37_notes_are_not_printed() {
        let opened_at = half_an_hour_ago();
        let floor = Floor::open_with_table_1_running_since(opened_at).await;
        floor
            .push_items_with_notes(&[(&floor.drink, 2)], &[NOTE], opened_at.plus_minutes(5))
            .await;
        assert_eq!(notes_of(&floor.lines(SESSION).await), [NOTE]);
        let temporary = floor
            .printed(paths::PRINT_SESSION, &Id::from(SESSION))
            .await;
        let bill_id = floor.pay(opened_at.plus_minutes(20)).await;
        let bill = floor.printed(paths::PRINT_BILL, &bill_id).await;
        for page in [temporary, bill] {
            assert!(page.contains("Nước tăng lực"));
            assert!(!page.contains(NOTE));
        }
    }
}

mod special_price {
    use super::*;

    #[tokio::test]
    async fn tc_sal_38_order_at_the_special_price() {
        let opened_at = half_an_hour_ago();
        let floor = Floor::open_with_table_1_running_since(opened_at).await;
        let drink = floor
            .catalog
            .products
            .iter()
            .find(|product| product.id.as_str() == floor.drink)
            .unwrap();
        let mut form = serde_json::to_value(drink.to_form()).unwrap();
        form["special_price"] = Value::from(SPECIAL_PRICE);
        let (status, body) = floor
            .club
            .as_director(
                Method::PUT,
                &fill_path_id(paths::ADMIN_PRODUCT, &drink.id),
                Some(form),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "the price change answered {body}");
        let catalog = floor.club.get(paths::CATALOG).await;
        let shown = catalog["products"]
            .as_array()
            .unwrap()
            .iter()
            .find(|product| product["id"] == floor.drink.as_str())
            .unwrap();
        assert_eq!(shown["special_price"], SPECIAL_PRICE);

        let mut env = floor.wrap(
            &floor.an,
            floor.add_items(SESSION, &[(&floor.drink, 2)], opened_at.plus_minutes(5)),
        );
        env["op"]["lines"][0]["unit_price"] = shown["special_price"].clone();
        floor.send_as(&floor.an, &env).await;
        assert_eq!(floor.lines(SESSION).await[0]["unit_price"], SPECIAL_PRICE);
        let bill_id = floor.pay(opened_at.plus_minutes(20)).await;
        let detail = floor.club.get(&fill_path_id(paths::BILL, &bill_id)).await;
        assert_eq!(detail["bill"]["draft"]["total_product"], 2 * SPECIAL_PRICE);
    }

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_39_switch_between_the_two_prices() {}

    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_sal_40_the_panel_opens_at_the_common_price() {}
}
