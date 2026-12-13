// Immediate CAN transport for the firmware ISO-TP server.
#include "FeatureDefines_generated.h"

#if APP_UDS
# include "HW_can.h"
# include "isotp_defines.h"
# include "isotp_user.h"
# include <string.h>

int isotp_user_send_can(uint32_t id, const uint8_t *data, uint8_t len)
{
    CAN_data_T payload = { 0 };

    if ((len > sizeof(payload)) || ((len != 0U) && (data == NULL)))
    {
        return ISOTP_RET_ERROR;
    }
    if (len != 0U)
    {
        memcpy(payload.u8, data, len);
    }
    return HW_CAN_sendMsg(CAN_BUS_VEH, payload, id, len) ? ISOTP_RET_OK : ISOTP_RET_ERROR;
}
#endif // if APP_UDS
