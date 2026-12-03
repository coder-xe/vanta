use vanta::prelude::*;

/// Role-based authorization guard reading `#[roles(...)]` metadata via [`Reflector`].
#[derive(Injectable, Default, Clone, Copy)]
pub struct RolesGuard;

impl CanActivate for RolesGuard {
    fn can_activate<'a>(
        &'a self,
        ctx: &'a mut ExecutionContext,
    ) -> BoxFuture<'a, Result<bool, HttpException>> {
        Box::pin(async move {
            let Some(required_roles) = Reflector::get_all_and_override::<Vec<String>>("roles", ctx)
            else {
                return Ok(true);
            };
            if required_roles.is_empty() {
                return Ok(true);
            }

            let caller_role = ctx
                .headers
                .get("x-role")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");

            if required_roles.iter().any(|r| r == caller_role) {
                Ok(true)
            } else {
                Err(HttpException::forbidden(format!(
                    "Missing required role ({})",
                    required_roles.join(", ")
                )))
            }
        })
    }
}
