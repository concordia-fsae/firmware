
<%include file="dbc_header.dbc"/>
BS_:

BU_: ${nodes}

%for name, values in value_tables:
VAL_TABLE_ ${name} ${values};
%endfor

%for message in messages:
BO_ ${message["id"]} ${message["name"]}: ${message["length"]} ${message["sender"]}
  %for signal in message["signals"]:
   SG_ ${signal["name"]} : ${signal["start"]}|${signal["width"]}@${signal["endian"]}${signal["sign"]} (${signal["scale"]},${signal["offset"]}) [${signal["minimum"]}|${signal["maximum"]}] "${signal["unit"]}" ${signal["receivers"]}
  %endfor

%endfor

CM_ "${description}";

%for name, comment in node_comments:
CM_ BU_ ${name} "${comment}";
%endfor

%for id, comment in message_comments:
CM_ BO_ ${id} "${comment}";
%endfor

%for id, name, comment in signal_comments:
CM_ SG_ ${id} ${name} "${comment}";
%endfor

%for cycle_time in cycle_times:

%endfor

%for id, name, values in signal_values:
VAL_ ${id} ${name} ${values};
%endfor

