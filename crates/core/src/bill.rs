use serde::{Deserialize, Serialize};

use crate::catalog::{ClubSettings, Customer, PromoKind, Promotion, TaxGroup};
use crate::clock::LocalClock;
use crate::ids::{Id, UtcMs};
use crate::money::{Vnd, pct_of, round_half_up_1000, round_up_1000};
use crate::pricing::{RateCard, play_charge};

pub const TAX_GROUP_COUNT: usize = TaxGroup::ALL.len();
pub const GAME_DISCOUNT_LABEL: &str = "Giảm giờ";
pub const PRODUCT_DISCOUNT_LABEL: &str = "Giảm đồ";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscountValue {
    Percent(u32),
    Amount(Vnd),
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ManualDiscount {
    pub game: Option<DiscountValue>,
    pub product: Option<DiscountValue>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayInput {
    pub segment_id: Id,
    pub start: UtcMs,
    pub end: UtcMs,
    pub rate: RateCard,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineInput {
    pub line_id: Id,
    pub product_id: Id,
    pub category_id: Id,
    pub name: String,
    pub unit: String,
    pub unit_price: Vnd,
    pub qty: i32,
    pub tax_group: TaxGroup,
    pub ordered_by: Id,
}

#[derive(Debug, Clone)]
pub struct BillInput<'a> {
    pub play: Vec<PlayInput>,
    pub lines: Vec<LineInput>,
    pub club: &'a ClubSettings,
    pub clock: LocalClock,
    pub customer: Option<&'a Customer>,
    pub promotion: Option<&'a Promotion>,
    pub manual: Option<ManualDiscount>,
    pub at: UtcMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayLine {
    pub segment_id: Id,
    pub minutes: u32,
    pub raw: Vnd,
    pub amount: Vnd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemLine {
    pub line_id: Id,
    pub product_id: Id,
    pub category_id: Id,
    pub name: String,
    pub unit: String,
    pub qty: i32,
    pub unit_price: Vnd,
    pub amount: Vnd,
    pub tax_group: TaxGroup,
    pub ordered_by: Id,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BillDraft {
    pub play_lines: Vec<PlayLine>,
    pub item_lines: Vec<ItemLine>,
    pub total_game: Vnd,
    pub total_product: Vnd,
    pub discount_game: Vnd,
    pub discount_product: Vnd,
    pub fee_game: Vnd,
    pub fee_product: Vnd,
    pub vat_game: Vnd,
    pub vat_product: Vnd,
    pub before_round: Vnd,
    pub rounding: Vnd,
    pub total: Vnd,
    pub by_tax_group: [Vnd; TAX_GROUP_COUNT],
}

#[derive(Debug, Clone, Copy, Default)]
struct PartAmounts {
    game: Vnd,
    product: Vnd,
}

impl PartAmounts {
    fn plus(self, other: PartAmounts) -> PartAmounts {
        PartAmounts {
            game: self.game + other.game,
            product: self.product + other.product,
        }
    }

    fn larger_each(self, other: PartAmounts) -> PartAmounts {
        PartAmounts {
            game: self.game.max(other.game),
            product: self.product.max(other.product),
        }
    }
}

struct PartCharge {
    total: Vnd,
    auto_discount: Vnd,
    manual: Option<DiscountValue>,
    fee_pct: u32,
    vat_pct: u32,
}

struct SettledPart {
    discount: Vnd,
    fee: Vnd,
    vat: Vnd,
    due: Vnd,
}

pub fn compute_bill(input: &BillInput) -> BillDraft {
    let club = input.club;
    let play_lines = price_play_lines(input);
    let item_lines = price_item_lines(&input.lines);
    let totals = PartAmounts {
        game: play_lines.iter().map(|line| line.amount).sum(),
        product: item_lines.iter().map(|line| line.amount).sum(),
    };
    let auto_discounts = calculate_auto_discounts(input, totals);
    let manual = input.manual.as_ref();
    let game = settle_part(PartCharge {
        total: totals.game,
        auto_discount: auto_discounts.game,
        manual: manual.and_then(|discount| discount.game),
        fee_pct: club.fee_game_pct,
        vat_pct: club.vat_game_pct,
    });
    let product = settle_part(PartCharge {
        total: totals.product,
        auto_discount: auto_discounts.product,
        manual: manual.and_then(|discount| discount.product),
        fee_pct: club.fee_product_pct,
        vat_pct: club.vat_product_pct,
    });
    let before_round = game.due + product.due;
    let total = if club.total_not_rounded {
        before_round
    } else {
        round_half_up_1000(before_round)
    };
    let by_tax_group = split_by_tax_group(&game, &product, total - before_round, &item_lines);
    BillDraft {
        play_lines,
        item_lines,
        total_game: totals.game,
        total_product: totals.product,
        discount_game: game.discount,
        discount_product: product.discount,
        fee_game: game.fee,
        fee_product: product.fee,
        vat_game: game.vat,
        vat_product: product.vat,
        before_round,
        rounding: total - before_round,
        total,
        by_tax_group,
    }
}

pub fn list_payment_rows(draft: &BillDraft) -> Vec<(&'static str, Vnd)> {
    let fee = draft.fee_game + draft.fee_product;
    let vat = draft.vat_game + draft.vat_product;
    let mut rows = vec![
        ("Tiền giờ", draft.total_game),
        ("Tiền đồ", draft.total_product),
        (GAME_DISCOUNT_LABEL, draft.discount_game),
        (PRODUCT_DISCOUNT_LABEL, draft.discount_product),
    ];
    if fee != 0 {
        rows.push(("Phí dịch vụ", fee));
    }
    if vat != 0 {
        rows.push(("Thuế VAT", vat));
    }
    rows
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscountSource {
    Customer,
    Promotion,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiscountSources {
    pub game: Vec<DiscountSource>,
    pub product: Vec<DiscountSource>,
}

pub fn list_discount_sources(input: &BillInput) -> DiscountSources {
    let item_lines = price_item_lines(&input.lines);
    let totals = PartAmounts {
        game: price_play_lines(input).iter().map(|line| line.amount).sum(),
        product: item_lines.iter().map(|line| line.amount).sum(),
    };
    let AutoDiscounts {
        customer,
        promotion,
    } = split_auto_discounts(input, totals);
    let club = input.club;
    let manual = input.manual.as_ref();
    let mut game = pick_auto_sources(
        club.allow_discount_game,
        club.merge_discounts,
        customer.game,
        promotion.game,
    );
    let mut product = pick_auto_sources(
        club.allow_discount_product,
        club.merge_discounts,
        customer.product,
        promotion.product,
    );
    if manual.is_some_and(|discount| has_discount_value(discount.game)) {
        game.push(DiscountSource::Manual);
    }
    if manual.is_some_and(|discount| has_discount_value(discount.product)) {
        product.push(DiscountSource::Manual);
    }
    DiscountSources { game, product }
}

fn pick_auto_sources(
    is_allowed: bool,
    is_merged: bool,
    customer_discount: Vnd,
    promotion_discount: Vnd,
) -> Vec<DiscountSource> {
    if !is_allowed {
        return Vec::new();
    }
    let has_customer = customer_discount > 0;
    let has_promotion = promotion_discount > 0;
    if is_merged {
        let customer = has_customer.then_some(DiscountSource::Customer);
        let promotion = has_promotion.then_some(DiscountSource::Promotion);
        return customer.into_iter().chain(promotion).collect();
    }
    if has_customer && customer_discount >= promotion_discount {
        vec![DiscountSource::Customer]
    } else if has_promotion {
        vec![DiscountSource::Promotion]
    } else {
        Vec::new()
    }
}

fn has_discount_value(value: Option<DiscountValue>) -> bool {
    match value {
        Some(DiscountValue::Percent(pct)) => pct > 0,
        Some(DiscountValue::Amount(amount)) => amount > 0,
        None => false,
    }
}

fn price_play_lines(input: &BillInput) -> Vec<PlayLine> {
    input
        .play
        .iter()
        .map(|play| {
            let charge = play_charge(play.start, play.end, &play.rate, &input.clock);
            let amount = if input.club.round_play_line_up_1000 {
                round_up_1000(charge.raw)
            } else {
                charge.raw
            };
            PlayLine {
                segment_id: play.segment_id.clone(),
                minutes: charge.minutes,
                raw: charge.raw,
                amount,
            }
        })
        .collect()
}

fn price_item_lines(lines: &[LineInput]) -> Vec<ItemLine> {
    lines
        .iter()
        .map(|line| ItemLine {
            line_id: line.line_id.clone(),
            product_id: line.product_id.clone(),
            category_id: line.category_id.clone(),
            name: line.name.clone(),
            unit: line.unit.clone(),
            qty: line.qty,
            unit_price: line.unit_price,
            amount: calculate_line_amount(line),
            tax_group: line.tax_group,
            ordered_by: line.ordered_by.clone(),
        })
        .collect()
}

fn calculate_line_amount(line: &LineInput) -> Vnd {
    i64::from(line.qty) * line.unit_price
}

struct AutoDiscounts {
    customer: PartAmounts,
    promotion: PartAmounts,
}

fn split_auto_discounts(input: &BillInput, totals: PartAmounts) -> AutoDiscounts {
    AutoDiscounts {
        customer: input
            .customer
            .map_or_else(PartAmounts::default, |customer| {
                calculate_customer_discounts(customer, totals)
            }),
        promotion: input
            .promotion
            .filter(|promotion| is_promotion_running(promotion, input.at))
            .map_or_else(PartAmounts::default, |promotion| {
                calculate_promotion_discounts(promotion, totals.game, &input.lines)
            }),
    }
}

fn calculate_auto_discounts(input: &BillInput, totals: PartAmounts) -> PartAmounts {
    let club = input.club;
    let AutoDiscounts {
        customer: customer_discounts,
        promotion: promotion_discounts,
    } = split_auto_discounts(input, totals);
    let merged = if club.merge_discounts {
        customer_discounts.plus(promotion_discounts)
    } else {
        customer_discounts.larger_each(promotion_discounts)
    };
    PartAmounts {
        game: if club.allow_discount_game {
            cap_discount(merged.game, totals.game)
        } else {
            0
        },
        product: if club.allow_discount_product {
            cap_discount(merged.product, totals.product)
        } else {
            0
        },
    }
}

fn calculate_customer_discounts(customer: &Customer, totals: PartAmounts) -> PartAmounts {
    PartAmounts {
        game: pct_of(totals.game, customer.discount_game_pct),
        product: pct_of(totals.product, customer.discount_product_pct),
    }
}

pub fn is_promotion_running(promotion: &Promotion, at: UtcMs) -> bool {
    promotion.active && promotion.starts_at <= at && at < promotion.ends_at
}

fn calculate_promotion_discounts(
    promotion: &Promotion,
    total_game: Vnd,
    lines: &[LineInput],
) -> PartAmounts {
    let product_base: Vnd = lines
        .iter()
        .filter(|line| {
            promotion.category_ids.is_empty() || promotion.category_ids.contains(&line.category_id)
        })
        .map(calculate_line_amount)
        .sum();
    match promotion.kind {
        PromoKind::Percent => PartAmounts {
            game: pct_of(total_game, pct_from_value(promotion.game_value)),
            product: pct_of(product_base, pct_from_value(promotion.product_value)),
        },
        PromoKind::Amount => PartAmounts {
            game: cap_discount(promotion.game_value, total_game),
            product: cap_discount(promotion.product_value, product_base),
        },
    }
}

fn pct_from_value(value: i64) -> u32 {
    u32::try_from(value.max(0)).unwrap_or(u32::MAX)
}

fn cap_discount(discount: Vnd, base: Vnd) -> Vnd {
    discount.clamp(0, base.max(0))
}

fn settle_part(part: PartCharge) -> SettledPart {
    let remaining = part.total - part.auto_discount;
    let manual_discount = match part.manual {
        None => 0,
        Some(DiscountValue::Percent(pct)) => cap_discount(pct_of(remaining, pct), remaining),
        Some(DiscountValue::Amount(amount)) => cap_discount(amount, remaining),
    };
    let discount = part.auto_discount + manual_discount;
    let net = part.total - discount;
    let fee = pct_of(net, part.fee_pct);
    let vat = pct_of(net + fee, part.vat_pct);
    SettledPart {
        discount,
        fee,
        vat,
        due: net + fee + vat,
    }
}

fn split_by_tax_group(
    game: &SettledPart,
    product: &SettledPart,
    rounding: Vnd,
    item_lines: &[ItemLine],
) -> [Vnd; TAX_GROUP_COUNT] {
    let mut line_totals = [0; TAX_GROUP_COUNT];
    for line in item_lines {
        line_totals[line.tax_group.index()] += line.amount.max(0);
    }
    let mut by_tax_group = allocate_by_largest_remainder(product.due, line_totals);
    by_tax_group[TaxGroup::Service.index()] += game.due;
    by_tax_group[find_largest_index(&by_tax_group)] += rounding;
    by_tax_group
}

fn allocate_by_largest_remainder(
    amount: Vnd,
    weights: [Vnd; TAX_GROUP_COUNT],
) -> [Vnd; TAX_GROUP_COUNT] {
    let mut shares = [0; TAX_GROUP_COUNT];
    let weight_sum: i128 = weights.iter().map(|&weight| i128::from(weight)).sum();
    if weight_sum == 0 {
        shares[TaxGroup::Goods.index()] = amount;
        return shares;
    }
    let mut remainders = [0_i128; TAX_GROUP_COUNT];
    for (index, &weight) in weights.iter().enumerate() {
        let scaled = i128::from(amount) * i128::from(weight);
        shares[index] = scaled.div_euclid(weight_sum) as Vnd;
        remainders[index] = scaled.rem_euclid(weight_sum);
    }
    let leftover = amount - shares.iter().sum::<Vnd>();
    let mut order: Vec<usize> = (0..TAX_GROUP_COUNT).collect();
    order.sort_by(|&left, &right| {
        remainders[right]
            .cmp(&remainders[left])
            .then(left.cmp(&right))
    });
    for index in order
        .into_iter()
        .take(usize::try_from(leftover).unwrap_or(0))
    {
        shares[index] += 1;
    }
    shares
}

fn find_largest_index(amounts: &[Vnd; TAX_GROUP_COUNT]) -> usize {
    let mut largest = 0;
    for (index, &amount) in amounts.iter().enumerate() {
        if amount > amounts[largest] {
            largest = index;
        }
    }
    largest
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::catalog::PriceBand;

    const TABLE_PRICE: Vnd = 917;

    fn vietnam_time(year: i32, month: u32, day: u32, hour: u16) -> UtcMs {
        let date = NaiveDate::from_ymd_opt(year, month, day).unwrap();
        LocalClock::default().from_local(date, hour * 60)
    }

    fn checkout_time() -> UtcMs {
        vietnam_time(2026, 12, 12, 16)
    }

    fn pool_rate() -> RateCard {
        RateCard {
            base_per_minute: TABLE_PRICE,
            bands: vec![PriceBand {
                id: Id::from("b-9"),
                table_type_id: Id::from("pool"),
                start_min: 480,
                end_min: 720,
                price_per_minute: 484,
                days: PriceBand::EVERY_DAY,
            }],
        }
    }

    fn afternoon_play(minutes: u32) -> PlayInput {
        let start = vietnam_time(2026, 12, 12, 14);
        PlayInput {
            segment_id: Id::from("s-1"),
            start,
            end: start.plus_minutes(minutes),
            rate: pool_rate(),
        }
    }

    fn line(category_id: &str, qty: i32, unit_price: Vnd, tax_group: TaxGroup) -> LineInput {
        LineInput {
            line_id: Id::from(format!("l-{category_id}-{unit_price}")),
            product_id: Id::from(format!("p-{unit_price}")),
            category_id: Id::from(category_id),
            name: String::from("Món"),
            unit: String::from("Cái"),
            unit_price,
            qty,
            tax_group,
            ordered_by: Id::from("staff-1"),
        }
    }

    fn drinks_40k() -> LineInput {
        line("drinks", 2, 20_000, TaxGroup::GoodsLinkedService)
    }

    fn member(discount_game_pct: u32, discount_product_pct: u32) -> Customer {
        Customer {
            id: Id::from("c-1"),
            name: String::from("Khách quen"),
            phone: String::from("09******97"),
            card_code: String::from("KH1"),
            birth_date: None,
            discount_game_pct,
            discount_product_pct,
            accumulate_pct: 0,
            active: true,
        }
    }

    fn percent_promotion(game_value: i64, product_value: i64) -> Promotion {
        Promotion {
            id: Id::from("e-5"),
            name: String::from("Học Sinh"),
            kind: PromoKind::Percent,
            starts_at: vietnam_time(2024, 5, 24, 8),
            ends_at: vietnam_time(2029, 12, 31, 6),
            game_value,
            product_value,
            category_ids: Vec::new(),
            active: true,
        }
    }

    #[derive(Default)]
    struct BillCase {
        club: ClubSettings,
        play: Vec<PlayInput>,
        lines: Vec<LineInput>,
        customer: Option<Customer>,
        promotion: Option<Promotion>,
        manual: Option<ManualDiscount>,
    }

    impl BillCase {
        fn input(&self) -> BillInput<'_> {
            BillInput {
                play: self.play.clone(),
                lines: self.lines.clone(),
                club: &self.club,
                clock: LocalClock::default(),
                customer: self.customer.as_ref(),
                promotion: self.promotion.as_ref(),
                manual: self.manual.clone(),
                at: checkout_time(),
            }
        }

        fn compute(&self) -> BillDraft {
            compute_bill(&self.input())
        }

        fn sources(&self) -> DiscountSources {
            list_discount_sources(&self.input())
        }
    }

    fn sources_with_card_and_promotion(
        club: ClubSettings,
        card_game_pct: u32,
        promotion_game_pct: i64,
    ) -> DiscountSources {
        BillCase {
            club,
            play: vec![afternoon_play(61)],
            customer: Some(member(card_game_pct, 0)),
            promotion: Some(percent_promotion(promotion_game_pct, 0)),
            ..BillCase::default()
        }
        .sources()
    }

    fn table_5_bill() -> BillDraft {
        BillCase {
            play: vec![afternoon_play(41)],
            lines: vec![drinks_40k()],
            ..BillCase::default()
        }
        .compute()
    }

    fn invoice_2106_bill() -> BillDraft {
        BillCase {
            play: vec![afternoon_play(61)],
            ..BillCase::default()
        }
        .compute()
    }

    fn bill_61_minutes_with(promotion: Option<Promotion>, customer: Option<Customer>) -> BillDraft {
        BillCase {
            play: vec![afternoon_play(61)],
            promotion,
            customer,
            ..BillCase::default()
        }
        .compute()
    }

    fn student_bill() -> BillDraft {
        bill_61_minutes_with(Some(percent_promotion(15, 0)), None)
    }

    fn card_and_student_bill(club: ClubSettings) -> BillDraft {
        BillCase {
            club,
            play: vec![afternoon_play(61)],
            customer: Some(member(10, 0)),
            promotion: Some(percent_promotion(15, 0)),
            ..BillCase::default()
        }
        .compute()
    }

    fn staff_promotion_bill() -> BillDraft {
        BillCase {
            play: vec![afternoon_play(61)],
            lines: vec![drinks_40k()],
            promotion: Some(percent_promotion(100, 100)),
            ..BillCase::default()
        }
        .compute()
    }

    fn student_bill_with_manual(manual: ManualDiscount) -> BillDraft {
        BillCase {
            play: vec![afternoon_play(61)],
            lines: vec![drinks_40k()],
            promotion: Some(percent_promotion(15, 0)),
            manual: Some(manual),
            ..BillCase::default()
        }
        .compute()
    }

    fn expired_promotion_bill() -> BillDraft {
        let promotion = Promotion {
            ends_at: checkout_time(),
            ..percent_promotion(15, 0)
        };
        bill_61_minutes_with(Some(promotion), None)
    }

    fn not_started_promotion_bill() -> BillDraft {
        let promotion = Promotion {
            starts_at: checkout_time().plus_minutes(1),
            ..percent_promotion(15, 0)
        };
        bill_61_minutes_with(Some(promotion), None)
    }

    fn inactive_promotion_bill() -> BillDraft {
        let promotion = Promotion {
            active: false,
            ..percent_promotion(15, 0)
        };
        bill_61_minutes_with(Some(promotion), None)
    }

    fn bill_with_game_discounts_off() -> BillDraft {
        BillCase {
            club: ClubSettings {
                allow_discount_game: false,
                ..ClubSettings::default()
            },
            play: vec![afternoon_play(61)],
            customer: Some(member(10, 0)),
            manual: Some(ManualDiscount {
                game: Some(DiscountValue::Amount(5_000)),
                product: None,
                reason: String::from("Khách quen"),
            }),
            ..BillCase::default()
        }
        .compute()
    }

    fn drinks_only_promotion_bill() -> BillDraft {
        BillCase {
            lines: vec![
                drinks_40k(),
                line("food", 1, 30_000, TaxGroup::GoodsLinkedService),
            ],
            promotion: Some(Promotion {
                category_ids: vec![Id::from("drinks")],
                ..percent_promotion(0, 50)
            }),
            ..BillCase::default()
        }
        .compute()
    }

    fn amount_promotion_bill(game_value: i64, product_value: i64) -> BillDraft {
        BillCase {
            play: vec![afternoon_play(61)],
            lines: vec![drinks_40k()],
            promotion: Some(Promotion {
                kind: PromoKind::Amount,
                ..percent_promotion(game_value, product_value)
            }),
            ..BillCase::default()
        }
        .compute()
    }

    fn fee_and_vat_bill() -> BillDraft {
        BillCase {
            club: ClubSettings {
                fee_game_pct: 10,
                vat_game_pct: 8,
                fee_product_pct: 5,
                vat_product_pct: 10,
                ..ClubSettings::default()
            },
            play: vec![afternoon_play(61)],
            lines: vec![drinks_40k()],
            ..BillCase::default()
        }
        .compute()
    }

    fn unrounded_bill() -> BillDraft {
        BillCase {
            club: ClubSettings {
                round_play_line_up_1000: false,
                total_not_rounded: true,
                ..ClubSettings::default()
            },
            play: vec![afternoon_play(61)],
            ..BillCase::default()
        }
        .compute()
    }

    fn three_tax_groups_bill() -> BillDraft {
        BillCase {
            play: vec![afternoon_play(61)],
            lines: vec![
                line("snacks", 3, 11_111, TaxGroup::Goods),
                line("drinks", 1, 25_000, TaxGroup::GoodsLinkedService),
                line("cues", 1, 7_777, TaxGroup::Other),
            ],
            customer: Some(member(0, 10)),
            ..BillCase::default()
        }
        .compute()
    }

    fn manual_discount(
        game: Option<DiscountValue>,
        product: Option<DiscountValue>,
    ) -> ManualDiscount {
        ManualDiscount {
            game,
            product,
            reason: String::from("Khách quen"),
        }
    }

    fn discount_value_json(value: DiscountValue) -> String {
        serde_json::to_string(&value).unwrap()
    }

    #[test]
    fn table_5_rounds_the_play_line_up_and_adds_the_items() {
        let bill = table_5_bill();
        assert_eq!(
            bill.play_lines,
            vec![PlayLine {
                segment_id: Id::from("s-1"),
                minutes: 41,
                raw: 37_597,
                amount: 38_000,
            }]
        );
        assert_eq!(bill.total_game, 38_000);
        assert_eq!(bill.total_product, 40_000);
        assert_eq!(bill.total, 78_000);
        assert_eq!(bill.rounding, 0);
    }

    #[test]
    fn table_5_lists_each_item_with_its_amount() {
        assert_eq!(
            table_5_bill().item_lines,
            vec![ItemLine {
                line_id: Id::from("l-drinks-20000"),
                product_id: Id::from("p-20000"),
                category_id: Id::from("drinks"),
                name: String::from("Món"),
                unit: String::from("Cái"),
                qty: 2,
                unit_price: 20_000,
                amount: 40_000,
                tax_group: TaxGroup::GoodsLinkedService,
                ordered_by: Id::from("staff-1"),
            }]
        );
    }

    #[test]
    fn invoice_2106_charges_61_minutes_as_56_000() {
        let bill = invoice_2106_bill();
        assert_eq!(bill.play_lines[0].raw, 55_937);
        assert_eq!(bill.total_game, 56_000);
        assert_eq!(bill.total, 56_000);
    }

    #[test]
    fn student_promotion_takes_15_percent_of_play_time() {
        let bill = student_bill();
        assert_eq!(bill.discount_game, 8_400);
        assert_eq!(bill.before_round, 47_600);
        assert_eq!(bill.rounding, 400);
        assert_eq!(bill.total, 48_000);
    }

    #[test]
    fn member_card_and_promotion_take_the_larger_when_not_merged() {
        assert_eq!(
            card_and_student_bill(ClubSettings::default()).discount_game,
            8_400
        );
    }

    #[test]
    fn member_card_and_promotion_add_up_when_merged() {
        let club = ClubSettings {
            merge_discounts: true,
            ..ClubSettings::default()
        };
        assert_eq!(card_and_student_bill(club).discount_game, 14_000);
    }

    #[test]
    fn staff_promotion_of_100_percent_makes_the_bill_free() {
        let bill = staff_promotion_bill();
        assert_eq!(bill.discount_game, 56_000);
        assert_eq!(bill.discount_product, 40_000);
        assert_eq!(bill.total, 0);
        assert_eq!(bill.by_tax_group, [0, 0, 0, 0]);
    }

    #[test]
    fn manual_amount_comes_off_after_the_promotion() {
        let bill =
            student_bill_with_manual(manual_discount(Some(DiscountValue::Amount(5_000)), None));
        assert_eq!(bill.discount_game, 13_400);
        assert_eq!(bill.before_round, 82_600);
        assert_eq!(bill.total, 83_000);
    }

    #[test]
    fn manual_percent_applies_to_what_the_promotion_left() {
        let bill = student_bill_with_manual(manual_discount(
            Some(DiscountValue::Percent(10)),
            Some(DiscountValue::Percent(25)),
        ));
        assert_eq!(bill.discount_game, 8_400 + 4_760);
        assert_eq!(bill.discount_product, 10_000);
    }

    #[test]
    fn manual_discount_never_exceeds_what_is_left() {
        let bill = student_bill_with_manual(manual_discount(
            Some(DiscountValue::Amount(100_000)),
            Some(DiscountValue::Amount(-3_000)),
        ));
        assert_eq!(bill.discount_game, 56_000);
        assert_eq!(bill.discount_product, 0);
        assert_eq!(bill.total, 40_000);
    }

    #[test]
    fn promotion_outside_its_window_or_inactive_is_not_applied() {
        assert_eq!(expired_promotion_bill().discount_game, 0);
        assert_eq!(not_started_promotion_bill().discount_game, 0);
        assert_eq!(inactive_promotion_bill().discount_game, 0);
    }

    #[test]
    fn disallowed_game_discount_drops_the_automatic_part_only() {
        assert_eq!(bill_with_game_discounts_off().discount_game, 5_000);
    }

    #[test]
    fn promotion_with_categories_discounts_only_their_items() {
        let bill = drinks_only_promotion_bill();
        assert_eq!(bill.total_product, 70_000);
        assert_eq!(bill.discount_product, 20_000);
        assert_eq!(bill.total, 50_000);
    }

    #[test]
    fn amount_promotion_takes_off_its_value_capped_at_each_part() {
        let bill = amount_promotion_bill(10_000, 50_000);
        assert_eq!(bill.discount_game, 10_000);
        assert_eq!(bill.discount_product, 40_000);
        assert_eq!(bill.total, 46_000);
    }

    #[test]
    fn fee_comes_on_the_net_and_vat_on_net_plus_fee() {
        let bill = fee_and_vat_bill();
        assert_eq!(bill.fee_game, 5_600);
        assert_eq!(bill.vat_game, 4_928);
        assert_eq!(bill.fee_product, 2_000);
        assert_eq!(bill.vat_product, 4_200);
        assert_eq!(bill.before_round, 112_728);
        assert_eq!(bill.rounding, 272);
        assert_eq!(bill.total, 113_000);
    }

    #[test]
    fn unrounded_club_keeps_raw_play_lines_and_total() {
        let bill = unrounded_bill();
        assert_eq!(bill.play_lines[0].amount, 55_937);
        assert_eq!(bill.total, 55_937);
        assert_eq!(bill.rounding, 0);
    }

    #[test]
    fn tax_groups_split_items_by_amount_and_add_up_to_the_total() {
        let bill = three_tax_groups_bill();
        assert_eq!(bill.before_round, 115_499);
        assert_eq!(bill.total, 115_000);
        assert_eq!(bill.by_tax_group, [30_000, 55_501, 22_500, 6_999]);
        assert_eq!(bill.by_tax_group.iter().sum::<Vnd>(), bill.total);
    }

    #[test]
    fn tax_groups_add_up_to_the_total_on_every_rounded_bill() {
        for bill in [
            table_5_bill(),
            student_bill(),
            fee_and_vat_bill(),
            drinks_only_promotion_bill(),
        ] {
            assert_eq!(bill.by_tax_group.iter().sum::<Vnd>(), bill.total);
        }
    }

    #[test]
    fn play_time_goes_to_the_service_group() {
        assert_eq!(invoice_2106_bill().by_tax_group, [0, 56_000, 0, 0]);
    }

    #[test]
    fn empty_bill_is_all_zero() {
        assert_eq!(BillCase::default().compute(), BillDraft::default());
    }

    #[test]
    fn payment_rows_list_time_items_and_discounts() {
        assert_eq!(
            list_payment_rows(&table_5_bill()),
            vec![
                ("Tiền giờ", 38_000),
                ("Tiền đồ", 40_000),
                ("Giảm giờ", 0),
                ("Giảm đồ", 0)
            ]
        );
    }

    #[test]
    fn payment_rows_add_fee_and_vat_only_when_charged() {
        assert_eq!(
            list_payment_rows(&fee_and_vat_bill()),
            vec![
                ("Tiền giờ", 56_000),
                ("Tiền đồ", 40_000),
                ("Giảm giờ", 0),
                ("Giảm đồ", 0),
                ("Phí dịch vụ", 7_600),
                ("Thuế VAT", 9_128)
            ]
        );
    }

    #[test]
    fn the_bigger_of_card_and_promotion_is_the_source_when_not_merged() {
        let game_sources = |card_pct, promotion_pct| {
            sources_with_card_and_promotion(ClubSettings::default(), card_pct, promotion_pct).game
        };
        assert_eq!(
            [
                game_sources(10, 15),
                game_sources(20, 15),
                game_sources(15, 15),
                game_sources(0, 15),
                game_sources(10, 0),
                game_sources(0, 0),
            ],
            [
                vec![DiscountSource::Promotion],
                vec![DiscountSource::Customer],
                vec![DiscountSource::Customer],
                vec![DiscountSource::Promotion],
                vec![DiscountSource::Customer],
                Vec::new(),
            ]
        );
    }

    #[test]
    fn card_and_promotion_are_both_sources_when_merged() {
        let club = ClubSettings {
            merge_discounts: true,
            ..ClubSettings::default()
        };
        assert_eq!(
            sources_with_card_and_promotion(club, 10, 15),
            DiscountSources {
                game: vec![DiscountSource::Customer, DiscountSource::Promotion],
                product: Vec::new(),
            }
        );
    }

    #[test]
    fn a_promotion_outside_its_window_is_no_source() {
        let promotion = Promotion {
            ends_at: checkout_time(),
            ..percent_promotion(15, 0)
        };
        assert_eq!(
            BillCase {
                play: vec![afternoon_play(61)],
                promotion: Some(promotion),
                ..BillCase::default()
            }
            .sources(),
            DiscountSources::default()
        );
    }

    #[test]
    fn each_part_names_its_own_sources() {
        assert_eq!(
            BillCase {
                play: vec![afternoon_play(61)],
                lines: vec![drinks_40k()],
                customer: Some(member(0, 10)),
                manual: Some(manual_discount(Some(DiscountValue::Amount(5_000)), None)),
                ..BillCase::default()
            }
            .sources(),
            DiscountSources {
                game: vec![DiscountSource::Manual],
                product: vec![DiscountSource::Customer],
            }
        );
    }

    #[test]
    fn a_manual_discount_of_nothing_is_no_source() {
        assert_eq!(
            BillCase {
                play: vec![afternoon_play(61)],
                lines: vec![drinks_40k()],
                manual: Some(manual_discount(
                    Some(DiscountValue::Percent(0)),
                    Some(DiscountValue::Amount(0))
                )),
                ..BillCase::default()
            }
            .sources(),
            DiscountSources::default()
        );
    }

    #[test]
    fn a_part_the_club_does_not_discount_keeps_only_the_manual_source() {
        assert_eq!(
            BillCase {
                club: ClubSettings {
                    allow_discount_game: false,
                    ..ClubSettings::default()
                },
                play: vec![afternoon_play(61)],
                customer: Some(member(10, 0)),
                manual: Some(manual_discount(Some(DiscountValue::Percent(10)), None)),
                ..BillCase::default()
            }
            .sources()
            .game,
            vec![DiscountSource::Manual]
        );
    }

    #[test]
    fn a_promotion_is_running_from_its_start_until_its_end_while_active() {
        let promotion = percent_promotion(15, 0);
        let inactive = Promotion {
            active: false,
            ..percent_promotion(15, 0)
        };
        assert_eq!(
            [
                is_promotion_running(&promotion, promotion.starts_at),
                is_promotion_running(&promotion, promotion.ends_at),
                is_promotion_running(&promotion, promotion.starts_at.minus_hours(1)),
                is_promotion_running(&inactive, promotion.starts_at),
            ],
            [true, false, false, false]
        );
    }

    #[test]
    fn discount_value_serializes_with_a_snake_case_tag() {
        assert_eq!(
            discount_value_json(DiscountValue::Percent(15)),
            "{\"percent\":15}"
        );
        assert_eq!(
            discount_value_json(DiscountValue::Amount(5_000)),
            "{\"amount\":5000}"
        );
    }
}
