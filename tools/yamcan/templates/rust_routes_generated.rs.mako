/*
 * rust_routes_generated.rs
 * Generated forwarding routes for the configured node.
 */

use crate::forward::ForwardRoute;
%if forward_routes:
use crate::forward::ForwardPolicy;
use crate::rust_model_generated::Bus;
%endif

pub(crate) static ROUTES: &[ForwardRoute] = &[
%for route in forward_routes:
    ForwardRoute {
        source_bus: Bus::${route["source_variant"]},
        dest_bus: Bus::${route["dest_variant"]},
        policy: ForwardPolicy::${"Bridged" if route["policy"] == "bridged" else "All"},
        bridged_ids: &[${", ".join(str(id) for id in route["bridged_ids"])}],
    },
%endfor
];
