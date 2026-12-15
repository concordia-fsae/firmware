//! Render the configured forwarding routes.

use std::fmt::Write as _;

use crate::codegen::pascal;
use crate::network_model::Route;
use crate::rust::render::Routes;

impl Routes {
    pub(super) fn render_header(routes: &[Route], output: &mut String) {
        let forward_routes = routes;
        output.push_str(
            r#"/*
 * rust_routes_generated.rs
 * Generated forwarding routes for the configured node.
 */

use crate::forward::ForwardRoute;
"#,
        );
        if !forward_routes.is_empty() {
            output.push_str(
                r#"use crate::forward::ForwardPolicy;
use crate::rust_model_generated::Bus;
"#,
            );
        }
    }

    pub(super) fn render_table(routes: &[Route], output: &mut String) {
        let forward_routes = routes;
        output.push_str(
            r#"
pub(crate) static ROUTES: &[ForwardRoute] = &[
"#,
        );
        for route in forward_routes.iter() {
            write!(
                output,
                r#"    ForwardRoute {{
        source_bus: Bus::{},
        dest_bus: Bus::{},
        policy: ForwardPolicy::{},
        bridged_ids: &[{}],
    }},
"#,
                pascal(&route.source),
                pascal(&route.destination),
                route_policy(route),
                route
                    .bridged_ids
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
            .unwrap();
        }
        output.push_str(
            r#"];
"#,
        );
    }
}

fn route_policy(route: &Route) -> &'static str {
    if route.policy == "bridged" {
        "Bridged"
    } else {
        "All"
    }
}
