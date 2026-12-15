"""Emit DBC text from the resolved network's bus records."""

from __future__ import annotations

from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from codegen import DbcContext


def render_dbc(context: DbcContext) -> str:
    description = context["description"]
    message_comments = context["message_comments"]
    messages = context["messages"]
    node_comments = context["node_comments"]
    nodes = context["nodes"]
    signal_comments = context["signal_comments"]
    signal_values = context["signal_values"]
    value_tables = context["value_tables"]
    parts: list[str] = []
    write = parts.append
    write(f"""\

VERSION ""

NS_ :
	NS_DESC_
	CM_
	BA_DEF_
	BA_
	VAL_
	CAT_DEF_
	CAT_
	FILTER
	BA_DEF_DEF_
	EV_DATA_
	ENVVAR_DATA_
	SGTYPE_
	SGTYPE_VAL_
	BA_DEF_SGTYPE_
	BA_SGTYPE_
	SIG_TYPE_REF_
	VAL_TABLE_
	SIG_GROUP_
	SIG_VALTYPE_
	SIGTYPE_VALTYPE_
	BO_TX_BU_
	BA_DEF_REL_
	BA_REL_
	BA_DEF_DEF_REL_
	BU_SG_REL_
	BU_EV_REL_
	BU_BO_REL_
	SG_MUL_VAL_

BS_:

BU_: {nodes}

""")
    for name, values in value_tables:
        write(f"VAL_TABLE_ {name} {values};\n")
    write("\n")
    for message in messages:
        write(
            f'BO_ {message["id"]} {message["name"]}: {message["length"]} {message["sender"]}\n'
        )
        for signal in message["signals"]:
            write(
                f'   SG_ {signal["name"]} : {signal["start"]}|{signal["width"]}@{signal["endian"]}{signal["sign"]} ({signal["scale"]},{signal["offset"]}) [{signal["minimum"]}|{signal["maximum"]}] "{signal["unit"]}" {signal["receivers"]}\n'
            )
        write("\n")
    write(f"""\

CM_ "{description}";

""")
    for name, comment in node_comments:
        write(f'CM_ BU_ {name} "{comment}";\n')
    write("\n")
    for id, comment in message_comments:
        write(f'CM_ BO_ {id} "{comment}";\n')
    write("\n")
    for id, name, comment in signal_comments:
        write(f'CM_ SG_ {id} {name} "{comment}";\n')
    write("\n")
    write("\n" * context["message_count"])
    write("\n")
    for id, name, values in signal_values:
        write(f"VAL_ {id} {name} {values};\n")
    write("\n")
    return "".join(parts)
