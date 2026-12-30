/*
 * YamcanRx_private.h
 * Internal synchronization for generated receive storage.
 */

#pragma once

#include "YamcanConfig.h"

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

#if !defined(YAMCAN_PREEMPT_DISABLE) || !defined(YAMCAN_PREEMPT_ENABLE)
# error "Define YAMCAN_PREEMPT_DISABLE() and YAMCAN_PREEMPT_ENABLE(previous) in YamcanConfig.h"
#endif

#define YAMCAN_startRead()    YAMCAN_PREEMPT_DISABLE()

// The generated cache structs use the native C layout. Query the target for
// each naturally aligned scalar before selecting the unmasked read path.
#define YAMCAN_CACHE_LOCK_FREE(slot) \
        (__alignof__(slot) >= sizeof(slot) && __atomic_always_lock_free(sizeof(slot), 0))

#define YAMCAN_CACHE_STORE(slot, value)    do {                   \
            __typeof__(slot) next = (value);                      \
            if (YAMCAN_CACHE_LOCK_FREE(slot)) {                   \
                __atomic_store(&(slot), &next, __ATOMIC_RELAXED); \
            }                                                     \
            else {                                                \
                (slot) = next;                                    \
            }                                                     \
} while (0)
