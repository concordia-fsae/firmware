/*
 * NetworkDefines_generated.h
 * Node specific Network deifnitions
 */

 #pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanTypes.h"

/*****************************************************V*************************
 *                              D E F I N E S
 ******************************************************************************/

// Network Properties
%if duplicate_group:
typedef enum
{
  %for node in duplicates:
    CAN_DUPLICATENODE_${node},
  %endfor
    CAN_DUPLICATENODE_${duplicate_group}_COUNT,
} CAN_DUPLICATENODE_${duplicate_group}_E;
%endif

// Node Properties
%if node_offset is not None:
#define CAN_NODE_OFFSET ${node_offset}
%endif
typedef enum
{
%for bus in buses:
    CAN_BUS_${bus["name"]},
%endfor
    CAN_BUS_COUNT,
} CAN_bus_E;

static const CAN_busConfig_T CAN_busConfig[CAN_BUS_COUNT] = {
%for bus in buses:
  %if bus["baudrate"] is None:
    [CAN_BUS_${bus["name"]}] = { },
  %else:
    [CAN_BUS_${bus["name"]}] = { .baudrate = ${bus["baudrate"]}, },
  %endif
%endfor
};
%for bus in buses:

// ${bus["name"]}
// Transmission ID's
  %for id_name, name, id, crc in bus["tx"]:
#define CAN_${bus["name"]}_${id_name}_ID ${id}U
#define CAN_${bus["name"]}_${name}_CRC ${crc}U
  %endfor
// Reception ID's
  %for name, id, crc in bus["rx"]:
#define CAN_${bus["name"]}_${name}_ID ${id}U
#define CAN_${bus["name"]}_${name}_CRC ${crc}U
  %endfor
%endfor
