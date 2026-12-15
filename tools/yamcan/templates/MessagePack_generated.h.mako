/* Stateless encoders for network message values. */
#pragma once

#include "YamcanNetwork.h"

%for encoder in tx_encoders:
void ${encoder.symbol}(${encoder.args});

%endfor
