use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use bia_core::catalog::{
    Category, ClubSettings, PriceBand, Product, PromoKind, Promotion, Role, Table, TableType,
    TaxGroup, Unit,
};
use bia_core::clock::LocalClock;
use bia_core::ids::{Id, UtcMs};
use bia_core::money::Vnd;
use bia_core::perm::Permission;
use chrono::NaiveDate;
use rusqlite::{Connection, Transaction};
use serde::Deserialize;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult};
use crate::store::catalog::{self, meta_keys};
use crate::store::to_json_column;

/// The club's own configuration, read from the data folder on the first start.
pub const SHOP_CONFIG_FILE: &str = "shop-config.json";
const SAMPLE_CONFIG_JSON: &str = include_str!("../seed/shop-config.json");
const WEEKDAY_NAMES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const MINUTES_PER_HOUR: u16 = 60;
const HOURS_PER_DAY: u16 = 24;
const UNCATEGORIZED_ID: i64 = 0;
const UNCATEGORIZED_NAME: &str = "Chưa phân loại";
const UNNUMBERED_TABLE_SORT: i32 = 1_000;
const DATE_FORMAT: &str = "%Y-%m-%d";

pub mod id_prefixes {
    pub const TABLE_TYPE: &str = "tt";
    pub const TABLE: &str = "tbl";
    pub const PRICE_BAND: &str = "pb";
    pub const CATEGORY: &str = "cat";
    pub const UNIT: &str = "unit";
    pub const PRODUCT: &str = "prd";
    pub const PROMOTION: &str = "promo";
    pub const ROLE: &str = "role";
}

mod promotion_types {
    pub const PERCENT: i64 = 1;
    pub const AMOUNT: i64 = 2;
}

