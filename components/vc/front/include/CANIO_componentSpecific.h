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
#include "app_vehicleState.h"
#include "apps.h"
#include "bppc.h"
#include "brakePressure.h"
#include "brakeTemp.h"
#include "cockpitLights.h"
#include "drv_inputAD.h"
#include "drv_pedalMonitor.h"
#include "drv_tps20xx.h"
#include "Module.h"
#include "Module.h"
#include "shockpot.h"
#include "steeringAngle.h"
#include "torque.h"
#include "vd.h"

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

#define CANIO_UDS_BUFFER_LENGTH                 8U
#define CANIO_getTimeMs()                       (HW_TIM_getTimeMS())

#define set_fault_message                       (*(CAN_data_T*)app_faultManager_transmit())

#define tx_apps1()                              (drv_pedalMonitor_getPedalPosition(DRV_PEDALMONITOR_APPS1) * 100)
#define tx_apps2()                              (drv_pedalMonitor_getPedalPosition(DRV_PEDALMONITOR_APPS2) * 100)
#define tx_brakePosition()                      (bppc_getPedalPosition() * 100)
#define tx_acceleratorPosition()                (apps_getPedalPosition() * 100)
#define tx_apps1State()                         (drv_pedalMonitor_getPedalStateCAN(DRV_PEDALMONITOR_APPS1))
#define tx_apps2State()                         (drv_pedalMonitor_getPedalStateCAN(DRV_PEDALMONITOR_APPS2))
#define tx_brakeState()                         (drv_pedalMonitor_getPedalStateCAN(DRV_PEDALMONITOR_BRAKE_PR))
#define tx_apps1Voltage()                       (drv_pedalMonitor_getPedalVoltage(DRV_PEDALMONITOR_APPS1))
#define tx_apps2Voltage()                       (drv_pedalMonitor_getPedalVoltage(DRV_PEDALMONITOR_APPS2))
#define tx_brakePotVoltage()                    (drv_pedalMonitor_getPedalVoltage(DRV_PEDALMONITOR_BRAKE_PR))
#define tx_acceleratorState()                   (apps_getStateCAN())
#define tx_bppcState()                          (bppc_getStateCAN())
#define tx_runButtonStatus()                    ((drv_inputAD_getDigitalActiveState(DRV_INPUTAD_DIGITAL_RUN_BUTTON) == DRV_IO_ACTIVE) ? \
                                                 CAN_DIGITALSTATUS_ON: CAN_DIGITALSTATUS_OFF)

#define tx_torqueRequest()                      (torque_getTorqueRequest())
#define tx_torqueManagerState()                 (torque_getStateCAN())
#define tx_gear()                               (torque_getGearCAN())
#define tx_raceMode()                           (torque_getRaceModeCAN())
#define tx_launchControlState()                 (torque_getLaunchControlStateCAN())
#define tx_tractionControlState()               (torque_getTractionControlStateCAN())
#define tx_torqueReduction()                    ((uint8_t)(torque_getTorqueReduction() * 100))

#define tx_torqueRequestCorrectionDebug()       (torque_getTorqueRequestCorrection())
#define tx_torqueRequestMaxDebug()              (torque_getTorqueRequestMax())
#define tx_slipRaw()                            (torque_getSlipRaw() * 100)
#define tx_slipTarget()                         (torque_getSlipTarget() * 100)
#define tx_slipErrorP()                         (torque_getSlipErrorP() * 100)
#define tx_slipErrorI()                         (torque_getSlipErrorI() * 100)
#define tx_slipErrorD()                         (torque_getSlipErrorD() * 100)
#define tx_torqueDriverInput()                  (torque_getTorqueDriverInput())

#define tx_preloadTorqueDebug()                 (torque_getPreloadTorque())
#define tx_launchControl75mTime()               (torque_getLaunchControl75mTime())

#define tx_brakePressure()                      (brakePressure_getBrakePressure())
#define tx_brakePrVoltage()                     (brakePressure_getBrakePressureVoltage())
#define tx_5vCriticalHsdState()                 (drv_tps20xx_getStateCAN(DRV_TPS20XX_CHANNEL_5V_CRITICAL))
#define tx_5vExtHsdState()                      (drv_tps20xx_getStateCAN(DRV_TPS20XX_CHANNEL_5V_EXT))
#define tx_bmsLightState()                      (cockpitLights_bms_getStateCAN())
#define tx_imdLightState()                      (cockpitLights_imd_getStateCAN())
#define tx_steeringAngle()                      (steeringAngle_getSteeringAngle())
#define tx_steeringAngleVoltage()               (steeringAngle_getSteeringVoltage())

