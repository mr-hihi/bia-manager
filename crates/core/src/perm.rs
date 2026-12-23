use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::catalog::Role;

pub const BANHANG_XEM: &str = "BANHANG.XEM";
pub const BANHANG_MOBAN: &str = "BANHANG.MOBAN";
pub const BANHANG_TAMDUNG: &str = "BANHANG.TAMDUNG";
pub const BANHANG_DUNGBAN: &str = "BANHANG.DUNGBAN";
pub const BANHANG_THEMMON: &str = "BANHANG.THEMMON";
pub const BANHANG_TRADO: &str = "BANHANG.TRADO";
pub const BANHANG_CHUYENBAN: &str = "BANHANG.CHUYENBAN";
pub const BANHANG_DOIGIO: &str = "BANHANG.DOIGIO";
pub const BANHANG_GIAMGIA: &str = "BANHANG.GIAMGIA";
pub const BANHANG_SUKIEN: &str = "BANHANG.SUKIEN";
pub const BANHANG_VOUCHER: &str = "BANHANG.VOUCHER";
pub const BANHANG_GANKHACH: &str = "BANHANG.GANKHACH";
pub const BANHANG_THANHTOAN: &str = "BANHANG.THANHTOAN";
pub const BANHANG_THANHTOAN_KHONGIN: &str = "BANHANG.THANHTOAN_KHONGIN";
pub const BANHANG_THANHTOAN_CK: &str = "BANHANG.THANHTOAN_CK";
pub const BANHANG_INLAI: &str = "BANHANG.INLAI";
pub const BANHANG_XOAGAME: &str = "BANHANG.XOAGAME";
pub const BANHANG_DEN: &str = "BANHANG.DEN";
pub const BANHANG_CHOTCA: &str = "BANHANG.CHOTCA";

pub const BANHANG_DATBAN_XEM: &str = "BANHANG.DATBAN.XEM";
pub const BANHANG_DATBAN_XULY: &str = "BANHANG.DATBAN.XULY";
pub const BANHANG_DATBAN_CAIDAT: &str = "BANHANG.DATBAN.CAIDAT";

pub const DOANHTHU_XEM: &str = "DOANHTHU.XEM";
pub const DOANHTHU_XOAHD: &str = "DOANHTHU.XOAHD";
pub const DOANHTHU_XOATATCA: &str = "DOANHTHU.XOATATCA";

pub const HANGHOA_DONVI: &str = "HANGHOA.DONVI";
pub const HANGHOA_NHACUNGCAP: &str = "HANGHOA.NHACUNGCAP";
pub const HANGHOA_NHAPKHO_XEM: &str = "HANGHOA.NHAPKHO.XEM";
pub const HANGHOA_NHAPKHO_THEM: &str = "HANGHOA.NHAPKHO.THEM";
pub const HANGHOA_NHAPKHO_SUA: &str = "HANGHOA.NHAPKHO.SUA";
pub const HANGHOA_NHAPKHO_XOA: &str = "HANGHOA.NHAPKHO.XOA";
pub const HANGHOA_XUATKHO_XEM: &str = "HANGHOA.XUATKHO.XEM";
pub const HANGHOA_XUATKHO_THEM: &str = "HANGHOA.XUATKHO.THEM";
pub const HANGHOA_XUATKHO_SUA: &str = "HANGHOA.XUATKHO.SUA";
pub const HANGHOA_XUATKHO_XOA: &str = "HANGHOA.XUATKHO.XOA";
pub const HANGHOA_KIEMKHO_XEM: &str = "HANGHOA.KIEMKHO.XEM";
pub const HANGHOA_KIEMKHO_TAO: &str = "HANGHOA.KIEMKHO.TAO";
pub const HANGHOA_KIEMKHO_DIEUCHINH: &str = "HANGHOA.KIEMKHO.DIEUCHINH";

pub const THUCDON_DONVI: &str = "THUCDON.DONVI";
pub const THUCDON_DANHMUC: &str = "THUCDON.DANHMUC";
pub const THUCDON_SANPHAM_XEM: &str = "THUCDON.SANPHAM.XEM";
pub const THUCDON_SANPHAM_SUA: &str = "THUCDON.SANPHAM.SUA";
pub const THUCDON_SANPHAM_XOA: &str = "THUCDON.SANPHAM.XOA";
pub const THUCDON_SANPHAM_GIA: &str = "THUCDON.SANPHAM.GIA";
pub const THUCDON_NGUYENLIEU: &str = "THUCDON.NGUYENLIEU";

