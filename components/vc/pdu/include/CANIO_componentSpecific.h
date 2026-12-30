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
#include "app_vehicleState.h"
#include "crashSensor.h"
#include "drv_tps2hb16ab.h"
#include "drv_vn9008.h"
#include "imu.h"
#include "lib_nvm.h"
#include "Module.h"
#include "Module.h"
#include "powerManager.h"

/******************************************************************************
 *          P R I V A T E  F U N C T I O N  P R O T O T Y P E S
 ******************************************************************************/

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

#define CANIO_UDS_BUFFER_LENGTH               8U
#define CANIO_getTimeMs()                     (HW_TIM_getTimeMS())
#define CANIO_getDutyPercent(duty)            (((duty) <= 0.0f) ? 0.0f : (((duty) >= 1.0f) ? 100.0f : ((duty) * 100.0f)))

#define set_fault_message                     (*(CAN_data_T*)app_faultManager_transmit())

#define tx_vehicleState()                     (app_vehicleState_getStateCAN())
#define tx_sleepable()                        (app_vehicleState_getSleepableStateCAN())
#define tx_pumpHsdState()                     (drv_hsd_getCANState(drv_vn9008_getState(DRV_VN9008_CHANNEL_PUMP)))
#define tx_fanHsdState()                      (drv_hsd_getCANState(drv_vn9008_getState(DRV_VN9008_CHANNEL_FAN)))
#define tx_bms1HsdState()                     (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_BMS1_SHUTDOWN, DRV_TPS2HB16AB_OUT_1)))
#define tx_shutdownHsdState()                 (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_BMS1_SHUTDOWN, DRV_TPS2HB16AB_OUT_2)))
#define tx_bms2HsdState()                     (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_BMS2_ACCUM, DRV_TPS2HB16AB_OUT_1)))
#define tx_accumHsdState()                    (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_BMS2_ACCUM, DRV_TPS2HB16AB_OUT_2)))
#define tx_bms3HsdState()                     (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_BMS3_SENSOR, DRV_TPS2HB16AB_OUT_1)))
#define tx_sensorHsdState()                   (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_BMS3_SENSOR, DRV_TPS2HB16AB_OUT_2)))
#define tx_vc1HsdState()                      (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_VC1_VC2, DRV_TPS2HB16AB_OUT_1)))
#define tx_vc2HsdState()                      (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_VC1_VC2, DRV_TPS2HB16AB_OUT_2)))
#define tx_mcHsdState()                       (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_MC_VCU3, DRV_TPS2HB16AB_OUT_1)))
#define tx_vcu3HsdState()                     (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_MC_VCU3, DRV_TPS2HB16AB_OUT_2)))
#define tx_hveHsdState()                      (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_HVE_COCKPIT, DRV_TPS2HB16AB_OUT_1)))
#define tx_cockpitHsdState()                  (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_HVE_COCKPIT, DRV_TPS2HB16AB_OUT_2)))
#define tx_spareHsdState()                    (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_SPARE_BMS4, DRV_TPS2HB16AB_OUT_1)))
#define tx_bms4HsdState()                     (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_SPARE_BMS4, DRV_TPS2HB16AB_OUT_2)))
#define tx_vcu1HsdState()                     (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_VCU1_VCU2, DRV_TPS2HB16AB_OUT_1)))
#define tx_vcu2HsdState()                     (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_VCU1_VCU2, DRV_TPS2HB16AB_OUT_2)))
#define tx_bms5HsdState()                     (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_BMS5_BMS6, DRV_TPS2HB16AB_OUT_1)))
#define tx_bms6HsdState()                     (drv_hsd_getCANState(drv_tps2hb16ab_getState(DRV_TPS2HB16AB_IC_BMS5_BMS6, DRV_TPS2HB16AB_OUT_2)))
#define tx_pumpDutyCycle()                    (CANIO_getDutyPercent(drv_vn9008_getDuty(DRV_VN9008_CHANNEL_PUMP)))
#define tx_fanDutyCycle()                     (CANIO_getDutyPercent(drv_vn9008_getDuty(DRV_VN9008_CHANNEL_FAN)))
#define tx_pumpCurrent()                      (drv_vn9008_getCurrent(DRV_VN9008_CHANNEL_PUMP))
#define tx_fanCurrent()                       (drv_vn9008_getCurrent(DRV_VN9008_CHANNEL_FAN))
#define tx_bms1Current()                      (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_BMS1_SHUTDOWN, DRV_TPS2HB16AB_OUT_1))
#define tx_shutdownCurrent()                  (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_BMS1_SHUTDOWN, DRV_TPS2HB16AB_OUT_2))
#define tx_bms2Current()                      (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_BMS2_ACCUM, DRV_TPS2HB16AB_OUT_1))
#define tx_accumCurrent()                     (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_BMS2_ACCUM, DRV_TPS2HB16AB_OUT_2))
#define tx_bms3Current()                      (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_BMS3_SENSOR, DRV_TPS2HB16AB_OUT_1))
#define tx_sensorCurrent()                    (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_BMS3_SENSOR, DRV_TPS2HB16AB_OUT_2))
#define tx_pduCurrent()                       (powerManager_getPduCurrent())
#define tx_pdu5vVoltage()                     (powerManager_getPdu5vVoltage())
#define tx_vc1Current()                       (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_VC1_VC2, DRV_TPS2HB16AB_OUT_1))
#define tx_vc2Current()                       (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_VC1_VC2, DRV_TPS2HB16AB_OUT_2))
#define tx_mcCurrent()                        (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_MC_VCU3, DRV_TPS2HB16AB_OUT_1))
#define tx_vcu3Current()                      (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_MC_VCU3, DRV_TPS2HB16AB_OUT_2))
#define tx_hveCurrent()                       (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_HVE_COCKPIT, DRV_TPS2HB16AB_OUT_1))
#define tx_cockpitCurrent()                   (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_HVE_COCKPIT, DRV_TPS2HB16AB_OUT_2))
#define tx_spareCurrent()                     (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_SPARE_BMS4, DRV_TPS2HB16AB_OUT_1))
#define tx_bms4Current()                      (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_SPARE_BMS4, DRV_TPS2HB16AB_OUT_2))
#define tx_vcu1Current()                      (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_VCU1_VCU2, DRV_TPS2HB16AB_OUT_1))
#define tx_vcu2Current()                      (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_VCU1_VCU2, DRV_TPS2HB16AB_OUT_2))
#define tx_bms5Current()                      (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_BMS5_BMS6, DRV_TPS2HB16AB_OUT_1))
#define tx_bms6Current()                      (drv_tps2hb16ab_getCurrent(DRV_TPS2HB16AB_IC_BMS5_BMS6, DRV_TPS2HB16AB_OUT_2))
#define tx_glvVoltage()                       (powerManager_getGLVVoltage())
#define tx_glvCurrent()                       (powerManager_getGLVCurrent())
#define tx_runButton()                        ((drv_inputAD_getDigitalActiveState(DRV_INPUTAD_RUN_BUTTON) == DRV_IO_ACTIVE) ? \
                                               CAN_DIGITALSTATUS_ON: CAN_DIGITALSTATUS_OFF)
