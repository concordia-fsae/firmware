bool CANTX_step(CAN_bus_E bus, uint32_t now_ms)
{
    if ((unsigned)bus >= CAN_BUS_COUNT)
    {
        return false;
    }
    for (uint8_t i = 0U; i < CAN_table[bus].busTableLength; ++i)
    {
        busTable_S *table = &CAN_table[bus].busTable[i];
        if (table->index == table->packTableLength)
        {
            const uint32_t elapsed = now_ms - table->lastTimestamp;
            if (elapsed == 0U || elapsed < table->period)
            {
                continue;
            }
            table->index = 0U;
            ++table->counter;
            table->lastTimestamp = now_ms;
        }

        while (table->index < table->packTableLength)
        {
            const packTable_S *entry = &table->packTable[table->index];
            CAN_frame_S message = { .bus = bus, .id = entry->id, .len = entry->len };
            if (!entry->pack(&message.data, table->counter))
            {
                ++table->index;
                continue;
            }
            if (!YAMCAN_TX_SUBMIT(&message))
            {
                retry_forward(bus, entry->id);
                return false;
            }
            accept_injection(bus, entry->id);
            ++table->index;
            return true;
        }
    }
    return false;
}
