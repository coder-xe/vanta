use crate::{error::HttpException, lifecycle::BoxFuture, pipeline::ExecutionContext};

/// Guard contract determining whether a request is allowed to proceed.
pub trait CanActivate: Send + Sync {
    fn can_activate<'a>(
        &'a self,
        ctx: &'a mut ExecutionContext,
    ) -> BoxFuture<'a, Result<bool, HttpException>>;
}
