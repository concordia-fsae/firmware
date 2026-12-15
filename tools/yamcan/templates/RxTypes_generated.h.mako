/*
 * RxTypes_generated.h
 * Decoded frame values and accepted message snapshots for this receiver.
 */

#pragma once

#include "YamcanNetwork.h"

%for bus in rx_codec_buses:
  %for name, members in bus["layouts"]:
typedef struct
{
    %for c_type, member in members:
    ${c_type} ${member};
    %endfor
} ${name};

  %endfor
%endfor
