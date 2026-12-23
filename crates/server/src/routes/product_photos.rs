use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::IntoResponse;
use axum::routing::{get, put};
use axum::{Json, Router};
use bia_core::catalog::{MAX_PHOTO_BYTES, Product};
use bia_core::ids::Id;
use bia_core::perm;
use bia_core::sync::paths;
use serde::Deserialize;

use super::admin_edit::{AdminCaller, Change, find_or_not_found};
use crate::app::{AppState, run_to_completion};
use crate::auth::CurrentStaff;
use crate::catalog_change::{CatalogOutcome, commit_catalog_change, commit_catalog_outcome};
use crate::error::{ApiError, ApiResult};
use crate::product_photo;
use crate::store::audit::{actions, tables};
use crate::store::catalog;
use crate::store::product_photos::{self, ProductPhoto};

const JPEG_MIME: &str = "image/jpeg";
const CACHE_FOREVER: &str = "private, max-age=31536000, immutable";
const CACHE_AFTER_CHECK: &str = "private, no-cache";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            paths::ADMIN_PRODUCT_PHOTO,
            put(put_photo)
                .delete(delete_photo)
                .layer(DefaultBodyLimit::max(MAX_PHOTO_BYTES)),
        )
        .route(paths::PRODUCT_PHOTO, get(get_photo))
}

#[derive(Deserialize)]
struct PhotoQuery {
    v: Option<String>,
}

async fn put_photo(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(product_id): Path<Id>,
    uploaded: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Product>> {
    actor.require(perm::THUCDON_SANPHAM_SUA)?;
    let uploaded = uploaded.map_err(describe_upload_problem)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(change_photo(state, caller, product_id, uploaded))
        .await
        .map(Json)
}

async fn delete_photo(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(product_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(perm::THUCDON_SANPHAM_SUA)?;
    let caller = AdminCaller::new(&actor, client);
    run_to_completion(remove_photo(state, caller, product_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_photo(
    _staff: CurrentStaff,
    State(state): State<AppState>,
    Path(product_id): Path<Id>,
    Query(query): Query<PhotoQuery>,
) -> ApiResult<impl IntoResponse> {
    let found = state
        .db
        .call(move |conn| product_photos::find(conn, &product_id))
        .await?;
    let photo = find_or_not_found(found, "ảnh món")?;
    let cache_control = if query.v.as_ref() == Some(&photo.key) {
        CACHE_FOREVER
    } else {
        CACHE_AFTER_CHECK
    };
    Ok((
        [(CONTENT_TYPE, JPEG_MIME), (CACHE_CONTROL, cache_control)],
        photo.jpeg,
    ))
}

fn describe_upload_problem(rejection: BytesRejection) -> ApiError {
    if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        product_photo::too_large()
    } else {
        ApiError::invalid_input("Không nhận được ảnh, vui lòng thử lại")
    }
}

async fn change_photo(
    state: AppState,
    caller: AdminCaller,
    product_id: Id,
    uploaded: Bytes,
) -> ApiResult<Product> {
    let searched_id = product_id.clone();
    state
        .db
        .call(move |conn| find_or_not_found(catalog::find_product(conn, &searched_id)?, "món"))
        .await?;
    let jpeg = tokio::task::spawn_blocking(move || product_photo::shrink_to_jpeg(&uploaded))
        .await
        .map_err(ApiError::internal)??;
    commit_catalog_change(&state, move |tx| {
        let current = find_or_not_found(catalog::find_product(tx, &product_id)?, "món")?;
        let photo = ProductPhoto {
            key: Id::new_v7().to_string(),
            jpeg,
        };
        product_photos::save(tx, &product_id, &photo)?;
        caller.record(
            tx,
            Change {
                action: actions::DATA_EDIT,
                table_name: tables::PRODUCTS,
                record_id: product_id.to_string(),
                description: format!("Đổi ảnh món {}", current.name),
            },
        )?;
        Ok(Product {
            photo: Some(photo.key),
            ..current
        })
    })
    .await
}

async fn remove_photo(state: AppState, caller: AdminCaller, product_id: Id) -> ApiResult<()> {
    commit_catalog_outcome(&state, move |tx| {
        let current = find_or_not_found(catalog::find_product(tx, &product_id)?, "món")?;
        if current.photo.is_none() {
            return Ok(CatalogOutcome::Unchanged(()));
        }
        product_photos::delete(tx, &product_id)?;
        caller.record(
            tx,
            Change {
                action: actions::DATA_EDIT,
                table_name: tables::PRODUCTS,
                record_id: product_id.to_string(),
                description: format!("Xóa ảnh món {}", current.name),
            },
        )?;
        Ok(CatalogOutcome::Changed(()))
    })
    .await
}
