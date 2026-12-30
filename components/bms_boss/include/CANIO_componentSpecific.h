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
#include "BMS.h"
#include "drv_inputAD.h"
#include "drv_outputAD.h"
#include "drv_userInput.h"
#include "ENV.h"
#include "FeatureDefines_generated.h"
#include "HW_adc.h"
#include "IMD.h"
#include "lib_nvm.h"
#include "Module.h"

/******************************************************************************
 *          P R I V A T E  F U N C T I O N  P R O T O T Y P E S
 ******************************************************************************/

uint8_t                       CANIO_tx_getNLG513ControlByte(void);
uint8_t                       CANIO_tx_getElconControlByte(void);
CAN_prechargeContactorState_E CANIO_tx_getContactorState(void);

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

#define CANIO_UDS_BUFFER_LENGTH             8U
#define CANIO_getTimeMs()                   (HW_TIM_getTimeMS())

#define set_fault_message                   (*(CAN_data_T*)app_faultManager_transmit())

#define tx_packChargeLimit()                (BMS.charge_limit)
#define tx_packDischargeLimit()             (BMS.discharge_limit)
#define tx_maxDischargeModeled()            (bm.dischargeLimit * -1 * BMS_CONFIGURED_PARALLEL_CELLS)
#define tx_maxChargeModeled()               (bm.chargeLimit * BMS_CONFIGURED_PARALLEL_CELLS)
#define tx_packVoltage()                    (BMS_VPACK_SOURCE)
#define tx_connectedSegments()              (BMS.connected_segments)
#define tx_packVoltageCalculated()          (BMS.pack_voltage_calculated)
#define tx_packVoltageMeasured()            (BMS.pack_voltage_measured)
#define tx_packVoltageMeasurementFault()    (BMS.pack_voltage_sense_fault ? CAN_FLAG_SET : CAN_FLAG_CLEARED)
#define tx_packCycleCountedCoulombs()       (BMS.counted_coulombs.amp_hr)
#define tx_packSOC()                        (current_data.soc * 100)
#define tx_socMin()                         (BMS.socMin * 100)
#define tx_packCurrent()                    (BMS.pack_current)
#define tx_packPower()                      (BMS.packPowerKW)
#define tx_packContactorState()             (CANIO_tx_getContactorState())
#define tx_nlg513ControlByte()              (CANIO_tx_getNLG513ControlByte())
#define tx_nlg513MaxMainsCurrent()          (16.0f)
#define tx_nlg513MaxChargeVoltage()         (BMS_CONFIGURED_PACK_MAX_VOLTAGE)
#define tx_nlg513MaxChargeCurrent()         ((CANIO_tx_getNLG513ControlByte() == 0x40) ? 0.0f : BMS.charge_limit)
#define transmit_BMSB_brusaChargeCommand    (BMS_SFT_checkBrusaChargerTimeout() == false)
#define tx_elconMaxChargeVoltage()          (BMS_CONFIGURED_PACK_MAX_VOLTAGE)
#define tx_elconMaxChargeCurrent()          (BMS.charge_limit)
#define tx_elconControlByte()               (CANIO_tx_getElconControlByte())
#define transmit_BMSB_elconChargeCommand    (BMS_SFT_checkElconChargerTimeout() == false)
#define transmit_BMSB_currentLimit          (BMS_SFT_checkMCTimeout() == false)
#define tx_maxCharge()                      (BMS.charge_limit)
#define tx_maxDischarge()                   (BMS.discharge_limit)
#define tx_driveTimeRemaining()             (BMS.driveTimeRemaining / 60)
#define tx_packRH()                         (ENV.board.rh)
#define tx_maxCellTemp()                    (BMS.max_temp)
#define tx_maxCellVoltage()                 (BMS.voltages.max)
#define tx_minCellVoltage()                 (BMS.voltages.min)
#define tx_targetBalancingVoltage()         (BMS.balancing ? (BMS.charging_paused ? BMS.voltages.min : (BMS.voltages.min + BMS.voltages.max) / 2) : 4.5f)
#define tx_packTemperature()                (ENV.board.ambient_temp)
#define tx_tsmsChg()                        (drv_userInput_buttonPressed(USERINPUT_SWITCH_TSMS) ? \
                                             CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_okHS()                           ((drv_inputAD_getDigitalActiveState(DRV_INPUTAD_DIGITAL_OK_HS) == DRV_IO_ACTIVE) ? \
                                             CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_bmsIMDReset()                    ((drv_inputAD_getDigitalActiveState(DRV_INPUTAD_DIGITAL_BMS_IMD_RESET) == DRV_IO_ACTIVE) ? \
                                             CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_imdStatusMem()                   ((drv_inputAD_getDigitalActiveState(DRV_INPUTAD_DIGITAL_IMD_STATUS_MEM) == DRV_IO_ACTIVE) ? \
                                             CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_bmsStatusMem()                   ((drv_inputAD_getDigitalActiveState(DRV_INPUTAD_DIGITAL_BMS_STATUS_MEM) == DRV_IO_ACTIVE) ? \
                                             CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_bmsStatus()                      ((drv_outputAD_getDigitalActiveState(DRV_OUTPUTAD_DIGITAL_STATUS_BMS) == DRV_IO_ACTIVE) ? \
                                             CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_imdStatus()                      ((drv_outputAD_getDigitalActiveState(DRV_OUTPUTAD_DIGITAL_STATUS_IMD) == DRV_IO_ACTIVE) ? \
                                             CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_imdState()                       ((uint8_t)IMD_getState())
#define tx_imdIsolationResistance()         (IMD_getIsolation())
#define tx_packCSVoltage()                  (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_CS))
#define tx_packCSPVoltage()                 (HW_ADC_getVFromBank1Channel(ADC_BANK_CHANNEL_CS))
#define tx_packCSNVoltage()                 (HW_ADC_getVFromBank2Channel(ADC_BANK_CHANNEL_CS))
#define tx_packVPackPVoltage()              (HW_ADC_getVFromBank1Channel(ADC_BANK_CHANNEL_VPACK))
#define tx_packVPackNVoltage()              (HW_ADC_getVFromBank2Channel(ADC_BANK_CHANNEL_VPACK))
#define tx_mcuTemperature()                 (ENV.board.mcu_temp)

#if FEATURE_IS_ENABLED(NVM_LIB_ENABLED)
# define tx_nvmBootCycles()                 ((uint16_t)lib_nvm_getTotalCycles())
# define tx_nvmRecordWrites()               ((uint16_t)lib_nvm_getTotalRecordWrites())
# define tx_nvmBlockErases()                ((uint8_t)lib_nvm_getTotalBlockErases())
# define tx_nvmFailedCrc()                  ((uint8_t)lib_nvm_getTotalFailedCrc())
# define tx_nvmRecordFailedInit()           ((uint8_t)lib_nvm_getTotalFailedRecordInit())
# define tx_nvmRecordEmptyInit()            ((uint8_t)lib_nvm_getTotalEmptyRecordInit())
# define tx_nvmRecordsVersionFailed()       ((uint8_t)lib_nvm_getTotalRecordsVersionFailed())
# define tx_contactorLifetimeHvp()          ((uint16_t)(BMSB_getContactorLifetimeHvp()))
# define tx_contactorLifetimeHvn()          ((uint16_t)(BMSB_getContactorLifetimeHvn()))
# define tx_contactorLifetimePrecharge()    ((uint16_t)(BMSB_getContactorLifetimePrecharge()))
# define tx_contactorSohHvp()               (BMSB_getContactorSohHvp() * 100.0f)
# define tx_contactorSohHvn()               (BMSB_getContactorSohHvn() * 100.0f)
# define tx_contactorSohPrecharge()         (BMSB_getContactorSohPrecharge() * 100.0f)
#else // if FEATURE_IS_ENABLED(NVM_LIB_ENABLED)
# define transmit_BMSB_nvmInformation       false
#endif // if FEATURE_IS_ENABLED(NVM_LIB_ENABLED)
