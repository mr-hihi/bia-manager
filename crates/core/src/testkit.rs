use chrono::NaiveDate;

use crate::auth::Me;
use crate::bill::compute_bill;
use crate::booking::{Booking, BookingStatus};
use crate::catalog::{
    Catalog, Category, ClubSettings, PriceBand, Product, PromoKind, Promotion, Role, StaffBrief,
    Table, TableType, TaxGroup, Unit,
};
use crate::clock::LocalClock;
use crate::ids::{Id, UtcMs};
use crate::money::Vnd;
use crate::ops::{
    AddItems, NewLine, Op, OpEnvelope, OpenTable, PauseTable, PayBill, PayMethod, StopTable,
    TransferTable,
};
use crate::perm::{self, PermSet};
use crate::pricing::RateCard;
use crate::state::SalesState;

pub mod ids {
    pub const POOL_TYPE: &str = "type-pool";
    pub const TEA_TYPE: &str = "type-tea";
    pub const TABLE_1: &str = "table-1";
    pub const TABLE_2: &str = "table-2";
    pub const TEA_TABLE: &str = "table-tea";
    pub const MORNING_BAND: &str = "band-morning";
    pub const DRINKS: &str = "cat-drinks";
    pub const SNACKS: &str = "cat-snacks";
    pub const WATER: &str = "prod-water";
    pub const COFFEE: &str = "prod-coffee";
    pub const RICE_PAPER: &str = "prod-rice-paper";
    pub const STUDENT_PROMOTION: &str = "promo-student";
    pub const DIRECTOR_ROLE: &str = "role-director";
    pub const CASHIER_ROLE: &str = "role-cashier";
    pub const DIRECTOR: &str = "staff-director";
    pub const CASHIER: &str = "staff-cashier";
}

pub const DEVICE: &str = "dev-a";
pub const TABLE_PRICE: Vnd = 917;
pub const MORNING_PRICE: Vnd = 484;
pub const CASHIER_CODES: [&str; 6] = [
    perm::BANHANG_XEM,
    perm::BANHANG_MOBAN,
    perm::BANHANG_DUNGBAN,
    perm::BANHANG_THEMMON,
    perm::BANHANG_TRADO,
    perm::BANHANG_THANHTOAN,
];

pub fn local_time(hour: u16, minute: u16) -> UtcMs {
    let day = NaiveDate::from_ymd_opt(2026, 12, 12).expect("2026-12-12 is a valid date");
    LocalClock::default().from_local(day, hour * 60 + minute)
}

