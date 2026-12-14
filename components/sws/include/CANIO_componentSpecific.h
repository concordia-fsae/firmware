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
#include "driverInput.h"
#include "drv_inputAD.h"
#include "drv_userInput.h"
#include "Module.h"
#include "screenManager.h"

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

#define BTN_LEFT_TOP                           USERINPUT_BUTTON_LEFT_TOP
#define BTN_LEFT_MID                           USERINPUT_BUTTON_LEFT_MID
#define BTN_LEFT_BOT                           USERINPUT_BUTTON_LEFT_BOT
#define BTN_RIGHT_TOP                          USERINPUT_BUTTON_RIGHT_TOP
#define BTN_RIGHT_MID                          USERINPUT_BUTTON_RIGHT_MID
#define BTN_RIGHT_BOT                          USERINPUT_BUTTON_RIGHT_BOT
#define BTN_LEFT_TOGGLE                        USERINPUT_BUTTON_LEFT_TOGGLE
#define BTN_RIGHT_TOGGLE                       USERINPUT_BUTTON_RIGHT_TOGGLE

#define CANIO_UDS_BUFFER_LENGTH                8U
#define CANIO_getTimeMs()                      (HW_TIM_getTimeMS())

#define set_fault_message                      (*(CAN_data_T*)app_faultManager_transmit())

#define tx_screenAlert()                       (screenManager_getAlertCAN())
#define tx_screenWarning()                     (screenManager_getWarningCAN())

#define tx_taskUsage1kHz()                     (Module_getTotalRuntimePercentage(MODULE_1kHz_TASK))
#define tx_taskUsage100Hz()                    (Module_getTotalRuntimePercentage(MODULE_100Hz_TASK))
#define tx_taskUsage10Hz()                     (Module_getTotalRuntimePercentage(MODULE_10Hz_TASK))
#define tx_taskUsage1Hz()                      (Module_getTotalRuntimePercentage(MODULE_1Hz_TASK))
#define tx_taskUsageIdle()                     (Module_getTotalRuntimePercentage(MODULE_IDLE_TASK))

#define tx_leftTop()                           (drv_userInput_buttonPressed(BTN_LEFT_TOP)        ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_leftMid()                           (drv_userInput_buttonPressed(BTN_LEFT_MID)        ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_leftBot()                           (drv_userInput_buttonPressed(BTN_LEFT_BOT)        ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_rightTop()                          (drv_userInput_buttonPressed(BTN_RIGHT_TOP)       ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_rightMid()                          (drv_userInput_buttonPressed(BTN_RIGHT_MID)       ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_rightBot()                          (drv_userInput_buttonPressed(BTN_RIGHT_BOT)       ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_leftToggle()                        (drv_userInput_buttonPressed(BTN_LEFT_TOGGLE)     ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_rightToggle()                       (drv_userInput_buttonPressed(BTN_RIGHT_TOGGLE)    ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_leftTopDebounce()                   (drv_userInput_buttonInDebounce(BTN_LEFT_TOP)     ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_leftMidDebounce()                   (drv_userInput_buttonInDebounce(BTN_LEFT_MID)     ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_leftBotDebounce()                   (drv_userInput_buttonInDebounce(BTN_LEFT_BOT)     ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_rightTopDebounce()                  (drv_userInput_buttonInDebounce(BTN_RIGHT_TOP)    ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_rightMidDebounce()                  (drv_userInput_buttonInDebounce(BTN_RIGHT_MID)    ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_rightBotDebounce()                  (drv_userInput_buttonInDebounce(BTN_RIGHT_BOT)    ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_leftToggleDebounce()                (drv_userInput_buttonInDebounce(BTN_LEFT_TOGGLE)  ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_rightToggleDebounce()               (drv_userInput_buttonInDebounce(BTN_RIGHT_TOGGLE) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)

