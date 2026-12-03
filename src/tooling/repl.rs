use crate::{
    app::VantaApplicationContext,
    tooling::{discovery::DiscoveryService, inspector::GraphInspector},
};
use std::io::{self, BufRead, Write};

/// Interactive inspection REPL for modules, providers, controllers, and routes.
pub struct Repl;

impl Repl {
    /// Evaluates a single REPL command against `ctx` and returns formatted output.
    pub fn eval(ctx: &VantaApplicationContext, command: &str) -> String {
        let cmd = command.trim();
        let container = ctx.container();
        match cmd {
            "" => String::new(),
            "help" => [
                "Available vanta REPL commands:",
                "  modules      - List registered modules and topological distances",
                "  providers    - List registered providers and scopes",
                "  controllers  - List registered controllers",
                "  routes       - List resolved HTTP routes",
                "  graph        - Print JSON dependency & route graph",
                "  help         - Show this help",
                "  exit         - Quit the REPL",
            ]
            .join("\n"),
            "modules" => {
                let disc = DiscoveryService::new(container.clone());
                disc.get_modules()
                    .into_iter()
                    .map(|m| {
                        format!(
                            "{} (global={}, distance={}, providers={}, controllers={})",
                            m.name, m.is_global, m.distance, m.provider_count, m.controller_count
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            "providers" => {
                let disc = DiscoveryService::new(container.clone());
                disc.get_providers()
                    .into_iter()
                    .map(|p| format!("[{}] {} ({})", p.module_name, p.name, p.scope))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            "controllers" => {
                let disc = DiscoveryService::new(container.clone());
                disc.get_controllers()
                    .into_iter()
                    .map(|c| format!("[{}] {}", c.module_name, c.name))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            "routes" => {
                let graph = GraphInspector::inspect(container);
                graph
                    .routes
                    .into_iter()
                    .map(|r| format!("{} {} -> {}::{}", r.method, r.path, r.controller, r.handler))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            "graph" => {
                let graph = GraphInspector::inspect(container);
                serde_json::to_string_pretty(&graph).unwrap_or_else(|e| format!("Error: {e}"))
            }
            other => format!("Unknown command '{other}'. Type 'help' for available commands."),
        }
    }

    /// Runs the interactive stdin/stdout REPL loop until `exit` or EOF.
    pub fn run(ctx: &VantaApplicationContext) -> io::Result<()> {
        let stdin = io::stdin();
        let mut stdout = io::stdout();
        println!("vanta REPL ready. Type 'help' for commands.");
        for line in stdin.lock().lines() {
            let line = line?;
            if line.trim() == "exit" {
                break;
            }
            let out = Self::eval(ctx, &line);
            if !out.is_empty() {
                writeln!(stdout, "{out}")?;
            }
            write!(stdout, "> ")?;
            stdout.flush()?;
        }
        Ok(())
    }
}