pub fn sample_catalog() -> Catalog {
    Catalog {
        version: 1,
        club: ClubSettings {
            name: String::from("CLB Bi-a Mẫu"),
            ..ClubSettings::default()
        },
        table_types: vec![
            table_type(ids::POOL_TYPE, "Bàn lỗ", 1),
            table_type(ids::TEA_TYPE, "Bàn trà", 2),
        ],
        tables: vec![
            table(ids::TABLE_1, "Bàn 1", ids::POOL_TYPE, TABLE_PRICE),
            table(ids::TABLE_2, "Bàn 2", ids::POOL_TYPE, TABLE_PRICE),
            table(ids::TEA_TABLE, "Bàn trà 1", ids::TEA_TYPE, 1),
        ],
        price_bands: vec![PriceBand {
            id: Id::from(ids::MORNING_BAND),
            table_type_id: Id::from(ids::POOL_TYPE),
            start_min: 480,
            end_min: 720,
            price_per_minute: MORNING_PRICE,
            days: PriceBand::EVERY_DAY,
        }],
        categories: vec![
            Category {
                id: Id::from(ids::DRINKS),
                name: String::from("Đồ uống"),
                sort: 1,
            },
            Category {
                id: Id::from(ids::SNACKS),
                name: String::from("Đồ ăn vặt"),
                sort: 2,
            },
        ],
        units: vec![Unit {
            id: Id::from("unit-bottle"),
            name: String::from("Chai"),
        }],
        products: vec![
            product(ids::WATER, "Nước suối", ids::DRINKS, 10_000),
            product(ids::COFFEE, "Cà phê đá", ids::DRINKS, 20_000),
            Product {
                tax_group: TaxGroup::Goods,
                ..product(ids::RICE_PAPER, "Bánh tráng", ids::SNACKS, 15_000)
            },
        ],
        promotions: vec![Promotion {
            id: Id::from(ids::STUDENT_PROMOTION),
            name: String::from("Học Sinh"),
            kind: PromoKind::Percent,
            starts_at: local_time(8, 0).minus_hours(24 * 365),
            ends_at: local_time(8, 0).plus_minutes(60 * 24 * 365),
            game_value: 15,
            product_value: 0,
            category_ids: Vec::new(),
            active: true,
        }],
        customers: Vec::new(),
        roles: vec![
            Role {
                id: Id::from(ids::DIRECTOR_ROLE),
                name: String::from("Giám đốc"),
                is_director: true,
                codes: Vec::new(),
            },
            Role {
                id: Id::from(ids::CASHIER_ROLE),
                name: String::from("Thu ngân"),
                is_director: false,
                codes: CASHIER_CODES.map(str::to_owned).to_vec(),
            },
        ],
        staff: vec![
            staff(ids::DIRECTOR, "Chủ quán", ids::DIRECTOR_ROLE),
            staff(ids::CASHIER, "Thu ngân 1", ids::CASHIER_ROLE),
        ],
    }
}

/// The signed-in staff member of a role that holds exactly these permissions.
pub fn me_with(codes: &[&str], is_clocked: bool) -> Me {
    let role = Role {
        id: Id::from("role-test"),
        name: String::from("Nhân viên"),
        is_director: false,
        codes: codes.iter().map(|code| (*code).to_owned()).collect(),
    };
    Me {
        id: Id::from("staff-test"),
        name: String::from("Chi"),
        perms: PermSet::from_role(&role, &[], &[]),
        role: role.name,
        is_clocked,
        is_waiter: false,
    }
}

pub fn env(device: &str, seq: u64, actor: &str, op: Op) -> OpEnvelope {
    let device_id = Id::from(device);
    let mut op = op;
    op.stamp_provisional_code(&device_id, seq);
    OpEnvelope {
        op_id: Id::from(format!("{device}-{seq}")),
        device_id,
        device_seq: seq,
        actor_id: Id::from(actor),
        client_ts: op.at(),
        op,
    }
}

pub fn state_after(ops: Vec<Op>) -> SalesState {
    let mut state = SalesState::default();
    let catalog = sample_catalog();
    for (index, op) in ops.into_iter().enumerate() {
        let env = env(DEVICE, index as u64 + 1, ids::CASHIER, op);
        state
            .apply(&env, &catalog)
            .expect("the op applies on the state built so far");
    }
    state
}

pub fn segment_id(session: &str, number: u32) -> Id {
    Id::from(format!("{session}-seg-{number}"))
}

pub fn line_id(session: &str, product: &str, at: UtcMs) -> Id {
    Id::from(format!("{session}-{product}-{}", at.0))
}

pub fn bill_id(session: &str, at: UtcMs) -> Id {
    Id::from(format!("{session}-bill-{}", at.0))
}

pub fn rate_of(catalog: &Catalog, table: &str) -> RateCard {
    catalog
        .rate_card(&Id::from(table))
        .expect("the table is in the sample catalog")
}

pub fn booking(id: &str, status: BookingStatus) -> Booking {
    Booking {
        id: Id::from(id),
        customer_name: String::from("Khách Lan"),
        phone: String::from("0912345678"),
        party_size: 4,
        table_type_id: Some(Id::from(ids::POOL_TYPE)),
        table_id: Some(Id::from(ids::TABLE_1)),
        start_at: local_time(19, 0),
        end_at: local_time(20, 0),
        hold_until: local_time(19, 15),
        note: String::new(),
        status,
        created_by: Id::from(ids::DIRECTOR),
        session_id: None,
        updated_at: local_time(18, 0),
        flags: Vec::new(),
    }
}

