#pragma once

#include "LIB_Types.h"

typedef enum
{
    CANRX_MESSAGE_SNA = 0U,
    CANRX_MESSAGE_VALID,
    CANRX_MESSAGE_MIA,
} CANRX_MESSAGE_health_E;

typedef enum
{
    CAN_BUS_VEH = 0U,
    VEH         = CAN_BUS_VEH,
    CAN_BUS_COUNT,
} CAN_bus_E;

typedef enum
{
    VCPDU_lon,
    VCREAR_brakePressure,
} CAN_signal_E;

typedef enum
{
    CAN_DIGITALSTATUS_SNA = 0U,
    CAN_DIGITALSTATUS_OFF,
    CAN_DIGITALSTATUS_ON,
} CAN_digitalStatus_E;

typedef enum
{
    CAN_TORQUEMANAGERSTATE_SNA = 0U,
    CAN_TORQUEMANAGERSTATE_INACTIVE,
    CAN_TORQUEMANAGERSTATE_ACTIVE,
} CAN_torqueManagerState_E;

typedef enum
{
    CAN_GEAR_SNA = 0U,
    CAN_GEAR_FORWARD,
    CAN_GEAR_REVERSE,
} CAN_gear_E;

typedef enum
{
    CAN_RACEMODE_PIT = 0U,
    CAN_RACEMODE_RACE,
} CAN_raceMode_E;

typedef enum
{
    CAN_LAUNCHCONTROLSTATE_SNA = 0U,
    CAN_LAUNCHCONTROLSTATE_INACTIVE,
    CAN_LAUNCHCONTROLSTATE_HOLDING,
    CAN_LAUNCHCONTROLSTATE_SETTLING,
    CAN_LAUNCHCONTROLSTATE_PRELOAD,
    CAN_LAUNCHCONTROLSTATE_LAUNCH,
    CAN_LAUNCHCONTROLSTATE_REJECTED,
    CAN_LAUNCHCONTROLSTATE_ERROR,
} CAN_launchControlState_E;

typedef enum
{
    CAN_TRACTIONCONTROLSTATE_SNA = 0U,
    CAN_TRACTIONCONTROLSTATE_INACTIVE,
    CAN_TRACTIONCONTROLSTATE_ACTIVE,
    CAN_TRACTIONCONTROLSTATE_FAULT_SENSOR,
    CAN_TRACTIONCONTROLSTATE_ERROR,
    CAN_TRACTIONCONTROLSTATE_LOCKOUT,
} CAN_tractionControlState_E;

typedef enum
{
    CAN_TCMAPPING_SNA = 0U,
    CAN_TCMAPPING_CUSTOM,
    CAN_TCMAPPING_MAP_100NM,
    CAN_TCMAPPING_MAP_150NM,
} CAN_tcMapping_E;

typedef enum
{
    CAN_APPSSTATE_SNA = 0U,
} CAN_appsState_E;

typedef enum
{
    CAN_BPPCSTATE_SNA = 0U,
} CAN_bppcState_E;

typedef enum
{
    CAN_SLEEPFOLLOWERSTATE_SNA = 0U,
} CAN_sleepFollowerState_E;

typedef enum
{
    FM_FAULT_VCFRONT_GEARCHANGEREJECTED = 0U,
    FM_FAULT_VCFRONT_LAUNCHREJECTED,
    FM_FAULT_COUNT,
} FM_fault_E;

typedef enum
{
    VCREAR_faults = 0U,
} CAN_message_E;

#define FM_FAULT_VCREAR_MCCALIBRATINGRESOLVER    0U

typedef struct
{
    uint16_t u16[4U];
} CANRX_rawMessage_S;

CANRX_MESSAGE_health_E CANRX_get_signal(CAN_bus_E bus, CAN_signal_E signal, void* value);
CANRX_rawMessage_S*    CANRX_get_rawMessage(CAN_bus_E bus, CAN_message_E message);


typedef struct
{
    CAN_digitalStatus_E SWS_requestTcTireModelLimit;
    CAN_digitalStatus_E SWS_requestReverse;
    CAN_digitalStatus_E SWS_requestRaceMode;
    CAN_digitalStatus_E SWS_requestTorqueInc;
    CAN_digitalStatus_E SWS_requestTorqueDec;
    CAN_digitalStatus_E SWS_requestLaunchControl;
    CAN_digitalStatus_E SWS_requestTractionControl;
    CAN_digitalStatus_E SWS_requestRegenEnabled;
    CAN_digitalStatus_E SWS_requestSlipInc;
    CAN_digitalStatus_E SWS_requestSlipDec;
    CAN_digitalStatus_E SWS_requestPreloadTorqueInc;
    CAN_digitalStatus_E SWS_requestPreloadTorqueDec;
} CANRX_VEH_SWS_driverRequest_values_S;

CANRX_MESSAGE_health_E stubMessage_SWS_driverRequest(CANRX_VEH_SWS_driverRequest_values_S* message);

typedef struct
{
    CAN_digitalStatus_E SWS_requestTcKpInc;
    CAN_digitalStatus_E SWS_requestTcKpDec;
    CAN_digitalStatus_E SWS_requestTcKiInc;
    CAN_digitalStatus_E SWS_requestTcKiDec;
    CAN_digitalStatus_E SWS_requestTcKdInc;
    CAN_digitalStatus_E SWS_requestTcKdDec;
    CAN_digitalStatus_E SWS_requestTcMaxLimInc;
    CAN_digitalStatus_E SWS_requestTcMaxLimDec;
    CAN_digitalStatus_E SWS_requestTcILimInc;
    CAN_digitalStatus_E SWS_requestTcILimDec;
    CAN_digitalStatus_E SWS_requestTcTLeakMsInc;
    CAN_digitalStatus_E SWS_requestTcTLeakMsDec;
    CAN_digitalStatus_E SWS_requestTcMappingInc;
    CAN_digitalStatus_E SWS_requestTcMappingDec;
} CANRX_VEH_SWS_driverParamRequest_values_S;

CANRX_MESSAGE_health_E stubMessage_SWS_driverParamRequest(CANRX_VEH_SWS_driverParamRequest_values_S* message);

#define CANRX_get_message(bus, message, val)    stubMessage_ ## message(val)
