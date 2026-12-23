use bia_core::state::OpError;
use bia_core::sync::reasons;

fn describe_op_error(error: OpError) -> &'static str {
    match error {
        OpError::UnknownSession => "Không tìm thấy phiên chơi",
        OpError::UnknownSegment => "Không tìm thấy lượt giờ",
        OpError::UnknownLine => "Không tìm thấy dòng đồ",
        OpError::BadQuantity => "Số lượng không hợp lệ",
        OpError::BadTime => "Giờ không hợp lệ",
        OpError::AlreadyBilled => "Lượt giờ đã tính tiền",
        OpError::MissingReason => "Thiếu lý do",
        OpError::MissingRate => "Thiếu bảng giá của bàn mới",
        OpError::UnknownBill => "Không tìm thấy hóa đơn",
        OpError::AlreadyCancelled => "Hóa đơn đã bị hủy",
        OpError::UnknownBooking => "Không tìm thấy lượt đặt bàn",
        OpError::MissingName => "Thiếu tên khách",
        OpError::NoteTooLong => "Ghi chú món quá dài",
    }
}

pub fn describe_rejection(reason: &str) -> String {
    if let Some(code) = reason.strip_prefix(reasons::MISSING_PERMISSION) {
        return format!("Thiếu quyền {}", code.trim());
    }
    if reason.starts_with(reasons::UNKNOWN_STAFF) {
        return String::from("Nhân viên không tồn tại hoặc đã bị khóa");
    }
    if reason.starts_with(reasons::UNREADABLE_OP) {
        return String::from("Máy chủ không đọc được thao tác (ứng dụng trên máy này đã cũ?)");
    }
    [
        OpError::UnknownSession,
        OpError::UnknownSegment,
        OpError::UnknownLine,
        OpError::BadQuantity,
        OpError::BadTime,
        OpError::AlreadyBilled,
        OpError::MissingReason,
        OpError::MissingRate,
        OpError::UnknownBill,
        OpError::AlreadyCancelled,
        OpError::UnknownBooking,
        OpError::MissingName,
        OpError::NoteTooLong,
    ]
    .into_iter()
    .find(|error| error.to_string() == reason)
    .map_or_else(
        || reason.to_owned(),
        |error| describe_op_error(error).to_owned(),
    )
}

pub fn describe_refused_action(reason: Option<&str>) -> String {
    let reason = reason.unwrap_or_default();
    if reason.starts_with(reasons::MISSING_PERMISSION) {
        return String::from("Bạn không có quyền thực hiện thao tác này");
    }
    format!("Thao tác bị từ chối: {}", describe_rejection(reason))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_action_says_why_in_vietnamese() {
        assert_eq!(
            [
                Some("missing permission BANHANG.TAMDUNG"),
                Some("unknown session")
            ]
            .map(describe_refused_action),
            [
                "Bạn không có quyền thực hiện thao tác này",
                "Thao tác bị từ chối: Không tìm thấy phiên chơi"
            ]
        );
    }
}