#define tx_pduSafetyReset()                   ((drv_inputAD_getDigitalActiveState(DRV_INPUTAD_VCU_SFTY_RESET) == DRV_IO_ACTIVE) ? \
                                               CAN_DIGITALSTATUS_ON: CAN_DIGITALSTATUS_OFF)
#define tx_bmsSafetyReset()                   ((drv_inputAD_getDigitalActiveState(DRV_INPUTAD_BMS_RESET) == DRV_IO_ACTIVE) ? \
                                               CAN_DIGITALSTATUS_ON: CAN_DIGITALSTATUS_OFF)
#define tx_safetyReset()                      (app_vehicleState_getFaultReset() ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_bmsbSafetyStatus()                 ((drv_inputAD_getDigitalActiveState(DRV_INPUTAD_BMS_SAFETY_EN) == DRV_IO_ACTIVE) ? \
                                               CAN_SHUTDOWNCIRCUITSTATUS_CLOSED: CAN_SHUTDOWNCIRCUITSTATUS_OPEN)
#define tx_imdSafetyStatus()                  ((drv_inputAD_getDigitalActiveState(DRV_INPUTAD_IMD_SAFETY_EN) == DRV_IO_ACTIVE) ? \
                                               CAN_SHUTDOWNCIRCUITSTATUS_CLOSED: CAN_SHUTDOWNCIRCUITSTATUS_OPEN)
