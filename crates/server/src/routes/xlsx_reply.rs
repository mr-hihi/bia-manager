use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};

const XLSX_MIME: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

pub fn reply_with_xlsx(file_name: &str, workbook: Vec<u8>) -> Response {
    (
        [
            (CONTENT_TYPE, XLSX_MIME.to_owned()),
            (
                CONTENT_DISPOSITION,
                format!("attachment; filename=\"{file_name}\""),
            ),
        ],
        workbook,
    )
        .into_response()
}