#[derive(Debug, Clone, Deserialize)]
pub struct ShopConfig {
    pub club: SeedClub,
    pub table_types: Vec<SeedTableType>,
    pub tables: Vec<SeedTable>,
    pub price_bands: Vec<SeedPriceBand>,
    pub categories: Vec<SeedCategory>,
    pub units: Vec<SeedUnit>,
    pub products: Vec<SeedProduct>,
    pub inventories: Vec<SeedInventory>,
    pub promotions: Vec<SeedPromotion>,
    pub roles: Vec<SeedRole>,
    pub permission_groups: Vec<SeedPermissionGroup>,
    pub printers: serde_json::Value,
    pub booking_settings: serde_json::Value,
    pub maintenance: serde_json::Value,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedClub {
    pub name: String,
    pub hotline: String,
    pub address: String,
    pub business_day_start: String,
    pub vat_game_percent: u32,
    pub vat_product_percent: u32,
    pub service_fee_game_percent: u32,
    pub service_fee_product_percent: u32,
    pub flags: SeedClubFlags,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedClubFlags {
    #[serde(rename = "Roud_Up_Over_1_Cents")]
    pub round_play_line_up_1000: bool,
    #[serde(rename = "Is_Total_Money_Not_Round")]
    pub total_not_rounded: bool,
    #[serde(rename = "Merge_Discounts")]
    pub merge_discounts: bool,
    #[serde(rename = "Allow_Discount_Game")]
    pub allow_discount_game: bool,
    #[serde(rename = "Allow_Discount_Product")]
    pub allow_discount_product: bool,
    #[serde(rename = "Allow_Print_Temp")]
    pub allow_print_temp: bool,
    #[serde(rename = "Is_Return_Product")]
    pub return_product_enabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedTableType {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedTable {
    pub id: i64,
    pub name: String,
    pub type_id: i64,
    pub price_per_minute: Vnd,
    pub background_color: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedPriceBand {
    pub id: i64,
    pub table_type_id: i64,
    pub start: String,
    pub end: String,
    pub price_per_minute: Vnd,
    pub days: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedCategory {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedUnit {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedProduct {
    pub id: i64,
    pub name: String,
    pub category_id: i64,
    pub unit: String,
    pub price: Vnd,
    pub cost_price: Vnd,
    pub special_price: Option<Vnd>,
    pub vat_percent: Option<u32>,
    pub print_area: String,
    #[serde(default)]
    pub stock_at_capture: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedInventory {
    pub id: i32,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedPromotion {
    pub id: i64,
    pub name: String,
    pub type_id: i64,
    pub start: String,
    pub end: String,
    pub discount_game: Option<i64>,
    pub discount_product: Option<i64>,
    pub category_ids: Vec<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedRole {
    pub id: i64,
    pub name: String,
    pub is_director: bool,
    pub permission_codes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedPermissionGroup {
    pub key: String,
    pub title: String,
    pub items: Vec<SeedPermission>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeedPermission {
    pub code: String,
    pub title: String,
    pub dangerous: bool,
}

pub fn build_seed_id(prefix: &str, old_id: i64) -> Id {
    Id::from(format!("{prefix}-{old_id}"))
}

impl ShopConfig {
    pub fn sample() -> ApiResult<ShopConfig> {
        serde_json::from_str(SAMPLE_CONFIG_JSON).map_err(ApiError::internal)
    }

    pub fn load(data_dir: &Path) -> ApiResult<ShopConfig> {
        let path = data_dir.join(SHOP_CONFIG_FILE);
        match fs::read_to_string(&path) {
            Ok(json) => serde_json::from_str(&json)
                .map_err(|error| ApiError::internal(format!("{}: {error}", path.display()))),
            Err(error) if error.kind() == ErrorKind::NotFound => ShopConfig::sample(),
            Err(error) => Err(ApiError::internal(format!("{}: {error}", path.display()))),
        }
    }

    fn write(&self, conn: &Connection) -> ApiResult<()> {
        let club = self.club.to_settings()?;
        catalog::save_club(conn, &club)?;
        for table_type in self.to_table_types() {
            catalog::insert_table_type(conn, &table_type)?;
        }
        for table in self.to_tables() {
            catalog::insert_table(conn, &table)?;
        }
        for band in self.to_price_bands()? {
            catalog::insert_price_band(conn, &band)?;
        }
        for category in self.to_categories() {
            catalog::insert_category(conn, &category)?;
        }
        for unit in self.to_units() {
            catalog::insert_unit(conn, &unit)?;
        }
        for product in self.to_products() {
            catalog::insert_product(conn, &product)?;
        }
        for promotion in self.to_promotions(&club.clock())? {
            catalog::insert_promotion(conn, &promotion)?;
        }
        for role in self.to_roles() {
            catalog::insert_role(conn, &role)?;
        }
        for permission in self.to_permissions() {
            catalog::insert_permission(conn, &permission)?;
        }
        catalog::save_meta(conn, meta_keys::PRINTERS, &to_json_column(&self.printers)?)?;
        catalog::save_meta(
            conn,
            meta_keys::BOOKING_SETTINGS,
            &to_json_column(&self.booking_settings)?,
        )?;
        catalog::save_meta(
            conn,
            meta_keys::MAINTENANCE,
            &to_json_column(&self.maintenance)?,
        )
    }

    fn to_table_types(&self) -> Vec<TableType> {
        self.table_types
            .iter()
            .zip(0..)
            .map(|(table_type, sort)| TableType {
                id: build_seed_id(id_prefixes::TABLE_TYPE, table_type.id),
                name: table_type.name.clone(),
                sort,
            })
            .collect()
    }

    fn to_tables(&self) -> Vec<Table> {
        self.tables
            .iter()
            .map(|table| Table {
                id: build_seed_id(id_prefixes::TABLE, table.id),
                name: table.name.clone(),
                type_id: build_seed_id(id_prefixes::TABLE_TYPE, table.type_id),
                price_per_minute: table.price_per_minute,
                color: table.background_color.clone(),
                active: true,
                sort: parse_table_number(&table.name).unwrap_or(UNNUMBERED_TABLE_SORT),
            })
            .collect()
    }

    fn to_price_bands(&self) -> ApiResult<Vec<PriceBand>> {
        self.price_bands
            .iter()
            .map(|band| {
                Ok(PriceBand {
                    id: build_seed_id(id_prefixes::PRICE_BAND, band.id),
                    table_type_id: build_seed_id(id_prefixes::TABLE_TYPE, band.table_type_id),
                    start_min: hm_to_minutes(&band.start)?,
                    end_min: hm_to_minutes(&band.end)?,
                    price_per_minute: band.price_per_minute,
                    days: weekday_names_to_mask(&band.days)?,
                })
            })
            .collect()
    }

    fn to_categories(&self) -> Vec<Category> {
        let named = self.categories.iter().map(|category| Category {
            id: build_seed_id(id_prefixes::CATEGORY, category.id),
            name: category.name.clone(),
            sort: old_id_to_sort(category.id),
        });
        let has_uncategorized_products = self
            .products
            .iter()
            .any(|product| product.category_id == UNCATEGORIZED_ID);
        let uncategorized = has_uncategorized_products.then(|| Category {
            id: build_seed_id(id_prefixes::CATEGORY, UNCATEGORIZED_ID),
            name: String::from(UNCATEGORIZED_NAME),
            sort: old_id_to_sort(UNCATEGORIZED_ID),
        });
        named.chain(uncategorized).collect()
    }

    fn to_units(&self) -> Vec<Unit> {
        self.units
            .iter()
            .map(|unit| Unit {
                id: build_seed_id(id_prefixes::UNIT, unit.id),
                name: unit.name.clone(),
            })
            .collect()
    }

    fn to_products(&self) -> Vec<Product> {
        self.products
            .iter()
            .map(|product| Product {
                id: build_seed_id(id_prefixes::PRODUCT, product.id),
                name: product.name.clone(),
                category_id: build_seed_id(id_prefixes::CATEGORY, product.category_id),
                unit: product.unit.clone(),
                price: product.price,
                cost_price: product.cost_price,
                special_price: product.special_price,
                vat_pct: product.vat_percent,
                print_area: product.print_area.clone(),
                active: true,
                tax_group: TaxGroup::GoodsLinkedService,
                photo: None,
            })
            .collect()
    }

    fn to_promotions(&self, clock: &LocalClock) -> ApiResult<Vec<Promotion>> {
        self.promotions
            .iter()
            .map(|promotion| {
                Ok(Promotion {
                    id: build_seed_id(id_prefixes::PROMOTION, promotion.id),
                    name: promotion.name.clone(),
                    kind: promotion_type_to_kind(promotion.type_id)?,
                    starts_at: local_text_to_utc(&promotion.start, clock)?,
                    ends_at: local_text_to_utc(&promotion.end, clock)?,
                    game_value: promotion.discount_game.unwrap_or(0),
                    product_value: promotion.discount_product.unwrap_or(0),
                    category_ids: promotion
                        .category_ids
                        .iter()
                        .map(|category_id| build_seed_id(id_prefixes::CATEGORY, *category_id))
                        .collect(),
                    active: true,
                })
            })
            .collect()
    }

    fn to_roles(&self) -> Vec<Role> {
        self.roles
            .iter()
            .map(|role| Role {
                id: build_seed_id(id_prefixes::ROLE, role.id),
                name: role.name.clone(),
                is_director: role.is_director,
                codes: role.permission_codes.clone(),
            })
            .collect()
    }

    fn to_permissions(&self) -> Vec<Permission> {
        self.permission_groups
            .iter()
            .flat_map(|group| {
                group.items.iter().map(|item| Permission {
                    code: item.code.clone(),
                    group_key: group.key.clone(),
                    group_title: group.title.clone(),
                    title: item.title.clone(),
                    dangerous: item.dangerous,
                })
            })
            .collect()
    }
}

impl SeedClub {
    fn to_settings(&self) -> ApiResult<ClubSettings> {
        let flags = &self.flags;
        Ok(ClubSettings {
            name: self.name.clone(),
            hotline: self.hotline.clone(),
            address: self.address.clone(),
            business_day_start_min: hm_to_minutes(&self.business_day_start)?,
            vat_game_pct: self.vat_game_percent,
            vat_product_pct: self.vat_product_percent,
            fee_game_pct: self.service_fee_game_percent,
            fee_product_pct: self.service_fee_product_percent,
            round_play_line_up_1000: flags.round_play_line_up_1000,
            total_not_rounded: flags.total_not_rounded,
            merge_discounts: flags.merge_discounts,
            allow_discount_game: flags.allow_discount_game,
            allow_discount_product: flags.allow_discount_product,
            allow_print_temp: flags.allow_print_temp,
            return_product_enabled: flags.return_product_enabled,
            ..ClubSettings::default()
        })
    }
}

pub fn seed_if_empty(tx: &Transaction, data_dir: &Path) -> ApiResult<bool> {
    if catalog::version(tx)? > 0 {
        return Ok(false);
    }
    ShopConfig::load(data_dir)?.write(tx)?;
    catalog::bump_version(tx)?;
    Ok(true)
}

pub async fn seed_on_first_start(state: &AppState) -> ApiResult<bool> {
    let data_dir = state.cfg.data_dir.clone();
    let seeded_catalog = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            if !seed_if_empty(&tx, &data_dir)? {
                return Ok(None);
            }
            tx.commit()?;
            catalog::load(conn).map(Some)
        })
        .await?;
    let Some(seeded_catalog) = seeded_catalog else {
        return Ok(false);
    };
    *state.catalog.write().await = seeded_catalog;
    Ok(true)
}

fn parse_table_number(name: &str) -> Option<i32> {
    name.split_whitespace().last()?.parse().ok()
}

fn old_id_to_sort(old_id: i64) -> i32 {
    i32::try_from(old_id).unwrap_or(i32::MAX)
}

fn hm_to_minutes(text: &str) -> ApiResult<u16> {
    let invalid = || ApiError::internal(format!("Invalid time {text:?} in the shop config"));
    let (hours, minutes) = text.split_once(':').ok_or_else(invalid)?;
    let hours: u16 = hours.parse().map_err(|_| invalid())?;
    let minutes: u16 = minutes.parse().map_err(|_| invalid())?;
    if hours >= HOURS_PER_DAY || minutes >= MINUTES_PER_HOUR {
        return Err(invalid());
    }
    Ok(hours * MINUTES_PER_HOUR + minutes)
}

fn weekday_names_to_mask(names: &[String]) -> ApiResult<u8> {
    names.iter().try_fold(0_u8, |mask, name| {
        let index = WEEKDAY_NAMES
            .iter()
            .position(|weekday| weekday == name)
            .ok_or_else(|| {
                ApiError::internal(format!("Unknown weekday {name:?} in the shop config"))
            })?;
        Ok(mask | 1 << index)
    })
}

fn promotion_type_to_kind(type_id: i64) -> ApiResult<PromoKind> {
    match type_id {
        promotion_types::PERCENT => Ok(PromoKind::Percent),
        promotion_types::AMOUNT => Ok(PromoKind::Amount),
        other => Err(ApiError::internal(format!(
            "Unsupported promotion type {other} in the shop config"
        ))),
    }
}

fn local_text_to_utc(text: &str, clock: &LocalClock) -> ApiResult<UtcMs> {
    let invalid =
        || ApiError::internal(format!("Invalid date and time {text:?} in the shop config"));
    let (date, time) = text.split_once(' ').ok_or_else(invalid)?;
    let date = NaiveDate::parse_from_str(date, DATE_FORMAT).map_err(|_| invalid())?;
    Ok(clock.from_local(date, hm_to_minutes(time)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn hm_to_minutes_counts_from_midnight() {
        assert_eq!(hm_to_minutes("08:00"), Ok(480));
        assert_eq!(hm_to_minutes("23:59"), Ok(1_439));
        assert_eq!(hm_to_minutes("00:00"), Ok(0));
    }

    #[test]
    fn hm_to_minutes_refuses_text_that_is_not_a_time_of_day() {
        for text in ["24:00", "08:60", "0800", "ab:cd", ""] {
            assert!(hm_to_minutes(text).is_err(), "{text}");
        }
    }

    #[test]
    fn weekday_names_set_one_bit_each_from_monday() {
        assert_eq!(
            weekday_names_to_mask(&names(&["mon", "tue", "wed", "thu", "fri", "sat", "sun"])),
            Ok(PriceBand::EVERY_DAY)
        );
        assert_eq!(
            weekday_names_to_mask(&names(&["mon", "sun"])),
            Ok(0b100_0001)
        );
        assert_eq!(weekday_names_to_mask(&[]), Ok(0));
    }

    #[test]
    fn an_unknown_weekday_name_is_refused() {
        assert!(weekday_names_to_mask(&names(&["mon", "funday"])).is_err());
    }

    #[test]
    fn promotion_types_map_to_percent_and_amount_only() {
        assert_eq!(promotion_type_to_kind(1), Ok(PromoKind::Percent));
        assert_eq!(promotion_type_to_kind(2), Ok(PromoKind::Amount));
        assert!(promotion_type_to_kind(3).is_err());
    }

    #[test]
    fn local_text_to_utc_applies_the_club_offset() {
        assert_eq!(
            local_text_to_utc("2024-05-24 08:00", &LocalClock::default()),
            Ok(UtcMs(1_716_512_400_000))
        );
    }

    #[test]
    fn local_text_to_utc_refuses_a_malformed_value() {
        for text in ["2024-05-24", "2024-13-01 08:00", "2024-05-24 8h"] {
            assert!(
                local_text_to_utc(text, &LocalClock::default()).is_err(),
                "{text}"
            );
        }
    }

    #[test]
    fn parse_table_number_reads_the_last_word() {
        assert_eq!(parse_table_number("Bàn 9"), Some(9));
        assert_eq!(parse_table_number("Bàn trà"), None);
    }

    #[test]
    fn build_seed_id_joins_the_prefix_and_the_old_id() {
        assert_eq!(
            build_seed_id(id_prefixes::PRODUCT, 145),
            Id::from("prd-145")
        );
    }

    #[test]
    fn without_a_file_in_the_data_folder_the_sample_is_used() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            ShopConfig::load(dir.path()).unwrap().club.name,
            ShopConfig::sample().unwrap().club.name
        );
    }

    #[test]
    fn the_file_in_the_data_folder_replaces_the_sample() {
        let dir = tempfile::tempdir().unwrap();
        let own = SAMPLE_CONFIG_JSON.replacen("Quán Bi-a", "Quán của tôi", 1);
        fs::write(dir.path().join(SHOP_CONFIG_FILE), own).unwrap();
        assert_eq!(
            ShopConfig::load(dir.path()).unwrap().club.name,
            "Quán của tôi"
        );
    }

    #[test]
    fn a_broken_file_is_refused_instead_of_seeding_the_sample() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(SHOP_CONFIG_FILE), "{").unwrap();
        assert!(ShopConfig::load(dir.path()).is_err());
    }
}
