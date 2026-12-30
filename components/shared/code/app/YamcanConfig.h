/*
 * YamcanConfig.h
 * Project-specific configuration for yamcan-generated code.
 */

#pragma once

#include "HW_can.h"
#include "rtos.h"
#include "YamcanTypes.h"

// Select when application signals are decoded.
#define YAMCAN_RX_DECODE_MODE              YAMCAN_RX_DECODE_LAZY

#define YAMCAN_TX_SUBMIT                   HW_CAN_sendMsg

#define YAMCAN_PREEMPT_DISABLE()           RTOS_enterCritical()
#define YAMCAN_PREEMPT_ENABLE(previous)    RTOS_exitCritical(previous)

#ifndef YAMCAN_TIME_BASE_NS
# define YAMCAN_TIME_BASE_NS               0
#endif

#ifndef YAMCAN_GET_TIME_RAW
# define YAMCAN_GET_TIME_RAW()    (CANIO_getTimeMs())
#endif

#if YAMCAN_TIME_BASE_NS
# define YAMCAN_GET_TIME_MS()    ((uint32_t)(YAMCAN_GET_TIME_RAW() / 1000000U))
#else
# define YAMCAN_GET_TIME_MS()    ((uint32_t)(YAMCAN_GET_TIME_RAW()))
#endif