#define tx_bspdSafetyStatus()                 ((drv_inputAD_getDigitalActiveState(DRV_INPUTAD_BSPD_MEM) == DRV_IO_ACTIVE) ? \
                                               CAN_SHUTDOWNCIRCUITSTATUS_CLOSED: CAN_SHUTDOWNCIRCUITSTATUS_OPEN)
#define tx_vcSafetyStatus()                   ((drv_outputAD_getDigitalActiveState(DRV_OUTPUTAD_VCU_SFTY_EN) == DRV_IO_ACTIVE) && \
                                               powerManager_getSafetyHsdOk() ?                                                    \
                                               CAN_SHUTDOWNCIRCUITSTATUS_CLOSED: CAN_SHUTDOWNCIRCUITSTATUS_OPEN)
#define tx_tsmsSafetyStatus()                 ((drv_inputAD_getDigitalActiveState(DRV_INPUTAD_TSCHG_MS) == DRV_IO_ACTIVE) ? \
                                               CAN_DIGITALSTATUS_ON: CAN_DIGITALSTATUS_OFF)

#define tx_crashSensorCpuUsage()              (crashSensor_getCpuUsage())
#define tx_crashSensorState()                 (crashSensor_getStateCAN())
#define tx_crashSensorAccelMax()              (crashSensor_getMaxAcceleration())
#define tx_crashSensorAccelTripped()          (crashSensor_getTrippedAcceleration())
#define tx_crashSensorImpactActive()          (imu_getImpactActive() ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_crashSensorImpactAccelMax()        (imu_getImpactAccelMax())
#define tx_crashSensorImpactAccelCurrent()    (imu_getImpactAccelCurrent())
#define tx_countImpact()                      ((uint8_t)imu_getImpactCount())
#define tx_countCrash()                       ((uint8_t)imu_getCrashCount())

#define tx_lon()                              (imu_getAccelRef()->accelX)
#define tx_lat()                              (imu_getAccelRef()->accelY)
#define tx_vert()                             (imu_getAccelRef()->accelZ)
#define tx_accelNorm()                        (imu_getAccelNorm())
#define tx_accelNormPeak()                    (imu_getAccelNormPeak())
#define tx_imuSelfTesting()                   (imu_isSelfTesting() ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_yaw()                              (imu_getGyroRef()->rotZ)
#define tx_roll()                             (imu_getGyroRef()->rotY)
#define tx_pitch()                            (imu_getGyroRef()->rotX)
#define tx_angleRoll()                        (imu_getVehicleAngleRef()->rotX)
#define tx_anglePitch()                       (imu_getVehicleAngleRef()->rotY)

#if FEATURE_IS_ENABLED(NVM_LIB_ENABLED)
# define tx_nvmBootCycles()                   ((uint16_t)lib_nvm_getTotalCycles())
# define tx_nvmRecordWrites()                 ((uint16_t)lib_nvm_getTotalRecordWrites())
# define tx_nvmBlockErases()                  ((uint8_t)lib_nvm_getTotalBlockErases())
# define tx_nvmFailedCrc()                    ((uint8_t)lib_nvm_getTotalFailedCrc())
# define tx_nvmRecordFailedInit()             ((uint8_t)lib_nvm_getTotalFailedRecordInit())
# define tx_nvmRecordEmptyInit()              ((uint8_t)lib_nvm_getTotalEmptyRecordInit())
# define tx_nvmRecordsVersionFailed()         ((uint8_t)lib_nvm_getTotalRecordsVersionFailed())
#else
# define transmit_VCPDU_nvmInformation        false
#endif
