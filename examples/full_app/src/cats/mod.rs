pub mod controller;
pub mod dto;
pub mod entity;
pub mod service;

use vanta::prelude::*;

use crate::common::guards::RolesGuard;
use crate::common::middleware::RequestMarkerMiddleware;

use controller::CatsController;
use service::CatsService;

#[module(
    providers = [CatsService, RolesGuard, RequestMarkerMiddleware],
    controllers = [CatsController],
    exports = [CatsService],
    configure,
)]
pub struct CatsModule;

impl CatsModule {
    pub fn configure(consumer: &mut MiddlewareConsumer) {
        consumer
            .apply_provider::<RequestMarkerMiddleware>()
            .for_controller::<CatsController>();
    }
}