#define tx_shockpotdispFL()                     (shockpot_getDisplacement(SHOCKPOT_LEFT))
#define tx_shockpotdispFR()                     (shockpot_getDisplacement(SHOCKPOT_RIGHT))
#define tx_shockpotVoltFL()                     (shockpot_getVoltage(SHOCKPOT_LEFT))
#define tx_shockpotVoltFR()                     (shockpot_getVoltage(SHOCKPOT_RIGHT))

#define tx_wheelSpeedFL()                       (app_vehicleSpeed_getWheelSpeedRawRotational(WHEEL_FL))
#define tx_wheelSpeedFR()                       (app_vehicleSpeed_getWheelSpeedRawRotational(WHEEL_FR))
#define tx_axleSpeedFront()                     (app_vehicleSpeed_getAxleSpeedRotational(AXLE_FRONT))
#define tx_vehicleSpeed()                       (app_vehicleSpeed_getVehicleSpeed())
#define tx_odometer()                           (app_vehicleSpeed_getOdometer())

#define tx_sleepable()                          (app_vehicleState_getSleepableStateCAN())

#define tx_lat()                                (app_gps_getPosRef()->lat)
#define tx_lon()                                (app_gps_getPosRef()->lon)
#define tx_alt()                                (app_gps_getPosRef()->alt)

#define tx_course()                             (app_gps_getHeadingRef()->course)
#define tx_speed()                              (app_gps_getHeadingRef()->speedMps)

#define tx_day()                                (app_gps_getTimeRef()->date)
#define tx_month()                              (app_gps_getTimeRef()->month)
#define tx_year()                               (app_gps_getTimeRef()->year)
#define tx_hour()                               (app_gps_getTimeRef()->hours)
#define tx_minute()                             (app_gps_getTimeRef()->minutes)
#define tx_second()                             (app_gps_getTimeRef()->seconds)
#define tx_gpsInvalidTime()                     (app_gps_getValidTime() ? CAN_FAULTSTATUS_OK : CAN_FAULTSTATUS_FAULT)
#define tx_gpsInvalidDate()                     (app_gps_getValidDate() ? CAN_FAULTSTATUS_OK : CAN_FAULTSTATUS_FAULT)
#define tx_gpsSatellites()                      (app_gps_getNumSatellites())
#define tx_gpsQualityIndicator()                (app_gps_getQualityCAN())
#define tx_gpsFixDimension()                    (app_gps_getFixDimension())
#define tx_crcFailures()                        (app_gps_getCrcFailures())
#define tx_invalidTransactions()                (app_gps_getInvalidTransactions())
#define tx_numberSamples()                      (app_gps_getNumberSamples())
#define tx_gpsSentenceGgaCount()                (app_gps_getSentenceCountGga())
#define tx_gpsSentenceGsaCount()                (app_gps_getSentenceCountGsa())
#define tx_gpsSentenceGsvCount()                (app_gps_getSentenceCountGsv())
#define tx_gpsSentenceRmcCount()                (app_gps_getSentenceCountRmc())
#define tx_gpsSentencePairMsgCount()            (app_gps_getSentenceCountPairMsg())
#define tx_gpsUartOreCount()                    (app_gps_getUartErrorOreCount())
#define tx_gpsUartFeCount()                     (app_gps_getUartErrorFeCount())
#define tx_gpsUartNeCount()                     (app_gps_getUartErrorNeCount())
#define tx_gpsUartPeCount()                     (app_gps_getUartErrorPeCount())
#define tx_gpsPairUtcMs()                       (app_gps_getPairmsgRef()->utcMs)
#define tx_gpsPairDrStage()                     (app_gps_getPairmsgRef()->drStage)
#define tx_gpsPairDynamicStatus()               (app_gps_getPairmsgRef()->dynamicStatus)
#define tx_gpsPairAlarmHarshAcceleration()      ((app_gps_getPairmsgRef()->alarmStatus & 0x01U) ? CAN_FLAG_SET : CAN_FLAG_CLEARED)
#define tx_gpsPairAlarmHarshDeceleration()      ((app_gps_getPairmsgRef()->alarmStatus & 0x02U) ? CAN_FLAG_SET : CAN_FLAG_CLEARED)
#define tx_gpsPairAlarmHarshTurn()              ((app_gps_getPairmsgRef()->alarmStatus & 0x04U) ? CAN_FLAG_SET : CAN_FLAG_CLEARED)
#define tx_gpsPairAlarmHarshLaneChange()        ((app_gps_getPairmsgRef()->alarmStatus & 0x08U) ? CAN_FLAG_SET : CAN_FLAG_CLEARED)
#define tx_gpsPairAlarmHorizontalCollision()    ((app_gps_getPairmsgRef()->alarmStatus & 0x10U) ? CAN_FLAG_SET : CAN_FLAG_CLEARED)
#define tx_gpsPairAlarmRollover()               ((app_gps_getPairmsgRef()->alarmStatus & 0x20U) ? CAN_FLAG_SET : CAN_FLAG_CLEARED)
#define tx_gpsPairAlarmStabilityWarning()       ((app_gps_getPairmsgRef()->alarmStatus & 0x40U) ? CAN_FLAG_SET : CAN_FLAG_CLEARED)
#define tx_gpsPairAlarmEulerAnomaly()           ((app_gps_getPairmsgRef()->alarmStatus & 0x80U) ? CAN_FLAG_SET : CAN_FLAG_CLEARED)

