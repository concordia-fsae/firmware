/*
 * rust_decode_generated.rs
 * Generated Rust decode dispatch and network descriptors.
 */

<%!
def sanitize_ident(name):
    chars = []
    for ch in name:
        if ch.isalnum():
            chars.append(ch)
        else:
            chars.append("_")

    ident = "".join(chars).strip("_")
    if not ident:
        ident = "value"
    if ident[0].isdigit():
        ident = "_" + ident
    return ident


def rust_pascal(name):
    sanitized = sanitize_ident(name)
    parts = []
    current = ""
    for idx, ch in enumerate(sanitized):
        if ch == "_":
            if current:
                parts.append(current)
                current = ""
            continue
        if (
            current
            and ch.isupper()
            and (current[-1].islower() or (idx + 1 < len(sanitized) and sanitized[idx + 1].islower()))
        ):
            parts.append(current)
            current = ch
            continue
        current += ch

    if current:
        parts.append(current)

    if not parts:
        return "Value"
    return "".join(part[:1].upper() + part[1:] for part in parts)
%>
<%
bus_order = []
forward_routes = []

for node in nodes:
    for bus in node.on_buses:
        if bus not in bus_order:
            bus_order.append(bus)

    for route in getattr(node, "forwarding_routes", []):
        forwarded_messages = []
        seen_forwarded_ids = set()
        if route["policy"] == "all":
            for message in can_bus_defs[route["source_bus"]].messages.values():
                if route["source_bus"] not in message.source_buses or message.id in seen_forwarded_ids:
                    continue
                forwarded_messages.append({"name": message.name, "id": message.id})
                seen_forwarded_ids.add(message.id)
        else:
            for msg_name in route.get("bridged_messages", []):
                message = can_bus_defs[route["source_bus"]].messages[msg_name]
                if message.id in seen_forwarded_ids:
                    continue
                forwarded_messages.append({"name": message.name, "id": message.id})
                seen_forwarded_ids.add(message.id)
        forward_routes.append(
            {
                "source_bus": route["source_bus"],
                "source_variant": rust_pascal(route["source_bus"]),
                "dest_bus": route["dest_bus"],
                "dest_variant": rust_pascal(route["dest_bus"]),
                "policy": route["policy"],
                "forwarded_messages": forwarded_messages,
            }
        )
%>\
use crate::rust_model_generated::Bus;
use crate::yamcan::{
    ForwardMessage,
    ForwardPolicy,
    ForwardRoute,
};

%for route in forward_routes:
static ${sanitize_ident(route["source_bus"] + "_" + route["dest_bus"] + "_forwarded_messages").upper()}: &[ForwardMessage] = &[
%for message in route["forwarded_messages"]:
    ForwardMessage { id: ${message["id"]}u32, name: "${message["name"]}" },
%endfor
];
%endfor

static YAMCAN_FORWARD_ROUTES: &[ForwardRoute<Bus>] = &[
%for route in forward_routes:
    ForwardRoute {
        source_bus: Bus::${route["source_variant"]},
        dest_bus: Bus::${route["dest_variant"]},
        policy: ForwardPolicy::${"All" if route["policy"] == "all" else "Bridged"},
        forwarded_messages: ${sanitize_ident(route["source_bus"] + "_" + route["dest_bus"] + "_forwarded_messages").upper()},
    },
%endfor
];

pub mod rx_store {
    use crate::yamcan::CanFrame;

    unsafe extern "C" {
        fn CANRX_storeFrame(rx: *const CanFrame);
    }

    /// Submit this frame to the configured embedded RX store and its stream validation.
    ///
    /// # Safety
    /// The caller must serialize access to the selected store as required by YamcanConfig.
    pub unsafe fn store(frame: &CanFrame) {
        unsafe { CANRX_storeFrame(frame); }
    }
}

%for bus in bus_order:
const FORWARD_ROUTES_${sanitize_ident(bus).upper()}: &[ForwardRoute<Bus>] = &[
%for route in [route for route in forward_routes if route["source_bus"] == bus]:
    ForwardRoute {
        source_bus: Bus::${route["source_variant"]},
        dest_bus: Bus::${route["dest_variant"]},
        policy: ForwardPolicy::${"All" if route["policy"] == "all" else "Bridged"},
        forwarded_messages: ${sanitize_ident(route["source_bus"] + "_" + route["dest_bus"] + "_forwarded_messages").upper()},
    },
%endfor
];
%endfor

pub fn forward_routes_from_bus(bus: Bus) -> &'static [ForwardRoute<Bus>] {
    match bus {
%for bus in bus_order:
        Bus::${rust_pascal(bus)} => FORWARD_ROUTES_${sanitize_ident(bus).upper()},
%endfor
    }
}

pub fn forward_route_for_bus(bus: Bus) -> Option< &'static ForwardRoute<Bus>> {
    forward_routes_from_bus(bus).first()
}

pub fn forward_route_for_pair(source_bus: Bus, dest_bus: Bus) -> Option< &'static ForwardRoute<Bus>> {
    YAMCAN_FORWARD_ROUTES
        .iter()
        .find(|route| route.source_bus == source_bus && route.dest_bus == dest_bus)
}
