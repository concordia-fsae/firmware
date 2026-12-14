/*
 * CANIO-tx.c
 * CAN Transmit
 */

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "CAN/CAN.h"
#include "CANIO_componentSpecific.h"
#include "FeatureDefines_generated.h"
#include "FreeRTOS_SWI.h"
#include "HW_can.h"
#include "ModuleDesc.h"
#include "YamcanTx.h"

void CANTX_SWI(void)
{
    const uint32_t now_ms = CANIO_getTimeMs();

    for (CAN_bus_E bus = 0U; bus < CAN_BUS_COUNT; bus++)
    {
        while (CANTX_step(bus, now_ms))
        {
            // Continue while the bus accepts frames from this scheduling tick.
        }
    }
}

static void CANIO_tx_1kHz_PRD(void)
{
#if FEATURE_IS_ENABLED(FEATURE_CANTX_SWI)
    SWI_invoke(CANTX_swi);
#else
    CANTX_SWI();
#endif
}

static void CANIO_tx_init(void)
{
    CANTX_init(CANIO_getTimeMs());
    for (CAN_bus_E bus = 0U; bus < CAN_BUS_COUNT; bus++)
    {
        HW_CAN_start(bus);
    }
}

const ModuleDesc_S CANIO_tx = {
    .moduleInit       = &CANIO_tx_init,
    .periodic1kHz_CLK = &CANIO_tx_1kHz_PRD,
};

