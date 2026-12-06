use std::sync::Arc;

use axum::{Json, http::StatusCode, response::Response};
use serde_json::json;
use vanta::prelude::*;

use crate::common::filters::HttpExceptionFilter;
use crate::common::guards::RolesGuard;

use super::dto::{CreateCatDto, UpdateCatDto};
use super::entity::Cat;
use super::service::CatsService;

#[controller("/cats")]
#[api_tags("cats")]
#[use_guard_providers(RolesGuard)]
#[use_filters(HttpExceptionFilter)]
pub struct CatsController {
    cats_service: Arc<CatsService>,
}

#[routes]
impl CatsController {
    #[get("/")]
    #[api_operation(summary = "List all cats", description = "Returns all cats currently stored.")]
    #[api_response(status = 200, description = "List of cats")]
    async fn find_all(&self) -> Json<Vec<Cat>> {
        Json(self.cats_service.find_all().await)
    }

    #[get("/events/stream")]
    async fn stream(&self) -> Response {
        sse_events(vec![
            (Some("connected".to_string()), json!({ "ok": true })),
            (Some("ready".to_string()), json!({ "topic": "cats" })),
        ])
    }

    #[get("/:id")]
    #[api_operation(summary = "Get a cat by ID")]
    #[api_param(name = "id", description = "Numeric cat ID", required = true)]
    #[api_response(status = 200, description = "The matching cat")]
    #[api_response(status = 404, description = "Cat not found")]
    #[use_pipes(ParseIntPipe)]
    async fn find_one(&self, #[param("id")] id: u64) -> Result<Json<Cat>, HttpException> {
        self.cats_service
            .find_one(id)
            .await
            .map(Json)
            .ok_or_else(|| HttpException::not_found(format!("Cat {id} not found")))
    }

    #[post("/")]
    #[api_operation(summary = "Create a cat")]
    #[api_body(description = "Cat creation payload", required = true)]
    #[api_response(status = 201, description = "Cat created")]
    #[use_pipes(ValidationPipe::new().for_dto::<CreateCatDto>().whitelist(["name", "age", "breed", "owner_email", "tags", "collar"]).forbid_non_whitelisted())]
    async fn create(
        &self,
        #[body] dto: CreateCatDto,
    ) -> Result<(StatusCode, Json<Cat>), HttpException> {
        let cat = self.cats_service.create(dto).await?;
        Ok((StatusCode::CREATED, Json(cat)))
    }

    #[put("/:id")]
    #[roles("admin")]
    #[use_pipes(ParseIntPipe)]
    async fn update(
        &self,
        #[param("id")] id: u64,
        #[body] dto: UpdateCatDto,
    ) -> Result<Json<Cat>, HttpException> {
        self.cats_service
            .update(id, dto)
            .await
            .map(Json)
            .ok_or_else(|| HttpException::not_found(format!("Cat {id} not found")))
    }

    #[delete("/:id")]
    #[roles("admin")]
    #[use_pipes(ParseIntPipe)]
    async fn remove(&self, #[param("id")] id: u64) -> Result<Json<serde_json::Value>, HttpException> {
        if self.cats_service.remove(id).await {
            Ok(Json(json!({ "deleted": true, "id": id })))
        } else {
            Err(HttpException::not_found(format!("Cat {id} not found")))
        }
    }

    #[post("/:id/avatar")]
    #[use_pipes(ParseIntPipe)]
    async fn upload_avatar(
        &self,
        #[param("id")] id: u64,
        #[body] body: serde_json::Value,
    ) -> Result<Json<serde_json::Value>, HttpException> {
        let content = body
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("cat-avatar")
            .as_bytes()
            .to_vec();
        let bytes = self.cats_service.save_avatar(id, content).await?;
        Ok(Json(json!({ "storedBytes": bytes })))
    }

    #[get("/:id/avatar")]
    #[use_pipes(ParseIntPipe)]
    async fn get_avatar(&self, #[param("id")] id: u64) -> Result<String, HttpException> {
        let bytes = self.cats_service.get_avatar(id).await?;
        Ok(String::from_utf8_lossy(&bytes).to_string())
    }
}
