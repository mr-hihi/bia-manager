use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::clock::LocalClock;
use crate::ids::{Id, UtcMs};
use crate::money::Vnd;
use crate::pricing::RateCard;
use crate::text;

pub const MAX_PERCENT: u32 = 100;
pub const MAX_CATALOG_NAME_CHARS: usize = 100;
pub const MAX_PHOTO_BYTES: usize = 5 * 1024 * 1024;
pub const PHOTO_TOO_LARGE: &str = "Ảnh món tối đa 5 MB";
pub const PHOTO_WRONG_TYPE: &str = "Ảnh món phải là file JPG, PNG hoặc WebP";
pub const MAX_CUSTOMER_NAME_CHARS: usize = 100;
pub const MAX_CUSTOMER_CARD_CODE_CHARS: usize = 30;
pub const MAX_CUSTOMER_PHONE_CHARS: usize = 20;

pub fn describe_percent_problem(label: &str, percent: u32) -> Option<String> {
    (percent > MAX_PERCENT).then(|| format!("{label} phải từ 0 đến {MAX_PERCENT} %"))
}

pub fn parse_birth_date(text: &str) -> Option<NaiveDate> {
    text.trim().parse().ok()
}

pub fn format_birth_date(date: NaiveDate) -> String {
    format!("{:02}/{:02}/{}", date.day(), date.month(), date.year())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClubSettings {
    pub name: String,
    pub hotline: String,
    pub address: String,
    pub tax_code: String,
    pub location_code: String,
    pub location_name: String,
    pub tz_offset_min: i32,
    pub business_day_start_min: u16,
    pub vat_game_pct: u32,
    pub vat_product_pct: u32,
    pub fee_game_pct: u32,
    pub fee_product_pct: u32,
    pub round_play_line_up_1000: bool,
    pub total_not_rounded: bool,
    pub merge_discounts: bool,
    pub allow_discount_game: bool,
    pub allow_discount_product: bool,
    pub allow_print_temp: bool,
    pub return_product_enabled: bool,
}

impl Default for ClubSettings {
    fn default() -> ClubSettings {
        let clock = LocalClock::default();
        ClubSettings {
            name: String::new(),
            hotline: String::new(),
            address: String::new(),
            tax_code: String::new(),
            location_code: String::new(),
            location_name: String::new(),
            tz_offset_min: clock.offset_min,
            business_day_start_min: clock.day_start_min,
            vat_game_pct: 0,
            vat_product_pct: 0,
            fee_game_pct: 0,
            fee_product_pct: 0,
            round_play_line_up_1000: true,
            total_not_rounded: false,
            merge_discounts: false,
            allow_discount_game: true,
            allow_discount_product: true,
            allow_print_temp: false,
            return_product_enabled: true,
        }
    }
}

impl ClubSettings {
    pub fn clock(&self) -> LocalClock {
        LocalClock {
            offset_min: self.tz_offset_min,
            day_start_min: self.business_day_start_min,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableType {
    pub id: Id,
    pub name: String,
    pub sort: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Table {
    pub id: Id,
    pub name: String,
    pub type_id: Id,
    pub price_per_minute: Vnd,
    pub color: String,
    pub active: bool,
    pub sort: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriceBand {
    pub id: Id,
    pub table_type_id: Id,
    pub start_min: u16,
    pub end_min: u16,
    pub price_per_minute: Vnd,
    pub days: u8,
}

impl PriceBand {
    pub const EVERY_DAY: u8 = 0b111_1111;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableTypeForm {
    pub name: String,
}

impl TableTypeForm {
    pub fn into_table_type(self, id: Id, sort: i32) -> TableType {
        TableType {
            id,
            name: self.name,
            sort,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableForm {
    pub name: String,
    pub type_id: Id,
    pub price_per_minute: Vnd,
    pub color: String,
    pub active: bool,
}

impl TableForm {
    pub fn into_table(self, id: Id, sort: i32) -> Table {
        Table {
            id,
            name: self.name,
            type_id: self.type_id,
            price_per_minute: self.price_per_minute,
            color: self.color,
            active: self.active,
            sort,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriceBandForm {
    pub table_type_id: Id,
    pub start_min: u16,
    pub end_min: u16,
    pub price_per_minute: Vnd,
    pub days: u8,
}

impl PriceBandForm {
    pub fn into_band(self, id: Id) -> PriceBand {
        PriceBand {
            id,
            table_type_id: self.table_type_id,
            start_min: self.start_min,
            end_min: self.end_min,
            price_per_minute: self.price_per_minute,
            days: self.days,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub id: Id,
    pub name: String,
    pub sort: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryForm {
    pub name: String,
}

impl CategoryForm {
    pub fn into_category(self, id: Id, sort: i32) -> Category {
        Category {
            id,
            name: self.name,
            sort,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    pub id: Id,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitForm {
    pub name: String,
}

impl UnitForm {
    pub fn into_unit(self, id: Id) -> Unit {
        Unit {
            id,
            name: self.name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Product {
    pub id: Id,
    pub name: String,
    pub category_id: Id,
    pub unit: String,
    pub price: Vnd,
    pub cost_price: Vnd,
    pub special_price: Option<Vnd>,
    pub vat_pct: Option<u32>,
    pub print_area: String,
    pub active: bool,
    pub tax_group: TaxGroup,
    #[serde(default)]
    pub photo: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PriceKind {
    #[default]
    Common,
    Special,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductForm {
    pub name: String,
    pub category_id: Id,
    pub unit: String,
    pub price: Vnd,
    pub cost_price: Vnd,
    #[serde(default)]
    pub special_price: Option<Vnd>,
    #[serde(default)]
    pub vat_pct: Option<u32>,
    pub print_area: String,
    pub tax_group: TaxGroup,
    pub active: bool,
}

impl Product {
    pub fn price_at(&self, price_kind: PriceKind) -> Vnd {
        match price_kind {
            PriceKind::Common => self.price,
            PriceKind::Special => self.special_price.unwrap_or(self.price),
        }
    }

    pub fn to_form(&self) -> ProductForm {
        ProductForm {
            name: self.name.clone(),
            category_id: self.category_id.clone(),
            unit: self.unit.clone(),
            price: self.price,
            cost_price: self.cost_price,
            special_price: self.special_price,
            vat_pct: self.vat_pct,
            print_area: self.print_area.clone(),
            tax_group: self.tax_group,
            active: self.active,
        }
    }
}

impl ProductForm {
    pub fn into_product(self, id: Id) -> Product {
        Product {
            id,
            name: self.name,
            category_id: self.category_id,
            unit: self.unit,
            price: self.price,
            cost_price: self.cost_price,
            special_price: self.special_price,
            vat_pct: self.vat_pct,
            print_area: self.print_area,
            active: self.active,
            tax_group: self.tax_group,
            photo: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromoKind {
    Percent,
    Amount,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Promotion {
    pub id: Id,
    pub name: String,
    pub kind: PromoKind,
    pub starts_at: UtcMs,
    pub ends_at: UtcMs,
    pub game_value: i64,
    pub product_value: i64,
    pub category_ids: Vec<Id>,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromotionForm {
    pub name: String,
    pub kind: PromoKind,
    pub starts_at: UtcMs,
    pub ends_at: UtcMs,
    pub game_value: i64,
    pub product_value: i64,
    pub category_ids: Vec<Id>,
    pub active: bool,
}

impl PromotionForm {
    pub fn into_promotion(self, id: Id) -> Promotion {
        Promotion {
            id,
            name: self.name,
            kind: self.kind,
            starts_at: self.starts_at,
            ends_at: self.ends_at,
            game_value: self.game_value,
            product_value: self.product_value,
            category_ids: self.category_ids,
            active: self.active,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Customer {
    pub id: Id,
    pub name: String,
    pub phone: String,
    pub card_code: String,
    #[serde(default)]
    pub birth_date: Option<NaiveDate>,
    pub discount_game_pct: u32,
    pub discount_product_pct: u32,
    pub accumulate_pct: u32,
    pub active: bool,
}

impl Customer {
    pub fn matches_search(&self, folded_query: &str) -> bool {
        [&self.name, &self.phone, &self.card_code]
            .into_iter()
            .any(|field| text::fold(field).contains(folded_query))
    }

    pub fn describe_discounts(&self) -> String {
        format!(
            "GG giờ {}% • GG đồ {}% • Tích lũy {}%",
            self.discount_game_pct, self.discount_product_pct, self.accumulate_pct
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomerForm {
    pub name: String,
    pub card_code: String,
    pub phone: String,
    #[serde(default)]
    pub birth_date: Option<NaiveDate>,
    pub discount_game_pct: u32,
    pub discount_product_pct: u32,
    pub accumulate_pct: u32,
}

impl CustomerForm {
    pub fn into_customer(self, id: Id) -> Customer {
        Customer {
            id,
            name: self.name,
            phone: self.phone,
            card_code: self.card_code,
            birth_date: self.birth_date,
            discount_game_pct: self.discount_game_pct,
            discount_product_pct: self.discount_product_pct,
            accumulate_pct: self.accumulate_pct,
            active: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomerWithSpending {
    #[serde(flatten)]
    pub customer: Customer,
    pub total_spent: Vnd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    pub id: Id,
    pub name: String,
    pub is_director: bool,
    pub codes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffBrief {
    pub id: Id,
    pub name: String,
    pub role_id: Id,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaxGroup {
    Goods,
    Service,
    GoodsLinkedService,
    Other,
}

impl TaxGroup {
    pub const ALL: [TaxGroup; 4] = [
        TaxGroup::Goods,
        TaxGroup::Service,
        TaxGroup::GoodsLinkedService,
        TaxGroup::Other,
    ];

    pub fn index(self) -> usize {
        match self {
            TaxGroup::Goods => 0,
            TaxGroup::Service => 1,
            TaxGroup::GoodsLinkedService => 2,
            TaxGroup::Other => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TaxGroup::Goods => "Hàng hóa",
            TaxGroup::Service => "Dịch vụ — bi-a",
            TaxGroup::GoodsLinkedService => "Ăn uống tại bàn",
            TaxGroup::Other => "Khác",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Catalog {
    pub version: i64,
    pub club: ClubSettings,
    pub table_types: Vec<TableType>,
    pub tables: Vec<Table>,
    pub price_bands: Vec<PriceBand>,
    pub categories: Vec<Category>,
    pub units: Vec<Unit>,
    pub products: Vec<Product>,
    pub promotions: Vec<Promotion>,
    pub customers: Vec<Customer>,
    pub roles: Vec<Role>,
    pub staff: Vec<StaffBrief>,
}

impl Catalog {
    pub fn rate_card(&self, table_id: &Id) -> Option<RateCard> {
        let table = self.table(table_id)?;
        let bands = self
            .price_bands
            .iter()
            .filter(|band| band.table_type_id == table.type_id)
            .cloned()
            .collect();
        Some(RateCard {
            base_per_minute: table.price_per_minute,
            bands,
        })
    }

    pub fn clock(&self) -> LocalClock {
        self.club.clock()
    }

    pub fn table(&self, table_id: &Id) -> Option<&Table> {
        self.tables.iter().find(|table| &table.id == table_id)
    }

    pub fn product(&self, product_id: &Id) -> Option<&Product> {
        self.products
            .iter()
            .find(|product| &product.id == product_id)
    }

    pub fn customer(&self, customer_id: &Id) -> Option<&Customer> {
        self.customers
            .iter()
            .find(|customer| &customer.id == customer_id)
    }

    pub fn promotion(&self, promotion_id: &Id) -> Option<&Promotion> {
        self.promotions
            .iter()
            .find(|promotion| &promotion.id == promotion_id)
    }

    pub fn staff_brief(&self, staff_id: &Id) -> Option<&StaffBrief> {
        self.staff.iter().find(|staff| &staff.id == staff_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(id: &str, type_id: &str, price_per_minute: Vnd) -> Table {
        Table {
            id: Id::from(id),
            name: format!("Bàn {id}"),
            type_id: Id::from(type_id),
            price_per_minute,
            color: String::from("#2e7d32"),
            active: true,
            sort: 0,
        }
    }

    fn morning_band(id: &str, table_type_id: &str) -> PriceBand {
        PriceBand {
            id: Id::from(id),
            table_type_id: Id::from(table_type_id),
            start_min: 480,
            end_min: 720,
            price_per_minute: 484,
            days: PriceBand::EVERY_DAY,
        }
    }

    fn water() -> Product {
        Product {
            id: Id::from("p-1"),
            name: String::from("Nước suối"),
            category_id: Id::from("c-1"),
            unit: String::from("Chai"),
            price: 10_000,
            cost_price: 5_000,
            special_price: None,
            vat_pct: None,
            print_area: String::from("Bar"),
            active: true,
            tax_group: TaxGroup::GoodsLinkedService,
            photo: None,
        }
    }

    fn club_catalog() -> Catalog {
        Catalog {
            version: 3,
            club: ClubSettings {
                tz_offset_min: 0,
                business_day_start_min: 360,
                ..ClubSettings::default()
            },
            tables: vec![table("t-2", "pool", 917), table("t-9", "tea", 1)],
            price_bands: vec![morning_band("b-1", "pool"), morning_band("b-2", "carom")],
            products: vec![water()],
            ..Catalog::default()
        }
    }

    fn club_catalog_with_members() -> Catalog {
        Catalog {
            customers: vec![Customer {
                id: Id::from("k-1"),
                name: String::from("Khách quen"),
                phone: String::from("09******97"),
                card_code: String::from("KH1"),
                birth_date: None,
                discount_game_pct: 10,
                discount_product_pct: 0,
                accumulate_pct: 0,
                active: true,
            }],
            promotions: vec![Promotion {
                id: Id::from("e-1"),
                name: String::from("Học Sinh"),
                kind: PromoKind::Percent,
                starts_at: UtcMs(0),
                ends_at: UtcMs(1_000),
                game_value: 15,
                product_value: 0,
                category_ids: Vec::new(),
                active: true,
            }],
            ..club_catalog()
        }
    }

    fn catalog_from_json(json: &str) -> Catalog {
        serde_json::from_str(json).unwrap()
    }

    fn tax_group_json(group: TaxGroup) -> String {
        serde_json::to_string(&group).unwrap()
    }

    #[test]
    fn rate_card_takes_the_table_price_and_the_bands_of_its_type() {
        assert_eq!(
            club_catalog().rate_card(&Id::from("t-2")),
            Some(RateCard {
                base_per_minute: 917,
                bands: vec![morning_band("b-1", "pool")],
            })
        );
    }

    #[test]
    fn rate_card_has_no_bands_when_none_match_the_table_type() {
        assert_eq!(
            club_catalog().rate_card(&Id::from("t-9")),
            Some(RateCard {
                base_per_minute: 1,
                bands: Vec::new(),
            })
        );
    }

    #[test]
    fn rate_card_is_none_for_an_unknown_table() {
        assert_eq!(club_catalog().rate_card(&Id::from("t-404")), None);
    }

    #[test]
    fn clock_follows_the_club_settings() {
        assert_eq!(
            club_catalog().clock(),
            LocalClock {
                offset_min: 0,
                day_start_min: 360
            }
        );
    }

    #[test]
    fn table_and_product_find_by_id() {
        assert_eq!(
            club_catalog().table(&Id::from("t-9")),
            Some(&table("t-9", "tea", 1))
        );
        assert_eq!(club_catalog().product(&Id::from("p-1")), Some(&water()));
        assert_eq!(club_catalog().product(&Id::from("p-404")), None);
    }

    #[test]
    fn customer_and_promotion_find_by_id() {
        let catalog = club_catalog_with_members();
        assert_eq!(
            catalog
                .customer(&Id::from("k-1"))
                .map(|customer| &customer.name),
            Some(&String::from("Khách quen"))
        );
        assert_eq!(
            catalog
                .promotion(&Id::from("e-1"))
                .map(|promotion| &promotion.name),
            Some(&String::from("Học Sinh"))
        );
        assert_eq!(catalog.customer(&Id::from("k-404")), None);
        assert_eq!(catalog.promotion(&Id::from("e-404")), None);
    }

    #[test]
    fn staff_brief_finds_by_id() {
        let catalog = Catalog {
            staff: vec![StaffBrief {
                id: Id::from("s-1"),
                name: String::from("Thu ngân 1"),
                role_id: Id::from("r-1"),
                active: true,
            }],
            ..Catalog::default()
        };
        assert_eq!(
            catalog
                .staff_brief(&Id::from("s-1"))
                .map(|staff| staff.name.as_str()),
            Some("Thu ngân 1")
        );
        assert_eq!(catalog.staff_brief(&Id::from("s-404")), None);
    }

    #[test]
    fn default_club_uses_vietnam_time_and_the_shop_rounding_flags() {
        let club = ClubSettings::default();
        assert_eq!(club.tz_offset_min, 420);
        assert_eq!(club.business_day_start_min, 480);
        assert!(club.round_play_line_up_1000);
        assert!(!club.total_not_rounded);
        assert!(!club.merge_discounts);
        assert!(club.allow_discount_game);
        assert!(club.allow_discount_product);
    }

    #[test]
    fn catalog_fills_missing_fields_with_defaults() {
        assert_eq!(
            catalog_from_json("{\"version\":7}"),
            Catalog {
                version: 7,
                ..Catalog::default()
            }
        );
    }

    #[test]
    fn tax_group_serializes_as_snake_case() {
        assert_eq!(
            tax_group_json(TaxGroup::GoodsLinkedService),
            "\"goods_linked_service\""
        );
        assert_eq!(tax_group_json(TaxGroup::Goods), "\"goods\"");
    }

    #[test]
    fn tax_group_index_matches_its_position_in_all() {
        assert_eq!(TaxGroup::ALL.map(TaxGroup::index), [0, 1, 2, 3]);
    }

    fn lan_form() -> CustomerForm {
        CustomerForm {
            name: String::from("Nguyễn Văn Lân"),
            card_code: String::from("TV-07"),
            phone: String::from("0912345678"),
            birth_date: NaiveDate::from_ymd_opt(1990, 5, 17),
            discount_game_pct: 10,
            discount_product_pct: 5,
            accumulate_pct: 2,
        }
    }

    fn lan() -> Customer {
        lan_form().into_customer(Id::from("k-7"))
    }

    fn customers_found_by(queries: [&str; 5]) -> [bool; 5] {
        queries.map(|query| lan().matches_search(&text::fold(query)))
    }

    #[test]
    fn a_customer_is_found_by_name_phone_or_card_code_without_accents_or_case() {
        assert_eq!(
            customers_found_by(["van lan", "0912", "tv-07", "NGUYỄN", "tran"]),
            [true, true, true, true, false]
        );
    }

    #[test]
    fn a_customer_card_lists_its_three_percentages() {
        assert_eq!(
            lan().describe_discounts(),
            "GG giờ 10% • GG đồ 5% • Tích lũy 2%"
        );
    }

    #[test]
    fn an_empty_search_finds_every_customer() {
        assert!(lan().matches_search(""));
    }

    #[test]
    fn a_form_becomes_an_active_customer_with_the_given_id() {
        assert_eq!(
            lan(),
            Customer {
                id: Id::from("k-7"),
                name: String::from("Nguyễn Văn Lân"),
                phone: String::from("0912345678"),
                card_code: String::from("TV-07"),
                birth_date: NaiveDate::from_ymd_opt(1990, 5, 17),
                discount_game_pct: 10,
                discount_product_pct: 5,
                accumulate_pct: 2,
                active: true,
            }
        );
    }

    #[test]
    fn a_customer_without_a_birth_date_reads_back_from_an_older_catalog() {
        let customer: Customer = serde_json::from_str(
            "{\"id\":\"k-1\",\"name\":\"A\",\"phone\":\"09\",\"card_code\":\"K1\",\
             \"discount_game_pct\":0,\"discount_product_pct\":0,\"accumulate_pct\":0,\
             \"active\":true}",
        )
        .unwrap();
        assert_eq!(customer.birth_date, None);
    }

    #[test]
    fn a_customer_with_spending_serializes_flat() {
        let value = serde_json::to_value(CustomerWithSpending {
            customer: lan(),
            total_spent: 125_000,
        })
        .unwrap();
        assert_eq!(value["name"], "Nguyễn Văn Lân");
        assert_eq!(value["birth_date"], "1990-05-17");
        assert_eq!(value["total_spent"], 125_000);
    }

    #[test]
    fn a_table_form_becomes_a_table_with_the_given_id_and_sort() {
        assert_eq!(
            TableForm {
                name: String::from("Bàn 9"),
                type_id: Id::from("pool"),
                price_per_minute: 917,
                color: String::from("#2F8F9D"),
                active: false,
            }
            .into_table(Id::from("t-9"), 4),
            Table {
                id: Id::from("t-9"),
                name: String::from("Bàn 9"),
                type_id: Id::from("pool"),
                price_per_minute: 917,
                color: String::from("#2F8F9D"),
                active: false,
                sort: 4,
            }
        );
    }

    #[test]
    fn a_table_type_form_and_a_price_band_form_keep_every_field() {
        assert_eq!(
            TableTypeForm {
                name: String::from("Lỗ"),
            }
            .into_table_type(Id::from("pool"), 2),
            TableType {
                id: Id::from("pool"),
                name: String::from("Lỗ"),
                sort: 2,
            }
        );
        assert_eq!(
            PriceBandForm {
                table_type_id: Id::from("pool"),
                start_min: 480,
                end_min: 720,
                price_per_minute: 484,
                days: PriceBand::EVERY_DAY,
            }
            .into_band(Id::from("b-1")),
            morning_band("b-1", "pool")
        );
    }

    #[test]
    fn the_menu_forms_keep_every_field_under_the_given_id() {
        assert_eq!(
            CategoryForm {
                name: String::from("Nước")
            }
            .into_category(Id::from("c-1"), 3),
            Category {
                id: Id::from("c-1"),
                name: String::from("Nước"),
                sort: 3,
            }
        );
        assert_eq!(
            UnitForm {
                name: String::from("Chai")
            }
            .into_unit(Id::from("u-1")),
            Unit {
                id: Id::from("u-1"),
                name: String::from("Chai"),
            }
        );
        assert_eq!(
            ProductForm {
                name: String::from("Nước suối"),
                category_id: Id::from("c-1"),
                unit: String::from("Chai"),
                price: 10_000,
                cost_price: 5_000,
                special_price: None,
                vat_pct: None,
                print_area: String::from("Bar"),
                tax_group: TaxGroup::GoodsLinkedService,
                active: true,
            }
            .into_product(Id::from("p-1")),
            water()
        );
        assert_eq!(
            PromotionForm {
                name: String::from("Học Sinh"),
                kind: PromoKind::Percent,
                starts_at: UtcMs(0),
                ends_at: UtcMs(1_000),
                game_value: 15,
                product_value: 0,
                category_ids: Vec::new(),
                active: true,
            }
            .into_promotion(Id::from("e-1")),
            club_catalog_with_members().promotions[0]
        );
    }

    #[test]
    fn a_product_form_without_a_special_price_or_vat_reads_them_as_none() {
        let form: ProductForm = serde_json::from_str(
            "{\"name\":\"A\",\"category_id\":\"c\",\"unit\":\"Chai\",\"price\":1,\
             \"cost_price\":0,\"print_area\":\"\",\"tax_group\":\"goods\",\"active\":true}",
        )
        .unwrap();
        assert_eq!((form.special_price, form.vat_pct), (None, None));
    }

    #[test]
    fn the_special_price_applies_only_when_asked_for_and_set() {
        let with_special = Product {
            special_price: Some(8_000),
            ..water()
        };
        assert_eq!(
            [&with_special, &water()].map(|product| {
                [PriceKind::Common, PriceKind::Special].map(|kind| product.price_at(kind))
            }),
            [[10_000, 8_000], [10_000, 10_000]]
        );
    }

    #[test]
    fn a_product_reads_back_into_the_form_it_was_made_from() {
        let form = ProductForm {
            name: String::from("Nước suối"),
            category_id: Id::from("c-1"),
            unit: String::from("Chai"),
            price: 10_000,
            cost_price: 5_000,
            special_price: Some(8_000),
            vat_pct: Some(8),
            print_area: String::from("Bar"),
            tax_group: TaxGroup::Goods,
            active: false,
        };
        assert_eq!(form.clone().into_product(Id::from("p-1")).to_form(), form);
    }

    #[test]
    fn a_percent_up_to_one_hundred_has_no_problem_and_a_larger_one_names_its_field() {
        assert_eq!(
            [0, 100, 101].map(|percent| describe_percent_problem("Giảm giờ", percent)),
            [
                None,
                None,
                Some(String::from("Giảm giờ phải từ 0 đến 100 %"))
            ]
        );
    }

    #[test]
    fn a_birth_date_is_read_from_a_date_input_and_shown_day_first() {
        let date = NaiveDate::from_ymd_opt(1990, 5, 7).unwrap();
        assert_eq!(parse_birth_date(" 1990-05-07 "), Some(date));
        assert_eq!(format_birth_date(date), "07/05/1990");
    }

    #[test]
    fn text_that_is_not_a_date_is_no_birth_date() {
        assert_eq!(
            ["", "07/05/1990", "1990-13-01", "1990-02-30", "abc"].map(parse_birth_date),
            [None; 5]
        );
    }
}