#define tx_vdMaxTireForceFL()                   (vd_getMaxLonTireForce(WHEEL_FL))
#define tx_vdMaxTireForceFR()                   (vd_getMaxLonTireForce(WHEEL_FR))
#define tx_vdMaxTireForceRL()                   (vd_getMaxLonTireForce(WHEEL_RL))
#define tx_vdMaxTireForceRR()                   (vd_getMaxLonTireForce(WHEEL_RR))
#define tx_vdIntendedRadius()                   (vd_getIntendedRadius())
#define tx_vdMaxTorqueRequest()                 (torque_getVdMaxTorqueRequest())
#define tx_paramTcTireModelLimit()              (tc_isParamEnabled(PARAMSTATE_TC_TIRE_MODEL_LIMIT) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_paramTcMapping()                     (tc_getMappingCAN())
#define tx_paramTcKp()                          (tc_getParamKp())
#define tx_paramTcKi()                          (tc_getParamKi())
#define tx_paramTcKd()                          (tc_getParamKd())
#define tx_paramTcPidMax()                      (tc_getParamPidMax())
#define tx_paramTcILim()                        (tc_getParamILim())
#define tx_paramTcTLeak()                       (tc_getParamTLeak())

#if FEATURE_IS_ENABLED(NVM_LIB_ENABLED)
# define tx_nvmBootCycles()                     ((uint16_t)lib_nvm_getTotalCycles())
# define tx_nvmRecordWrites()                   ((uint16_t)lib_nvm_getTotalRecordWrites())
# define tx_nvmBlockErases()                    ((uint8_t)lib_nvm_getTotalBlockErases())
# define tx_nvmFailedCrc()                      ((uint8_t)lib_nvm_getTotalFailedCrc())
# define tx_nvmRecordFailedInit()               ((uint8_t)lib_nvm_getTotalFailedRecordInit())
# define tx_nvmRecordEmptyInit()                ((uint8_t)lib_nvm_getTotalEmptyRecordInit())
# define tx_nvmRecordsVersionFailed()           ((uint8_t)lib_nvm_getTotalRecordsVersionFailed())
#else
# define transmit_VCFRONT_nvmInformation        false
#endif
#define tx_brakeTempFL()                        (brakeTemp_getTemperature(BRAKETEMP_LEFT))
#define tx_brakeTempFLVoltage()                 (brakeTemp_getVoltage(BRAKETEMP_LEFT))
#define tx_brakeTempFR()                        (brakeTemp_getTemperature(BRAKETEMP_RIGHT))
#define tx_brakeTempFRVoltage()                 (brakeTemp_getVoltage(BRAKETEMP_RIGHT))
