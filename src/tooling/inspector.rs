use crate::{di::VantaContainer, router::RoutePathFactory};
use serde::Serialize;

/// Node describing a module and its connections in the inspected dependency graph.
#[derive(Debug, Clone, Serialize)]
pub struct GraphModuleNode {
    pub name: &'static str,
    pub is_global: bool,
    pub distance: usize,
    pub imports: Vec<&'static str>,
    pub providers: Vec<&'static str>,
    pub controllers: Vec<&'static str>,
}

/// Node describing an exposed HTTP endpoint in the inspected graph.
#[derive(Debug, Clone, Serialize)]
pub struct GraphRouteNode {
    pub module: &'static str,
    pub controller: &'static str,
    pub method: String,
    pub path: String,
    pub handler: &'static str,
    pub version: Option<String>,
}

/// Serializable dependency and routing graph.
#[derive(Debug, Clone, Serialize)]
pub struct DependencyGraph {
    pub modules: Vec<GraphModuleNode>,
    pub routes: Vec<GraphRouteNode>,
}

/// Inspects `VantaContainer` to produce a `DependencyGraph`.
pub struct GraphInspector;

impl GraphInspector {
    pub fn inspect(container: &VantaContainer) -> DependencyGraph {
        let config = container.application_config();
        let global_prefix = config.get_global_prefix();
        let excludes = config.get_global_prefix_excludes();
        let versioning = config.get_versioning();

        let modules_ordered = container.get_modules_ordered();
        let mut modules = Vec::with_capacity(modules_ordered.len());
        let mut routes = Vec::new();

        for module in &modules_ordered {
            let import_names = module
                .imports()
                .iter()
                .filter_map(|tok| container.get_module(tok).map(|m| m.name))
                .collect();

            let providers = module
                .providers_ordered()
                .into_iter()
                .map(|w| w.name)
                .collect();

            let controllers = module.controllers().into_iter().map(|w| w.name).collect();

            modules.push(GraphModuleNode {
                name: module.name,
                is_global: module.is_global,
                distance: module.distance(),
                imports: import_names,
                providers,
                controllers,
            });

            for reg in module.controller_registrations() {
                if let Some(ctrl_wrapper) = module.get_controller(&reg.type_id)
                    && let Some(inst) = ctrl_wrapper.get_static_instance()
                {
                    for r in (reg.build_routes)(inst) {
                        let (full_path, _) = RoutePathFactory::build(
                            &global_prefix,
                            &excludes,
                            versioning.as_ref(),
                            reg.version.as_deref(),
                            r.version.as_deref(),
                            &reg.prefix,
                            &r.path,
                        );
                        let effective_version = r.version.or_else(|| reg.version.clone());
                        routes.push(GraphRouteNode {
                            module: module.name,
                            controller: reg.name,
                            method: format!("{:?}", r.method).to_uppercase(),
                            path: full_path,
                            handler: r.handler_name,
                            version: effective_version,
                        });
                    }
                }
            }
        }

        DependencyGraph { modules, routes }
    }
}