pub const KHACHHANG_XEM: &str = "KHACHHANG.XEM";
pub const KHACHHANG_SUA: &str = "KHACHHANG.SUA";
pub const KHACHHANG_XOA: &str = "KHACHHANG.XOA";

pub const CAIDAT_LOAIBAN: &str = "CAIDAT.LOAIBAN";
pub const CAIDAT_BAN: &str = "CAIDAT.BAN";
pub const CAIDAT_GIAGIO: &str = "CAIDAT.GIAGIO";
pub const CAIDAT_COM: &str = "CAIDAT.COM";
pub const CAIDAT_GIAMGIA: &str = "CAIDAT.GIAMGIA";
pub const CAIDAT_COMBO: &str = "CAIDAT.COMBO";
pub const CAIDAT_THONGTIN: &str = "CAIDAT.THONGTIN";
pub const CAIDAT_THE: &str = "CAIDAT.THE";
pub const CAIDAT_THETAP: &str = "CAIDAT.THETAP";
pub const CAIDAT_THUE: &str = "CAIDAT.THUE";
pub const CAIDAT_PHANQUYEN: &str = "CAIDAT.PHANQUYEN";

pub const NHANVIEN_XEM: &str = "NHANVIEN.XEM";
pub const NHANVIEN_THEM: &str = "NHANVIEN.THEM";
pub const NHANVIEN_SUA: &str = "NHANVIEN.SUA";
pub const NHANVIEN_XOA: &str = "NHANVIEN.XOA";
pub const NHANVIEN_DOIVAITRO: &str = "NHANVIEN.DOIVAITRO";
pub const NHANVIEN_DOIMATKHAU: &str = "NHANVIEN.DOIMATKHAU";
pub const NHANVIEN_LUONG: &str = "NHANVIEN.LUONG";
pub const NHANVIEN_LOITHUONG: &str = "NHANVIEN.LOITHUONG";
pub const NHANVIEN_CHAMCONG: &str = "NHANVIEN.CHAMCONG";
pub const NHANVIEN_GIOCONG_XEM: &str = "NHANVIEN.GIOCONG.XEM";
pub const NHANVIEN_GIOCONG_SUA: &str = "NHANVIEN.GIOCONG.SUA";

pub const HETHONG_LOG_XEM: &str = "HETHONG.LOG.XEM";
pub const HETHONG_LOG_DON: &str = "HETHONG.LOG.DON";

