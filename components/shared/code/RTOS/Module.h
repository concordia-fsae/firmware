/**
 * @file Module.h
 * @brief  Header file for Module Manager
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

// System Includes
#include "LIB_FloatTypes.h"
#include "LIB_Types.h"

// Other Includes
#include "Module_componentSpecific.h"

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

#define tx_taskUsage1kHz()          (Module_getTotalRuntimePercentage(MODULE_1kHz_TASK))
#define tx_taskUsage100Hz()         (Module_getTotalRuntimePercentage(MODULE_100Hz_TASK))
#define tx_taskUsage10Hz()          (Module_getTotalRuntimePercentage(MODULE_10Hz_TASK))
#define tx_taskUsage1Hz()           (Module_getTotalRuntimePercentage(MODULE_1Hz_TASK))
#define tx_canSwiCpuUsage()         (Module_getTotalRuntimePercentage(MODULE_CAN_SWI_TASK))
#define tx_taskIterations1kHz()     ((uint16_t)Module_getTotalRuntimeIterations(MODULE_1kHz_TASK))
#define tx_taskIterations100Hz()    ((uint16_t)Module_getTotalRuntimeIterations(MODULE_100Hz_TASK))
#define tx_taskIterations10Hz()     ((uint16_t)Module_getTotalRuntimeIterations(MODULE_10Hz_TASK))
#define tx_taskIterations1Hz()      ((uint16_t)Module_getTotalRuntimeIterations(MODULE_1Hz_TASK))
#define tx_taskStack1kHz()          (Module_getMinStackLeft(MODULE_1kHz_TASK))
#define tx_taskStack100Hz()         (Module_getMinStackLeft(MODULE_100Hz_TASK))
#define tx_taskStack10Hz()          (Module_getMinStackLeft(MODULE_10Hz_TASK))
#define tx_taskStack1Hz()           (Module_getMinStackLeft(MODULE_1Hz_TASK))

/******************************************************************************
 *                              E X T E R N S
 ******************************************************************************/

/**< Module tasks to get called by the RTOS */
extern void Module_Init(void);
extern void Module_1kHz_TSK(void);
extern void Module_100Hz_TSK(void);
extern void Module_10Hz_TSK(void);
extern void Module_1Hz_TSK(void);

/******************************************************************************
 *                             T Y P E D E F S
 ******************************************************************************/

typedef enum
{
    MODULE_1Hz_TASK = 0x00,
    MODULE_10Hz_TASK,
    MODULE_100Hz_TASK,
    MODULE_1kHz_TASK,
    MODULE_IDLE_TASK,
    MODULE_CAN_SWI_TASK,
    MODULE_TASK_CNT,
} Module_taskSpeeds_E;

typedef struct
{
    uint8_t  total_percentage;
    uint32_t iterations;
    uint16_t stack_left;
} Module_taskStats_S;

/******************************************************************************
 *            P U B L I C  F U N C T I O N  P R O T O T Y P E S
 ******************************************************************************/

void      Module_componentSpecific_Init(void);
void      Module_componentSpecific_1kHz(void);
void      Module_componentSpecific_100Hz(void);
void      Module_componentSpecific_10Hz(void);
void      Module_componentSpecific_1Hz(void);

float32_t Module_getTotalRuntimePercentage(Module_taskSpeeds_E task);
uint32_t  Module_getTotalRuntimeIterations(Module_taskSpeeds_E task);
uint8_t   Module_getMinStackLeft(Module_taskSpeeds_E task);
void      Module_ApplicationIdleHook(void);
