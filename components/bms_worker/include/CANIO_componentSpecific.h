/**
 * RX_config* CAN.h
 * Header file for CANRX configuration
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

// imports for time base
#include "HW_tim.h"

// imports for data access
#include "app_faultManager.h"
#include "BatteryMonitoring.h"
#include "cooling.h"
#include "drv_tempSensors.h"
#include "Environment.h"
#include "Module.h"

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

#define CANIO_UDS_BUFFER_LENGTH                 8U
#define CANIO_getTimeMs()                       (HW_TIM_getTimeMS())

#define set_fault_message                       (*(CAN_data_T*)app_faultManager_transmit())

#define tx_faultTemp()                          ((ENV.fault) ? CAN_FLAG_SET : CAN_FLAG_CLEARED)
#define tx_faultBMS()                           ((BMS.fault || (BMS.state == BMS_ERROR)) ? CAN_FLAG_SET : CAN_FLAG_CLEARED)
#define tx_tempMax()                            (ENV.values.max_temp)
#define tx_segmentVoltage()                     (BMS.pack_voltage)
#define tx_voltageMax()                         (BMS.voltage.max)
#define tx_voltageMin()                         (BMS.voltage.min)
#define tx_tempAvg()                            (ENV.values.avg_temp)
#define tx_cellVoltageAvg()                     (BMS.voltage.avg)
#define tx_cellTemp9()                          (ENV.values.temps[CH9].temp)
#define tx_cellTemp8()                          (ENV.values.temps[CH8].temp)
#define tx_cellTemp7()                          (ENV.values.temps[CH7].temp)
#define tx_cellTemp6()                          (ENV.values.temps[CH6].temp)
#define tx_cellTemp5()                          (ENV.values.temps[CH5].temp)
#define tx_cellTemp4()                          (ENV.values.temps[CH4].temp)
#define tx_cellTemp3()                          (ENV.values.temps[CH3].temp)
#define tx_cellTemp2()                          (ENV.values.temps[CH2].temp)
#define tx_cellTemp1()                          (ENV.values.temps[CH1].temp)
#if APP_VARIANT_ID == 0U
# define tx_cellTemp20()                        (ENV.values.temps[CH20].temp)
# define tx_cellTemp19()                        (ENV.values.temps[CH19].temp)
# define tx_cellTemp18()                        (ENV.values.temps[CH18].temp)
# define tx_cellTemp17()                        (ENV.values.temps[CH17].temp)
# define tx_cellTemp16()                        (ENV.values.temps[CH16].temp)
# define tx_cellTemp15()                        (ENV.values.temps[CH15].temp)
# define tx_cellTemp14()                        (ENV.values.temps[CH14].temp)
# define tx_cellTemp13()                        (ENV.values.temps[CH13].temp)
# define tx_cellTemp12()                        (ENV.values.temps[CH12].temp)
# define tx_cellTemp11()                        (ENV.values.temps[CH11].temp)
# define tx_cellTemp10()                        (ENV.values.temps[CH10].temp)
#endif // if APP_VARIANT_ID == 0U
#define tx_cellVoltage5()                       (BMS.cells[5].voltage)
#define tx_cellVoltage4()                       (BMS.cells[4].voltage)
#define tx_cellVoltage3()                       (BMS.cells[3].voltage)
#define tx_cellVoltage2()                       (BMS.cells[2].voltage)
#define tx_cellVoltage1()                       (BMS.cells[1].voltage)
#define tx_cellVoltage0()                       (BMS.cells[0].voltage)
#define tx_cellVoltage11()                      (BMS.cells[11].voltage)
#define tx_cellVoltage10()                      (BMS.cells[10].voltage)
#define tx_cellVoltage9()                       (BMS.cells[9].voltage)
#define tx_cellVoltage8()                       (BMS.cells[8].voltage)
#define tx_cellVoltage7()                       (BMS.cells[7].voltage)
#define tx_cellVoltage6()                       (BMS.cells[6].voltage)
#define tx_segmentVoltageHighRes()              (BMS.pack_voltage)
#define tx_segmentVoltageHighResCalculated()    (BMS.calculated_pack_voltage)
#define tx_cellVoltage15()                      (BMS.cells[15].voltage)
#define tx_cellVoltage14()                      (BMS.cells[14].voltage)
#define tx_cellVoltage13()                      (BMS.cells[13].voltage)
#define tx_cellVoltage12()                      (BMS.cells[12].voltage)
#define tx_boardRelativeHumidity()              (ENV.values.board.rh)
#define tx_boardAmbientTemp()                   (ENV.values.board.ambient_temp)
#if APP_VARIANT_ID == 1U
# define tx_bus7v5Voltage()                     (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_VSNS_7V5))
#endif
#define tx_tempMcu()                            (drv_tempSensors_getChannelTemperatureDegC(DRV_TEMPSENSORS_CHANNEL_MCU))
#define tx_tempBalancing0()                     (drv_tempSensors_getChannelTemperatureDegC(DRV_TEMPSENSORS_CHANNEL_BALANCING1))
#define tx_tempBalancing1()                     (drv_tempSensors_getChannelTemperatureDegC(DRV_TEMPSENSORS_CHANNEL_BALANCING2))
#if APP_VARIANT_ID == 1U
# define tx_tempBoard()                         (drv_tempSensors_getChannelTemperatureDegC(DRV_TEMPSENSORS_CHANNEL_BOARD))
#endif
#define tx_dbgThermVoltage1()                   (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_MUX1_CH1))
#define tx_dbgThermVoltage2()                   (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_MUX1_CH2))
#define tx_dbgThermVoltage3()                   (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_MUX1_CH3))
#define tx_dbgThermVoltage4()                   (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_MUX1_CH4))
#define tx_dbgThermVoltage5()                   (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_MUX1_CH5))
#define tx_dbgThermVoltage6()                   (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_MUX1_CH6))
#define tx_dbgThermVoltage7()                   (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_MUX1_CH7))
#define tx_dbgThermVoltage8()                   (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_MUX1_CH8))
#if APP_VARIANT_ID == 0U
# define tx_dbgThermVoltage9()                  (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_MUX2_CH1))
#elif APP_VARIANT_ID == 1U
# define tx_dbgThermVoltage9()                  (drv_inputAD_getAnalogVoltage(DRV_INPUTAD_ANALOG_TEMP_THERM9))
#endif
#define tx_fan1RPM()                            (drv_cooling_getRate(&cooling[COOLING_CHANNEL_FAN2]))
#define tx_fan0RPM()                            (drv_cooling_getRate(&cooling[COOLING_CHANNEL_FAN1]))
#define tx_coolPct1()                           ((drv_cooling_getPower(&cooling[COOLING_CHANNEL_FAN2]) * 100.0f))
#define tx_coolState1()                         ((drv_cooling_getState(&cooling[COOLING_CHANNEL_FAN2]) != COOLING_OFF) ? \
                                                 CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
#define tx_coolPct0()                           ((drv_cooling_getPower(&cooling[COOLING_CHANNEL_FAN1]) * 100.0f))
#define tx_coolState0()                         ((drv_cooling_getState(&cooling[COOLING_CHANNEL_FAN1]) != COOLING_OFF) ? \
                                                 CAN_DIGITALSTATUS_ON : CAN_DIGITALSTATUS_OFF)
