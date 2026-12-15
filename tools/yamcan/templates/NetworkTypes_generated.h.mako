
/*
 * NetworkTypes_generated.h
 * Network message values, signal enums, and fault bit positions.
 */

#pragma once

#include "LIB_Types.h"

%if faults_received:

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/
  %for faults in faults_received:

    %for fault, index in faults:
#define FM_FAULT_${fault} ${index}
    %endfor
  %endfor
%endif

/******************************************************************************
 *                             T Y P E D E F S
 ******************************************************************************/

%if has_faults:

typedef enum
{
  %for fault, index in faults_sent:
    FM_FAULT_${fault} = ${index},
  %endfor
    FM_FAULT_COUNT = ${fault_count},
} FM_fault_E;
%endif
%for name, values in discrete_enums:

typedef enum
{
  %for label, value in values:
    ${label} = ${value}U,
  %endfor
} CAN_${name}_E;
%endfor

%for name, fields in tx_types:
typedef struct
{
  %for c_type, field in fields:
    ${c_type} ${field};
  %endfor
} ${name};

%endfor