#define tx_requestRun()                        (driverInput_getDigital(DRIVERINPUT_REQUEST_RUN)                   ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestReverse()                    (driverInput_getDigital(DRIVERINPUT_REQUEST_REVERSE)               ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestCrashReset()                 (driverInput_getDigital(DRIVERINPUT_REQUEST_CRASH_RESET)           ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestRaceMode()                   (driverInput_getDigital(DRIVERINPUT_REQUEST_RACE)                  ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTorqueInc()                  (driverInput_getDigital(DRIVERINPUT_REQUEST_TORQUE_INC)            ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTorqueDec()                  (driverInput_getDigital(DRIVERINPUT_REQUEST_TORQUE_DEC)            ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestLaunchControl()              (driverInput_getDigital(DRIVERINPUT_REQUEST_LAUNCH_CONTROL)        ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestRegenEnabled()               (driverInput_getDigital(DRIVERINPUT_REQUEST_REGEN)                 ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTractionControl()            (driverInput_getDigital(DRIVERINPUT_REQUEST_TC)                    ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestPreloadTorqueInc()           (driverInput_getDigital(DRIVERINPUT_REQUEST_PRELOAD_TORQUE_INC)    ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestPreloadTorqueDec()           (driverInput_getDigital(DRIVERINPUT_REQUEST_PRELOAD_TORQUE_DEC)    ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestSlipInc()                    (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_SLIP_INC)           ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestSlipDec()                    (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_SLIP_DEC)           ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestCalibImu()                   (driverInput_getDigital(DRIVERINPUT_REQUEST_CALIBRATE_IMU)         ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestCalibImuYaw()                (driverInput_getDigital(DRIVERINPUT_REQUEST_CALIBRATE_IMU_YAW)     ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestImuSelfTest()                (driverInput_getDigital(DRIVERINPUT_REQUEST_IMU_SELFTEST)          ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestCalibSteerAngle()            (driverInput_getDigital(DRIVERINPUT_REQUEST_CALIBRATE_STEER_ANGLE) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestAppsBypass()                 (driverInput_getDigital(DRIVERINPUT_REQUEST_APPS_BYPASS)           ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTestPump()                   (driverInput_getDigital(DRIVERINPUT_REQUEST_TEST_PUMP)             ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTestFan()                    (driverInput_getDigital(DRIVERINPUT_REQUEST_TEST_FAN)              ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcTireModelLimit()           (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_TIRE_MODEL_LIM)     ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcKpDec()                    (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_KP_DEC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcKpInc()                    (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_KP_INC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcKiDec()                    (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_KI_DEC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcKiInc()                    (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_KI_INC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcKdDec()                    (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_KD_DEC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcKdInc()                    (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_KD_INC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcMaxLimDec()                (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_MAX_LIM_DEC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcMaxLimInc()                (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_MAX_LIM_INC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcILimDec()                  (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_ILIM_DEC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcILimInc()                  (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_ILIM_INC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcTLeakMsDec()               (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_TLEAK_MS_DEC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcTLeakMsInc()               (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_TLEAK_MS_INC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestFluxWeakeningCurrentDec()    (driverInput_getDigital(DRIVERINPUT_REQUEST_FLUX_WEAKENING_CURRENT_DEC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestFluxWeakeningCurrentInc()    (driverInput_getDigital(DRIVERINPUT_REQUEST_FLUX_WEAKENING_CURRENT_INC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcMappingDec()               (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_MAPPING_DEC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_requestTcMappingInc()               (driverInput_getDigital(DRIVERINPUT_REQUEST_TC_MAPPING_INC) ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)

#define tx_requestScreen()                     (driverInput_getScreenCAN())
#define tx_driverConfigSelection()             (driverInput_getConfigSelectedCAN())
#define tx_driverConfigOptionLeft()            (driverInput_getConfigOptionLeftCAN())
#define tx_driverConfigOptionRight()           (driverInput_getConfigOptionRightCAN())
#define tx_option13()                          (driverInput_getOption13() ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_configHasValue()                    (driverInput_getConfigHasValueU16() ? CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_displayValue()                      (driverInput_getConfigValueU16())
#define tx_configValueScale()                  (driverInput_getConfigScaleCAN())
#define tx_configValueunit()                   (driverInput_getConfigUnitCAN())

#define tx_sleepable()                         (app_vehicleState_getSleepableStateCAN())
