#pragma once

#include <stdint.h>

#if defined(__ARM_ARCH_PROFILE) && __ARM_ARCH_PROFILE == 'M'
# include "cmsis_compiler.h"
# include "FreeRTOS.h"

// Task and ISR callers may share data when all accessing IRQs are at or
// below the FreeRTOS syscall priority. Leave higher-urgency IRQs running.
static inline uint32_t RTOS_enterCritical(void)
{
    // The CM3 port writes BASEPRI directly. Preserve a stronger outer mask.
    const uint32_t previous = __get_BASEPRI();

    if ((previous != 0U) && (previous <= configMAX_SYSCALL_INTERRUPT_PRIORITY))
    {
        return previous;
    }
    return portSET_INTERRUPT_MASK_FROM_ISR();
}

static inline void RTOS_exitCritical(uint32_t previous)
{
    portCLEAR_INTERRUPT_MASK_FROM_ISR(previous);
}
#elif defined(RIG_ARCH_PROFILE) && RIG_ARCH_PROFILE == 1
// The SIL controller serializes firmware calls.
# define RTOS_enterCritical()           0U
# define RTOS_exitCritical(previous)    ((void)(previous))
#else // if defined(__ARM_ARCH_PROFILE) && __ARM_ARCH_PROFILE == 'M'
# error "RTOS critical sections require Cortex-M or the Rig simulation profile"
#endif // if defined(__ARM_ARCH_PROFILE) && __ARM_ARCH_PROFILE == 'M'
