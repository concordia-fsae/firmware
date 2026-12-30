/**
 * RX_config* CAN.h
 * Header file for CANRX configuration
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

// imports for timebase
#include "HW_tim.h"

// imports for data access
#include "app_faultManager.h"
#include "app_vehicleSpeed.h"
#include "brakeLight.h"
#include "brakePressure.h"
#include "brakeTemp.h"
#include "drv_inputAD.h"
#include "drv_tps20xx.h"
#include "horn.h"
#include "mcManager.h"
#include "Module.h"
#include "shockpot.h"
#include "tssi.h"

/******************************************************************************
 *          P R I V A T E  F U N C T I O N  P R O T O T Y P E S
 ******************************************************************************/

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

#define CANIO_UDS_BUFFER_LENGTH                    8U
#define CANIO_getTimeMs()                          (HW_TIM_getTimeMS())

#define set_fault_message                          (*(CAN_data_T*)app_faultManager_transmit())

#define tx_brakeLightState()                       (brakeLight_getStateCAN())
#define tx_hornState()                             (horn_getStateCAN())
#define tx_tssiState()                             (tssi_getStateCAN())
#define tx_brakePressure()                         (brakePressure_getBrakePressure())
#define tx_brakePrVoltage()                        (brakePressure_getBrakePressureVoltage())
#define tx_5vCriticalHsdState()                    (drv_tps20xx_getStateCAN(DRV_TPS20XX_CHANNEL_5V_CRITICAL))
#define tx_5vExtHsdState()                         (drv_tps20xx_getStateCAN(DRV_TPS20XX_CHANNEL_5V_EXT))
#define tx_torqueCommand()                         (mcManager_getTorqueCommand())
#define tx_directionCommand()                      (mcManager_getDirectionCommand())
#define tx_inverterEnable()                        (mcManager_getEnableCommand())
#define tx_torqueLimit()                           (mcManager_getTorqueLimit())
#define tx_requestContactorsOpen()                 (mcManager_requestContactorsOpen() ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_mcCalibrationAttempts()                 (mcManager_getResolverCalibrationAttempts())
#define tx_mcCalibrationConfiguredAngle()          (mcManager_getResolverCalibrationConfiguredAngleDeg())
#define tx_mcCalibrationDeltaFilteredMeasured()    (mcManager_getResolverCalibrationDeltaFilteredMeasuredDeg())
#define tx_fluxWeakeningCurrent()                  (mcManager_getFluxWeakeningCurrent())

#define tx_shockpotdispRL()                        (shockpot_getDisplacement(SHOCKPOT_LEFT))
#define tx_shockpotdispRR()                        (shockpot_getDisplacement(SHOCKPOT_RIGHT))
#define tx_shockpotVoltRL()                        (shockpot_getVoltage(SHOCKPOT_LEFT))
#define tx_shockpotVoltRR()                        (shockpot_getVoltage(SHOCKPOT_RIGHT))
#define tx_tsCapThermistorVoltage()                (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_PU1))
#define tx_tsCapTemperature()                      (mcManager_getTsCapTemperatureDegC())

#define tx_wheelSpeedRL()                          (app_vehicleSpeed_getWheelSpeedRawRotational(WHEEL_RL))
#define tx_wheelSpeedRR()                          (app_vehicleSpeed_getWheelSpeedRawRotational(WHEEL_RR))
#define tx_axleSpeedRear()                         (mcManager_getAxleRPM())
#define tx_brakeTempRL()                           (brakeTemp_getTemperature(BRAKETEMP_LEFT))
#define tx_brakeTempRLVoltage()                    (brakeTemp_getVoltage(BRAKETEMP_LEFT))
#define tx_brakeTempRR()                           (brakeTemp_getTemperature(BRAKETEMP_RIGHT))
#define tx_brakeTempRRVoltage()                    (brakeTemp_getVoltage(BRAKETEMP_RIGHT))
#define tx_vcRearTorqueCurrentLimit()              (mcManager_getvcRearTorqueLimit())