pub const ALL_CODES: [&str; 72] = [
    BANHANG_XEM,
    BANHANG_MOBAN,
    BANHANG_TAMDUNG,
    BANHANG_DUNGBAN,
    BANHANG_THEMMON,
    BANHANG_TRADO,
    BANHANG_CHUYENBAN,
    BANHANG_DOIGIO,
    BANHANG_GIAMGIA,
    BANHANG_SUKIEN,
    BANHANG_VOUCHER,
    BANHANG_GANKHACH,
    BANHANG_THANHTOAN,
    BANHANG_THANHTOAN_KHONGIN,
    BANHANG_THANHTOAN_CK,
    BANHANG_INLAI,
    BANHANG_XOAGAME,
    BANHANG_DEN,
    BANHANG_CHOTCA,
    BANHANG_DATBAN_XEM,
    BANHANG_DATBAN_XULY,
    BANHANG_DATBAN_CAIDAT,
    DOANHTHU_XEM,
    DOANHTHU_XOAHD,
    DOANHTHU_XOATATCA,
    HANGHOA_DONVI,
    HANGHOA_NHACUNGCAP,
    HANGHOA_NHAPKHO_XEM,
    HANGHOA_NHAPKHO_THEM,
    HANGHOA_NHAPKHO_SUA,
    HANGHOA_NHAPKHO_XOA,
    HANGHOA_XUATKHO_XEM,
    HANGHOA_XUATKHO_THEM,
    HANGHOA_XUATKHO_SUA,
    HANGHOA_XUATKHO_XOA,
    HANGHOA_KIEMKHO_XEM,
    HANGHOA_KIEMKHO_TAO,
    HANGHOA_KIEMKHO_DIEUCHINH,
    THUCDON_DONVI,
    THUCDON_DANHMUC,
    THUCDON_SANPHAM_XEM,
    THUCDON_SANPHAM_SUA,
    THUCDON_SANPHAM_XOA,
    THUCDON_SANPHAM_GIA,
    THUCDON_NGUYENLIEU,
    KHACHHANG_XEM,
    KHACHHANG_SUA,
    KHACHHANG_XOA,
    CAIDAT_LOAIBAN,
    CAIDAT_BAN,
    CAIDAT_GIAGIO,
    CAIDAT_COM,
    CAIDAT_GIAMGIA,
    CAIDAT_COMBO,
    CAIDAT_THONGTIN,
    CAIDAT_THE,
    CAIDAT_THETAP,
    CAIDAT_THUE,
    CAIDAT_PHANQUYEN,
    NHANVIEN_XEM,
    NHANVIEN_THEM,
    NHANVIEN_SUA,
    NHANVIEN_XOA,
    NHANVIEN_DOIVAITRO,
    NHANVIEN_DOIMATKHAU,
    NHANVIEN_LUONG,
    NHANVIEN_LOITHUONG,
    NHANVIEN_CHAMCONG,
    NHANVIEN_GIOCONG_XEM,
    NHANVIEN_GIOCONG_SUA,
    HETHONG_LOG_XEM,
    HETHONG_LOG_DON,
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permission {
    pub code: String,
    pub group_key: String,
    pub group_title: String,
    pub title: String,
    pub dangerous: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PermSet(BTreeSet<String>);

impl PermSet {
    pub fn from_role(role: &Role, extra: &[String], denied: &[String]) -> PermSet {
        let granted = role.codes.iter().chain(extra).cloned();
        if role.is_director {
            let every_code = ALL_CODES.iter().map(|code| (*code).to_owned());
            return PermSet(every_code.chain(granted).collect());
        }
        PermSet(granted.filter(|code| !denied.contains(code)).collect())
    }

    pub fn has(&self, code: &str) -> bool {
        self.0.contains(code)
    }

    pub fn codes(&self) -> Vec<String> {
        self.0.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Id;

    fn role(is_director: bool, codes: &[&str]) -> Role {
        Role {
            id: Id::from("r-1"),
            name: String::from("Thu ngân"),
            is_director,
            codes: codes.iter().map(|code| (*code).to_owned()).collect(),
        }
    }

    fn codes(values: &[&str]) -> Vec<String> {
        values.iter().map(|code| (*code).to_owned()).collect()
    }

    fn cashier_perms(extra: &[&str], denied: &[&str]) -> PermSet {
        PermSet::from_role(
            &role(false, &[BANHANG_XEM, BANHANG_MOBAN, DOANHTHU_XEM]),
            &codes(extra),
            &codes(denied),
        )
    }

    fn director_perms(denied: &[&str]) -> PermSet {
        PermSet::from_role(&role(true, &["KHACHHANG.THE.BAN"]), &[], &codes(denied))
    }

    fn perm_set_json(perms: &PermSet) -> String {
        serde_json::to_string(perms).unwrap()
    }

    #[test]
    fn staff_gets_the_codes_of_their_role() {
        assert_eq!(
            cashier_perms(&[], &[]).codes(),
            codes(&[BANHANG_MOBAN, BANHANG_XEM, DOANHTHU_XEM])
        );
    }

    #[test]
    fn extra_codes_are_added_and_denied_codes_removed() {
        let perms = cashier_perms(&[BANHANG_GIAMGIA], &[DOANHTHU_XEM]);
        assert!(perms.has(BANHANG_GIAMGIA));
        assert!(!perms.has(DOANHTHU_XEM));
        assert!(perms.has(BANHANG_MOBAN));
    }

    #[test]
    fn denied_wins_over_extra() {
        assert!(!cashier_perms(&[BANHANG_GIAMGIA], &[BANHANG_GIAMGIA]).has(BANHANG_GIAMGIA));
    }

    #[test]
    fn director_has_every_code_plus_the_codes_of_the_role() {
        let perms = director_perms(&[]);
        assert!(ALL_CODES.iter().all(|code| perms.has(code)));
        assert!(perms.has("KHACHHANG.THE.BAN"));
        assert_eq!(perms.codes().len(), ALL_CODES.len() + 1);
    }

    #[test]
    fn director_ignores_denied_codes() {
        assert!(director_perms(&[CAIDAT_PHANQUYEN]).has(CAIDAT_PHANQUYEN));
    }

    #[test]
    fn all_codes_are_distinct() {
        assert_eq!(
            ALL_CODES.iter().collect::<BTreeSet<_>>().len(),
            ALL_CODES.len()
        );
    }

    #[test]
    fn perm_set_serializes_as_a_sorted_list() {
        assert_eq!(
            perm_set_json(&cashier_perms(&[], &[])),
            "[\"BANHANG.MOBAN\",\"BANHANG.XEM\",\"DOANHTHU.XEM\"]"
        );
    }
}
