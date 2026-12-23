use serde::{Deserialize, Serialize};

use crate::catalog::Catalog;
use crate::ids::{Id, UtcMs};
use crate::ops::{Op, OpEnvelope};
use crate::state::{OpError, SalesState};
use crate::sync::{LoggedOp, OpResult, OpStatus};

pub const MAX_KEPT_REJECTED: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outbox {
    pub device_id: Id,
    pub next_seq: u64,
    pub pending: Vec<OpEnvelope>,
    pub sent: Vec<SentOp>,
    #[serde(default)]
    pub rejected: Vec<RejectedOp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentOp {
    pub seq: i64,
    pub env: OpEnvelope,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RejectedOp {
    pub env: OpEnvelope,
    pub reason: Option<String>,
}

impl Outbox {
    pub fn new(device_id: Id) -> Outbox {
        Outbox {
            device_id,
            next_seq: 1,
            pending: Vec::new(),
            sent: Vec::new(),
            rejected: Vec::new(),
        }
    }

    pub fn enqueue(&mut self, actor: &Id, op: Op, now: UtcMs) -> OpEnvelope {
        let device_seq = self.next_seq;
        self.next_seq += 1;
        let mut op = op;
        op.stamp_provisional_code(&self.device_id, device_seq);
        let env = OpEnvelope {
            op_id: Id::new_v7(),
            device_id: self.device_id.clone(),
            device_seq,
            actor_id: actor.clone(),
            client_ts: now,
            op,
        };
        self.pending.push(env.clone());
        env
    }

    pub fn batch(&self, max: usize) -> Vec<OpEnvelope> {
        self.pending.iter().take(max).cloned().collect()
    }

    pub fn ack(&mut self, results: &[OpResult]) -> Vec<OpResult> {
        let mut rejected = Vec::new();
        for result in results {
            let pending_env = self.take_pending(&result.op_id);
            if result.status == OpStatus::Rejected {
                if let Some(env) = pending_env.or_else(|| self.take_sent(&result.op_id)) {
                    self.keep_rejected(env, result.reason.clone());
                    rejected.push(result.clone());
                }
            } else if let (Some(env), Some(seq)) = (pending_env, result.seq) {
                self.sent.push(SentOp { seq, env });
            }
        }
        rejected
    }

    pub fn drop_sent_up_to(&mut self, seq: i64) {
        self.sent.retain(|sent| sent.seq > seq);
    }

    pub fn requeue_sent(&mut self) {
        let sent = std::mem::take(&mut self.sent);
        self.pending.extend(sent.into_iter().map(|sent| sent.env));
        self.pending.sort_by_key(|env| env.device_seq);
    }

    pub fn oldest_pending_at(&self) -> Option<UtcMs> {
        self.pending.iter().map(|env| env.client_ts).min()
    }

    fn take_pending(&mut self, op_id: &Id) -> Option<OpEnvelope> {
        let index = self.pending.iter().position(|env| &env.op_id == op_id)?;
        Some(self.pending.remove(index))
    }

    fn take_sent(&mut self, op_id: &Id) -> Option<OpEnvelope> {
        let index = self.sent.iter().position(|sent| &sent.env.op_id == op_id)?;
        Some(self.sent.remove(index).env)
    }

    fn keep_rejected(&mut self, env: OpEnvelope, reason: Option<String>) {
        self.rejected.push(RejectedOp { env, reason });
        let overflow = self.rejected.len().saturating_sub(MAX_KEPT_REJECTED);
        self.rejected.drain(..overflow);
    }
}

pub fn apply_pulled(
    base: &mut SalesState,
    ops: &[LoggedOp],
    catalog: &Catalog,
) -> Vec<(Id, OpError)> {
    let mut errors = Vec::new();
    for logged in ops
        .iter()
        .filter(|logged| logged.status != OpStatus::Rejected)
    {
        match base.apply(&logged.env, catalog) {
            Ok(applied) => {
                for bill_id in &applied.bills {
                    if let Some(bill) = base.bills.get_mut(bill_id) {
                        bill.bill_no = logged.bill_no.or(bill.bill_no);
                    }
                }
            }
            Err(error) => errors.push((logged.env.op_id.clone(), error)),
        }
    }
    errors
}

pub fn local_view(
    base: &SalesState,
    base_seq: i64,
    outbox: &Outbox,
    catalog: &Catalog,
) -> (SalesState, Vec<(Id, OpError)>) {
    let mut view = base.clone();
    let errors = outbox
        .sent
        .iter()
        .filter(|sent| sent.seq > base_seq)
        .map(|sent| &sent.env)
        .chain(&outbox.pending)
        .filter_map(|env| {
            view.apply(env, catalog)
                .err()
                .map(|error| (env.op_id.clone(), error))
        })
        .collect();
    (view, errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bill::BillDraft;
    use crate::ops::PayBill;
    use crate::state::Flag;
    use crate::testkit::{self, ids, local_time, sample_catalog};

    const DEVICE: &str = "0193b2c4-7a1e-7c3f-9d2a-5e6f7a8b9c0d";
    const SESSION: &str = "sess-a";

    fn cashier() -> Id {
        Id::from(ids::CASHIER)
    }

    fn open_op() -> Op {
        testkit::open_table(&sample_catalog(), SESSION, ids::TABLE_1, local_time(14, 0))
    }

    fn water_op() -> Op {
        testkit::add_items(
            &sample_catalog(),
            SESSION,
            &[(ids::WATER, 2)],
            local_time(14, 5),
        )
    }

    fn outbox_with(ops: Vec<Op>) -> Outbox {
        let mut outbox = Outbox::new(Id::from(DEVICE));
        for (index, op) in ops.into_iter().enumerate() {
            outbox.enqueue(&cashier(), op, UtcMs(1_000 + index as i64));
        }
        outbox
    }

    fn opened_outbox() -> Outbox {
        outbox_with(vec![open_op(), water_op()])
    }

    fn result(op_id: &Id, status: OpStatus) -> OpResult {
        OpResult {
            op_id: op_id.clone(),
            status,
            seq: Some(1),
            reason: (status == OpStatus::Rejected).then(|| String::from("missing permission")),
            bill_no: None,
        }
    }

    fn ack_of_first_op(status: OpStatus) -> (Vec<OpResult>, Outbox) {
        let mut outbox = opened_outbox();
        let first = outbox.pending[0].op_id.clone();
        let rejected = outbox.ack(&[result(&first, status)]);
        (rejected, outbox)
    }

    fn ack_twice_of_a_rejected_op() -> Vec<OpResult> {
        let mut outbox = opened_outbox();
        let results = [result(&outbox.pending[0].op_id, OpStatus::Rejected)];
        outbox.ack(&results);
        outbox.ack(&results)
    }

    fn acked_outbox(ops: Vec<Op>) -> Outbox {
        let mut outbox = outbox_with(ops);
        let results: Vec<OpResult> = outbox
            .pending
            .iter()
            .map(|env| OpResult {
                seq: Some(env.device_seq as i64),
                ..result(&env.op_id, OpStatus::Applied)
            })
            .collect();
        outbox.ack(&results);
        outbox
    }

    fn sent_envs(outbox: &Outbox) -> Vec<OpEnvelope> {
        outbox.sent.iter().map(|sent| sent.env.clone()).collect()
    }

    fn sent_seqs(outbox: &Outbox) -> Vec<i64> {
        outbox.sent.iter().map(|sent| sent.seq).collect()
    }

    fn pending_device_seqs(outbox: &Outbox) -> Vec<u64> {
        outbox.pending.iter().map(|env| env.device_seq).collect()
    }

    fn view_before_the_pull_of_acked_ops() -> (Outbox, SalesState) {
        let outbox = acked_outbox(vec![open_op(), water_op()]);
        let (view, _) = local_view(&SalesState::default(), 0, &outbox, &sample_catalog());
        (outbox, view)
    }

    fn views_over_a_base_holding_the_sent_ops() -> (SalesState, SalesState, SalesState) {
        let stop = testkit::stop_table(SESSION, 1, local_time(15, 0));
        let outbox = acked_outbox(vec![open_op(), stop]);
        let base = state_applying(&sent_envs(&outbox));
        let (covered, _) = local_view(&base, 2, &outbox, &sample_catalog());
        let (uncovered, _) = local_view(&base, 1, &outbox, &sample_catalog());
        (base, covered, uncovered)
    }

    fn rejection_of_a_sent_op() -> (Vec<OpResult>, Outbox) {
        let mut outbox = acked_outbox(vec![open_op(), water_op()]);
        let first = outbox.sent[0].env.op_id.clone();
        let rejected = outbox.ack(&[result(&first, OpStatus::Rejected)]);
        (rejected, outbox)
    }

    fn outbox_after_a_snapshot_at(seq: i64) -> Outbox {
        let mut outbox = acked_outbox(vec![open_op(), water_op()]);
        outbox.drop_sent_up_to(seq);
        outbox
    }

    fn requeued_outbox() -> Outbox {
        let mut outbox = acked_outbox(vec![open_op(), water_op()]);
        outbox.enqueue(
            &cashier(),
            testkit::stop_table(SESSION, 1, local_time(15, 0)),
            UtcMs(3_000),
        );
        outbox.requeue_sent();
        outbox
    }

    fn session_flags(view: &SalesState) -> Vec<Flag> {
        view.sessions[&Id::from(SESSION)]
            .flags
            .iter()
            .map(|note| note.flag)
            .collect()
    }

    fn enqueued_payment() -> OpEnvelope {
        let mut outbox = opened_outbox();
        let payment = testkit::pay_cash(
            &Default::default(),
            &sample_catalog(),
            SESSION,
            local_time(15, 0),
        );
        outbox.enqueue(&cashier(), payment, UtcMs(9_000))
    }

    fn view_of_pending_ops() -> (SalesState, Vec<(Id, OpError)>) {
        let mut outbox = opened_outbox();
        outbox.enqueue(
            &cashier(),
            testkit::stop_table("sess-404", 1, local_time(15, 0)),
            UtcMs(2_000),
        );
        local_view(&SalesState::default(), 0, &outbox, &sample_catalog())
    }

    fn state_applying(envs: &[OpEnvelope]) -> SalesState {
        let mut state = SalesState::default();
        for env in envs {
            state.apply(env, &sample_catalog()).unwrap();
        }
        state
    }

    fn logged(seq: i64, env: OpEnvelope, status: OpStatus, bill_no: Option<i64>) -> LoggedOp {
        LoggedOp {
            seq,
            env,
            status,
            bill_no,
        }
    }

    fn state_after_pull_with_payment() -> (SalesState, Vec<(Id, OpError)>) {
        let open = testkit::env("dev-b", 1, ids::CASHIER, open_op());
        let water = testkit::env("dev-b", 2, ids::CASHIER, water_op());
        let opened = state_applying(&[open.clone(), water.clone()]);
        let payment = testkit::pay_cash(&opened, &sample_catalog(), SESSION, local_time(15, 0));
        let ops = [
            logged(1, open, OpStatus::Applied, None),
            logged(2, water, OpStatus::Rejected, None),
            logged(
                3,
                testkit::env("dev-b", 3, ids::CASHIER, payment),
                OpStatus::Applied,
                Some(41),
            ),
        ];
        let mut base = SalesState::default();
        let errors = apply_pulled(&mut base, &ops, &sample_catalog());
        (base, errors)
    }

    fn view_after_paying_a_running_table_with_an_empty_draft() -> (SalesState, BillDraft) {
        let opened = state_applying(&[
            testkit::env("dev-b", 1, ids::CASHIER, open_op()),
            testkit::env("dev-b", 2, ids::CASHIER, water_op()),
        ]);
        let Op::PayBill(honest) =
            testkit::pay_cash(&opened, &sample_catalog(), SESSION, local_time(15, 1))
        else {
            panic!("pay_cash builds a pay_bill op");
        };
        let honest_draft = honest.draft.clone();
        let empty = Op::PayBill(PayBill {
            draft: BillDraft::default(),
            ..honest
        });
        let outbox = outbox_with(vec![open_op(), water_op(), empty]);
        let (view, errors) = local_view(&SalesState::default(), 0, &outbox, &sample_catalog());
        assert_eq!(errors, Vec::new());
        (view, honest_draft)
    }

    fn outbox_and_its_json_copy() -> (Outbox, Outbox) {
        let (_, outbox) = ack_of_first_op(OpStatus::Rejected);
        let copy = serde_json::from_str(&serde_json::to_string(&outbox).unwrap()).unwrap();
        (outbox, copy)
    }

    fn outbox_and_its_copy_stored_without_rejected_ops() -> (Outbox, Outbox) {
        let outbox = opened_outbox();
        let mut stored = serde_json::to_value(&outbox).unwrap();
        stored.as_object_mut().unwrap().remove("rejected");
        (outbox, serde_json::from_value(stored).unwrap())
    }

    fn rejected_device_seqs(outbox: &Outbox) -> Vec<u64> {
        outbox
            .rejected
            .iter()
            .map(|rejected| rejected.env.device_seq)
            .collect()
    }

    fn outbox_after_more_rejections_than_kept() -> Outbox {
        let mut outbox = outbox_with(vec![water_op(); MAX_KEPT_REJECTED + 2]);
        let results: Vec<OpResult> = outbox
            .pending
            .iter()
            .map(|env| result(&env.op_id, OpStatus::Rejected))
            .collect();
        outbox.ack(&results);
        outbox
    }

    #[test]
    fn a_new_outbox_starts_at_sequence_1_and_empty() {
        assert_eq!(Outbox::new(Id::from(DEVICE)).next_seq, 1);
        assert_eq!(Outbox::new(Id::from(DEVICE)).pending, Vec::new());
        assert_eq!(Outbox::new(Id::from(DEVICE)).sent, Vec::new());
    }

    #[test]
    fn enqueue_numbers_each_op_and_keeps_it_pending() {
        let outbox = opened_outbox();
        assert_eq!(outbox.next_seq, 3);
        assert_eq!(
            outbox
                .pending
                .iter()
                .map(|env| (env.device_seq, env.client_ts, env.op.clone()))
                .collect::<Vec<_>>(),
            vec![(1, UtcMs(1_000), open_op()), (2, UtcMs(1_001), water_op())]
        );
        assert_ne!(outbox.pending[0].op_id, outbox.pending[1].op_id);
        assert_eq!(outbox.pending[0].device_id, Id::from(DEVICE));
        assert_eq!(outbox.pending[0].actor_id, cashier());
    }

    #[test]
    fn enqueue_stamps_the_provisional_code_of_a_payment() {
        assert!(matches!(
            enqueued_payment().op,
            Op::PayBill(PayBill { provisional_code, .. }) if provisional_code == "9c0d-3"
        ));
    }

    #[test]
    fn batch_takes_the_oldest_pending_ops_first() {
        let outbox = opened_outbox();
        assert_eq!(outbox.batch(1), vec![outbox.pending[0].clone()]);
        assert_eq!(outbox.batch(100), outbox.pending);
    }

    #[test]
    fn ack_moves_an_answered_op_from_pending_to_sent_with_its_seq() {
        let (rejected, outbox) = ack_of_first_op(OpStatus::Duplicate);
        assert_eq!(rejected, Vec::new());
        assert_eq!(pending_device_seqs(&outbox), vec![2]);
        assert_eq!(sent_seqs(&outbox), vec![1]);
        assert_eq!(outbox.sent[0].env.device_seq, 1);
    }

    #[test]
    fn ack_moves_a_rejected_op_aside_with_its_reason_and_returns_its_result_once() {
        let (rejected, outbox) = ack_of_first_op(OpStatus::Rejected);
        assert_eq!(rejected.len(), 1);
        assert_eq!(rejected[0].status, OpStatus::Rejected);
        assert_eq!(pending_device_seqs(&outbox), vec![2]);
        assert_eq!(outbox.sent, Vec::new());
        assert_eq!(rejected_device_seqs(&outbox), vec![1]);
        assert_eq!(
            outbox.rejected[0].reason,
            Some(String::from("missing permission"))
        );
        assert_eq!(ack_twice_of_a_rejected_op(), Vec::new());
    }

    #[test]
    fn a_rejection_of_a_sent_op_moves_it_aside_and_is_returned() {
        let (rejected, outbox) = rejection_of_a_sent_op();
        assert_eq!(rejected.len(), 1);
        assert_eq!(sent_seqs(&outbox), vec![2]);
        assert_eq!(rejected_device_seqs(&outbox), vec![1]);
    }

    #[test]
    fn only_the_latest_rejected_ops_are_kept() {
        let outbox = outbox_after_more_rejections_than_kept();
        assert_eq!(outbox.rejected.len(), MAX_KEPT_REJECTED);
        assert_eq!(rejected_device_seqs(&outbox)[0], 3);
        assert_eq!(outbox.pending, Vec::new());
    }

    #[test]
    fn an_outbox_stored_without_rejected_ops_still_loads() {
        let (outbox, copy) = outbox_and_its_copy_stored_without_rejected_ops();
        assert_eq!(copy, outbox);
    }

    #[test]
    fn drop_sent_up_to_keeps_the_ops_the_snapshot_has_not_reached() {
        assert_eq!(sent_seqs(&outbox_after_a_snapshot_at(1)), vec![2]);
        assert_eq!(sent_seqs(&outbox_after_a_snapshot_at(2)), Vec::<i64>::new());
    }

    #[test]
    fn requeue_sent_puts_the_sent_ops_back_before_the_pending_ones() {
        let outbox = requeued_outbox();
        assert_eq!(pending_device_seqs(&outbox), vec![1, 2, 3]);
        assert_eq!(outbox.sent, Vec::new());
    }

    #[test]
    fn an_acked_op_stays_in_the_view_until_a_snapshot_reaches_its_seq() {
        let (outbox, view) = view_before_the_pull_of_acked_ops();
        assert_eq!(outbox.pending, Vec::new());
        assert_eq!(view, state_applying(&sent_envs(&outbox)));
    }

    #[test]
    fn local_view_skips_the_sent_ops_its_base_already_holds() {
        let (base, covered, uncovered) = views_over_a_base_holding_the_sent_ops();
        assert_eq!(covered, base);
        assert_eq!(session_flags(&uncovered), vec![Flag::DuplicateStop]);
    }

    #[test]
    fn oldest_pending_at_is_the_earliest_client_time() {
        assert_eq!(opened_outbox().oldest_pending_at(), Some(UtcMs(1_000)));
        assert_eq!(Outbox::new(Id::from(DEVICE)).oldest_pending_at(), None);
    }

    #[test]
    fn local_view_is_the_base_with_the_pending_ops_applied() {
        let (view, errors) = view_of_pending_ops();
        assert_eq!(view, state_applying(&opened_outbox().pending));
        assert_eq!(
            errors.iter().map(|(_, error)| *error).collect::<Vec<_>>(),
            vec![OpError::UnknownSession]
        );
    }

    #[test]
    fn the_offline_view_bills_a_running_table_paid_with_an_empty_draft_like_the_server() {
        let (view, honest_draft) = view_after_paying_a_running_table_with_an_empty_draft();
        let bills: Vec<&BillDraft> = view.bills.values().map(|bill| &bill.draft).collect();
        assert_eq!(bills, vec![&honest_draft]);
        assert_eq!(honest_draft.total, 56_000 + 20_000);
    }

    #[test]
    fn apply_pulled_skips_rejected_ops_and_sets_the_bill_number() {
        let (state, errors) = state_after_pull_with_payment();
        let bill = state.bills.values().next().unwrap();
        assert_eq!(errors, Vec::new());
        assert_eq!(bill.bill_no, Some(41));
        assert_eq!(state.sessions[&Id::from(SESSION)].lines, Vec::new());
    }

    #[test]
    fn an_outbox_survives_a_json_round_trip() {
        let (outbox, copy) = outbox_and_its_json_copy();
        assert_eq!(copy, outbox);
    }
}
