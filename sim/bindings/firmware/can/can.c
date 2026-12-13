#include "can.h"
#include <string.h>

#include "runtime_state.h"

#include "CAN/CAN.h"
#include "HW.h"
#include "HW_can.h"

HW_StatusTypeDef_E HW_CAN_start(CAN_bus_E bus)
{
    (void)bus;
    return HW_OK;
}

HW_StatusTypeDef_E HW_CAN_stop(CAN_bus_E bus)
{
    (void)bus;
    return HW_OK;
}

bool HW_CAN_sendMsg(const CAN_frame_S *msg)
{
    if ((msg->bus >= CAN_BUS_COUNT) || (msg->id > 0x1fffffffU) || (msg->len > sizeof(msg->data)))
    {
        return false;
    }
    rig_can_packet_S packet = { .id = msg->id, .len = msg->len, .rtr = msg->rtr };
    memcpy(packet.data, msg->data.u8, sizeof(packet.data));
    return rig_runtime_can_push_tx(msg->bus, &packet);
}

void HW_CAN_activateFifoNotifications(CAN_bus_E bus, CAN_RxFifo_E rxFifo)
{
    (void)bus;
    (void)rxFifo;
}

void rig_runtime_can_notify_rx(uint8_t bus)
{
#if FEATURE_IS_ENABLED(FEATURE_CANRX_SWI)
    CANRX_notify((CAN_bus_E)bus, CAN_RX_FIFO_0);
#else
    (void)bus;
#endif
}

bool HW_CAN_getRxMessage(CAN_bus_E bus, CAN_RxFifo_E rxFifo, CAN_RxMessage_T* rx)
{
    (void)rxFifo;
    rig_can_packet_S packet = { 0U };
    if ((rx == NULL) || !rig_runtime_can_pop_rx((uint8_t)bus, &packet))
    {
        return false;
    }

    rx->message.bus      = bus;
    rx->message.id       = packet.id;
    rx->message.len      = packet.len;
    rx->message.rtr      = packet.rtr;
    memcpy(rx->message.data.u8, packet.data, sizeof(packet.data));
    rx->timestamp        = (uint16_t)(rig_runtime.time_ns / 1000000ULL);
    rx->filterMatchIndex = 0U;
    return true;
}
