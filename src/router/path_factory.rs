use crate::app::config::VersioningType;

/// Normalizes global prefix, URI version prefix, controller prefix, and method route paths for Axum.
pub struct RoutePathFactory;

impl RoutePathFactory {
    /// Combines global prefix (if not excluded), URI version (if enabled), controller prefix, and method path.
    /// Also translates `:param` segments into Axum 0.8 `{param}` syntax.
    pub fn build(
        global_prefix: &str,
        excludes: &[String],
        versioning: Option<&VersioningType>,
        controller_version: Option<&str>,
        route_version: Option<&str>,
        controller_prefix: &str,
        method_path: &str,
    ) -> (String, String) {
        let base_path = Self::join_segments(&[controller_prefix, method_path]);
        let is_excluded = excludes
            .iter()
            .any(|ex| Self::matches_pattern(&base_path, ex));

        let version_segment = versioning.and_then(|v| match v {
            VersioningType::Uri {
                default_version,
                prefix,
            } => {
                let active = route_version
                    .or(controller_version)
                    .or(default_version.as_deref());
                active.map(|ver| format!("{prefix}{ver}"))
            }
            VersioningType::Header { .. } | VersioningType::MediaType { .. } => None,
        });

        let mut segments: Vec<&str> = Vec::new();
        if !global_prefix.trim_matches('/').is_empty() && !is_excluded {
            segments.push(global_prefix);
        }
        if let Some(ref v_seg) = version_segment {
            segments.push(v_seg.as_str());
        }
        segments.push(&base_path);

        let full_path = Self::join_segments(&segments);
        (Self::to_axum_params(&full_path), base_path)
    }

    pub fn join_segments(segments: &[&str]) -> String {
        let mut parts: Vec<String> = Vec::new();
        for seg in segments {
            for part in seg.split('/') {
                let trimmed = part.trim();
                if !trimmed.is_empty() {
                    parts.push(trimmed.to_string());
                }
            }
        }
        if parts.is_empty() {
            "/".to_string()
        } else {
            format!("/{}", parts.join("/"))
        }
    }

    pub fn to_axum_params(path: &str) -> String {
        if path == "/" {
            return "/".to_string();
        }
        let converted: Vec<String> = path
            .split('/')
            .filter(|s| !s.is_empty())
            .map(|seg| {
                if let Some(name) = seg.strip_prefix(':') {
                    format!("{{{name}}}")
                } else {
                    seg.to_string()
                }
            })
            .collect();
        format!("/{}", converted.join("/"))
    }

    pub fn matches_pattern(path: &str, pattern: &str) -> bool {
        let norm_path = Self::join_segments(&[path]);
        let norm_pat = Self::join_segments(&[pattern]);
        if norm_pat == "/*" || norm_pat == "/{*rest}" || pattern == "*" {
            return true;
        }
        if norm_path == norm_pat {
            return true;
        }
        norm_path.starts_with(&format!("{norm_pat}/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_prefixed_versioned_axum_paths_and_honors_excludes() {
        let versioning = VersioningType::uri();
        let excludes = vec!["/health".to_string()];

        let (full, base) = RoutePathFactory::build(
            "api",
            &excludes,
            Some(&versioning),
            Some("1"),
            None,
            "/users",
            "/:id",
        );
        assert_eq!(full, "/api/v1/users/{id}");
        assert_eq!(base, "/users/:id");

        let (health_full, _) = RoutePathFactory::build(
            "api",
            &excludes,
            Some(&versioning),
            None,
            None,
            "/health",
            "/",
        );
        assert_eq!(health_full, "/health");
    }
}