pub fn open_table(catalog: &Catalog, session: &str, table: &str, at: UtcMs) -> Op {
    Op::OpenTable(OpenTable {
        session_id: Id::from(session),
        segment_id: segment_id(session, 1),
        table_id: Id::from(table),
        rate: rate_of(catalog, table),
        at,
    })
}

pub fn stop_table(session: &str, segment_number: u32, at: UtcMs) -> Op {
    Op::StopTable(StopTable {
        session_id: Id::from(session),
        segment_id: segment_id(session, segment_number),
        at,
    })
}

pub fn pause_table(session: &str, segment_number: u32, at: UtcMs) -> Op {
    Op::PauseTable(PauseTable {
        session_id: Id::from(session),
        segment_id: segment_id(session, segment_number),
        at,
    })
}

pub fn transfer_table(
    catalog: &Catalog,
    session: &str,
    to_table: &str,
    new_segment_number: Option<u32>,
    at: UtcMs,
) -> Op {
    Op::TransferTable(TransferTable {
        session_id: Id::from(session),
        to_table_id: Id::from(to_table),
        new_segment_id: new_segment_number.map(|number| segment_id(session, number)),
        rate: new_segment_number.map(|_| rate_of(catalog, to_table)),
        at,
    })
}

pub fn add_items(catalog: &Catalog, session: &str, items: &[(&str, i32)], at: UtcMs) -> Op {
    let lines = items
        .iter()
        .map(|&(product_id, qty)| {
            let product = catalog
                .product(&Id::from(product_id))
                .expect("the product is in the sample catalog");
            NewLine::from_product(product, line_id(session, product_id, at), qty)
        })
        .collect();
    Op::AddItems(AddItems {
        session_id: Id::from(session),
        lines,
        at,
    })
}

pub fn pay_cash(state: &SalesState, catalog: &Catalog, session: &str, at: UtcMs) -> Op {
    pay_by(state, catalog, session, PayMethod::Cash, at)
}

pub fn pay_by(
    state: &SalesState,
    catalog: &Catalog,
    session: &str,
    method: PayMethod,
    at: UtcMs,
) -> Op {
    let draft = state
        .sessions
        .get(&Id::from(session))
        .map(|open| compute_bill(&open.bill_input(catalog, at)))
        .unwrap_or_default();
    Op::PayBill(PayBill {
        session_id: Id::from(session),
        bill_id: bill_id(session, at),
        method,
        draft,
        provisional_code: String::new(),
        print: false,
        at,
    })
}

fn table_type(id: &str, name: &str, sort: i32) -> TableType {
    TableType {
        id: Id::from(id),
        name: name.to_owned(),
        sort,
    }
}

fn table(id: &str, name: &str, type_id: &str, price_per_minute: Vnd) -> Table {
    Table {
        id: Id::from(id),
        name: name.to_owned(),
        type_id: Id::from(type_id),
        price_per_minute,
        color: String::from("#2e7d32"),
        active: true,
        sort: 0,
    }
}

fn product(id: &str, name: &str, category_id: &str, price: Vnd) -> Product {
    Product {
        id: Id::from(id),
        name: name.to_owned(),
        category_id: Id::from(category_id),
        unit: String::from("Chai"),
        price,
        cost_price: price / 2,
        special_price: None,
        vat_pct: None,
        print_area: String::from("Bar"),
        active: true,
        tax_group: TaxGroup::GoodsLinkedService,
        photo: None,
    }
}

fn staff(id: &str, name: &str, role_id: &str) -> StaffBrief {
    StaffBrief {
        id: Id::from(id),
        name: name.to_owned(),
        role_id: Id::from(role_id),
        active: true,
    }
}
