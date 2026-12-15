/*
 * TemporaryStubbing.h
 * Default transmit predicates
 */


#include "YamcanTx.h"

/*******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

%for bus in tx_buses:
  %for message in bus["messages"]:

#ifndef transmit_${message["name"]}
#define transmit_${message["name"]} true
#endif
  %endfor
%endfor
