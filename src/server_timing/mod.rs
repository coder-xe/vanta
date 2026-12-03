//! `Server-Timing` HTTP header builder for `vanta`.

use std::time::Duration;

/// A single `Server-Timing` metric entry.
#[derive(Debug, Clone)]
pub struct ServerTimingEntry {
    /// Metric name (e.g. `"db"`, `"cache"`).
    pub name: String,
    /// Optional duration.
    pub duration: Option<Duration>,
    /// Optional human-readable description.
    pub description: Option<String>,
}

/// Collects timing entries and formats a standard `Server-Timing` header value.
#[derive(Debug, Default, Clone)]
pub struct ServerTiming {
    entries: Vec<ServerTimingEntry>,
}

impl ServerTiming {
    /// Creates an empty [`ServerTiming`] collector.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a timing metric.
    pub fn record(
        &mut self,
        name: impl Into<String>,
        duration: Option<Duration>,
        description: Option<String>,
    ) {
        self.entries.push(ServerTimingEntry {
            name: name.into(),
            duration,
            description,
        });
    }

    /// Formats all recorded entries into a `Server-Timing` header string.
    pub fn to_header_value(&self) -> String {
        self.entries
            .iter()
            .map(|entry| {
                let mut parts = vec![entry.name.clone()];
                if let Some(dur) = entry.duration {
                    parts.push(format!("dur={:.2}", dur.as_secs_f64() * 1000.0));
                }
                if let Some(desc) = &entry.description {
                    parts.push(format!("desc=\"{}\"", desc.replace('"', "\\\"")));
                }
                parts.join(";")
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}
