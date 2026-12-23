use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::bill::TAX_GROUP_COUNT;
use crate::catalog::{MAX_PERCENT, TaxGroup};
use crate::money::Vnd;

pub const BASIS_POINTS_PER_PERCENT: u32 = 100;
pub const MAX_BASIS_POINTS: u32 = MAX_PERCENT * BASIS_POINTS_PER_PERCENT;
pub const MIN_TAX_YEAR: i32 = 2000;
pub const MAX_TAX_YEAR: i32 = 2100;
pub const MAX_REDUCTION_YEARS: usize = 20;
const DEFAULT_THRESHOLD: Vnd = 1_000_000_000;
const DEFAULT_PIT_REDUCTION_PCT: u32 = 30;
const DEFAULT_VAT_REDUCTION_PCT: u32 = 20;
const DEFAULT_PIT_REDUCTION_YEARS: [i32; 2] = [2026, 2027];
const DEFAULT_VAT_REDUCTION_LAST_DAY: (i32, u32, u32) = (2026, 12, 31);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupRate {
    pub vat_bp: u32,
    pub pit_bp: u32,
}

pub const DEFAULT_RATES: [GroupRate; TAX_GROUP_COUNT] = [
    GroupRate {
        vat_bp: 100,
        pit_bp: 50,
    },
    GroupRate {
        vat_bp: 500,
        pit_bp: 200,
    },
    GroupRate {
        vat_bp: 300,
        pit_bp: 150,
    },
    GroupRate {
        vat_bp: 200,
        pit_bp: 100,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Branch {
    #[default]
    Auto,
    #[serde(rename = "up_to_1b")]
    UpTo1B,
    #[serde(rename = "over_1b")]
    Over1B,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaxProfile {
    pub threshold: Vnd,
    pub pit_deduction_cap: Vnd,
    pub rates: [GroupRate; TAX_GROUP_COUNT],
    pub pit_reduction_pct: u32,
    pub pit_reduction_years: Vec<i32>,
    pub vat_reduction_pct: u32,
    pub vat_reduction_until: Option<NaiveDate>,
    pub branch: Branch,
}

impl Default for TaxProfile {
    fn default() -> TaxProfile {
        let (year, month, day) = DEFAULT_VAT_REDUCTION_LAST_DAY;
        TaxProfile {
            threshold: DEFAULT_THRESHOLD,
            pit_deduction_cap: DEFAULT_THRESHOLD,
            rates: DEFAULT_RATES,
            pit_reduction_pct: DEFAULT_PIT_REDUCTION_PCT,
            pit_reduction_years: DEFAULT_PIT_REDUCTION_YEARS.to_vec(),
            vat_reduction_pct: DEFAULT_VAT_REDUCTION_PCT,
            vat_reduction_until: NaiveDate::from_ymd_opt(year, month, day),
            branch: Branch::Auto,
        }
    }
}

impl TaxProfile {
    pub fn rate_of(&self, group: TaxGroup) -> GroupRate {
        self.rates[group.index()]
    }

    pub fn normalize(mut self) -> Result<TaxProfile, String> {
        if let Some(problem) = self.describe_problem() {
            return Err(problem);
        }
        self.pit_reduction_years.sort_unstable();
        self.pit_reduction_years.dedup();
        Ok(self)
    }

    fn describe_problem(&self) -> Option<String> {
        if self.threshold < 0 {
            return Some(String::from("Ngưỡng doanh thu không được âm"));
        }
        if self.pit_deduction_cap < 0 {
            return Some(String::from("Mức trừ TNCN mỗi năm không được âm"));
        }
        self.describe_rate_problem()
            .or_else(|| self.describe_reduction_problem())
    }

    fn describe_rate_problem(&self) -> Option<String> {
        TaxGroup::ALL.into_iter().find_map(|group| {
            let rate = self.rate_of(group);
            [(rate.vat_bp, "GTGT"), (rate.pit_bp, "TNCN")]
                .into_iter()
                .find(|(basis_points, _)| *basis_points > MAX_BASIS_POINTS)
                .map(|(_, tax)| {
                    format!("Tỷ lệ {tax} của nhóm {} phải từ 0 đến 100 %", group.label())
                })
        })
    }

    fn describe_reduction_problem(&self) -> Option<String> {
        if self.pit_reduction_pct > MAX_PERCENT {
            return Some(String::from("Mức giảm TNCN phải từ 0 đến 100 %"));
        }
        if self.vat_reduction_pct > MAX_PERCENT {
            return Some(String::from("Mức giảm GTGT phải từ 0 đến 100 %"));
        }
        if self.pit_reduction_years.len() > MAX_REDUCTION_YEARS {
            return Some(format!(
                "Chỉ được nhập tối đa {MAX_REDUCTION_YEARS} năm được giảm TNCN"
            ));
        }
        self.pit_reduction_years
            .iter()
            .any(|year| !(MIN_TAX_YEAR..=MAX_TAX_YEAR).contains(year))
            .then(|| format!("Năm được giảm TNCN phải từ {MIN_TAX_YEAR} đến {MAX_TAX_YEAR}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem_of(profile: TaxProfile) -> Option<String> {
        profile.normalize().err()
    }

    fn with_rate(group: TaxGroup, rate: GroupRate) -> TaxProfile {
        let mut profile = TaxProfile::default();
        profile.rates[group.index()] = rate;
        profile
    }

    #[test]
    fn the_default_profile_holds_the_rates_threshold_and_reductions_of_the_research() {
        let profile = TaxProfile::default();
        assert_eq!(
            (
                profile.threshold,
                profile.pit_deduction_cap,
                profile.rate_of(TaxGroup::Goods),
                profile.rate_of(TaxGroup::Service),
                profile.rate_of(TaxGroup::GoodsLinkedService),
                profile.rate_of(TaxGroup::Other),
                profile.pit_reduction_pct,
                profile.pit_reduction_years.clone(),
                profile.vat_reduction_pct,
                profile.vat_reduction_until,
                profile.branch,
            ),
            (
                1_000_000_000,
                1_000_000_000,
                GroupRate {
                    vat_bp: 100,
                    pit_bp: 50
                },
                GroupRate {
                    vat_bp: 500,
                    pit_bp: 200
                },
                GroupRate {
                    vat_bp: 300,
                    pit_bp: 150
                },
                GroupRate {
                    vat_bp: 200,
                    pit_bp: 100
                },
                30,
                vec![2026, 2027],
                20,
                NaiveDate::from_ymd_opt(2026, 12, 31),
                Branch::Auto,
            )
        );
    }

    #[test]
    fn the_branch_is_written_in_snake_case_with_the_threshold_name() {
        assert_eq!(
            [Branch::Auto, Branch::UpTo1B, Branch::Over1B]
                .map(|branch| serde_json::to_string(&branch).unwrap()),
            ["\"auto\"", "\"up_to_1b\"", "\"over_1b\""]
        );
    }

    #[test]
    fn a_profile_missing_fields_reads_the_defaults_for_them() {
        let profile: TaxProfile = serde_json::from_str(r#"{"threshold": 5}"#).unwrap();
        assert_eq!(
            profile,
            TaxProfile {
                threshold: 5,
                ..TaxProfile::default()
            }
        );
    }

    #[test]
    fn the_years_are_sorted_and_repeats_dropped() {
        let profile = TaxProfile {
            pit_reduction_years: vec![2027, 2026, 2027],
            ..TaxProfile::default()
        };
        assert_eq!(
            profile
                .normalize()
                .map(|profile| profile.pit_reduction_years),
            Ok(vec![2026, 2027])
        );
    }

    #[test]
    fn an_amount_below_zero_is_refused_by_name() {
        assert_eq!(
            [
                problem_of(TaxProfile {
                    threshold: -1,
                    ..TaxProfile::default()
                }),
                problem_of(TaxProfile {
                    pit_deduction_cap: -1,
                    ..TaxProfile::default()
                }),
            ],
            [
                Some(String::from("Ngưỡng doanh thu không được âm")),
                Some(String::from("Mức trừ TNCN mỗi năm không được âm")),
            ]
        );
    }

    #[test]
    fn a_rate_over_one_hundred_percent_is_refused_naming_the_tax_and_the_group() {
        assert_eq!(
            [
                problem_of(with_rate(
                    TaxGroup::Service,
                    GroupRate {
                        vat_bp: 10_001,
                        pit_bp: 0
                    }
                )),
                problem_of(with_rate(
                    TaxGroup::Other,
                    GroupRate {
                        vat_bp: 0,
                        pit_bp: 10_001
                    }
                )),
            ],
            [
                Some(String::from(
                    "Tỷ lệ GTGT của nhóm Dịch vụ — bi-a phải từ 0 đến 100 %"
                )),
                Some(String::from("Tỷ lệ TNCN của nhóm Khác phải từ 0 đến 100 %")),
            ]
        );
    }

    #[test]
    fn a_reduction_over_one_hundred_percent_or_a_year_out_of_range_is_refused() {
        assert_eq!(
            [
                problem_of(TaxProfile {
                    pit_reduction_pct: 101,
                    ..TaxProfile::default()
                }),
                problem_of(TaxProfile {
                    vat_reduction_pct: 101,
                    ..TaxProfile::default()
                }),
                problem_of(TaxProfile {
                    pit_reduction_years: vec![1999],
                    ..TaxProfile::default()
                }),
                problem_of(TaxProfile {
                    pit_reduction_years: (2000..2021).collect(),
                    ..TaxProfile::default()
                }),
            ],
            [
                Some(String::from("Mức giảm TNCN phải từ 0 đến 100 %")),
                Some(String::from("Mức giảm GTGT phải từ 0 đến 100 %")),
                Some(String::from("Năm được giảm TNCN phải từ 2000 đến 2100")),
                Some(String::from("Chỉ được nhập tối đa 20 năm được giảm TNCN")),
            ]
        );
    }

    #[test]
    fn one_hundred_percent_and_the_limits_are_allowed() {
        let profile = TaxProfile {
            pit_reduction_pct: 100,
            vat_reduction_pct: 100,
            pit_reduction_years: vec![2000, 2100],
            ..with_rate(
                TaxGroup::Goods,
                GroupRate {
                    vat_bp: 10_000,
                    pit_bp: 10_000,
                },
            )
        };
        assert_eq!(problem_of(profile), None);
    }
}
