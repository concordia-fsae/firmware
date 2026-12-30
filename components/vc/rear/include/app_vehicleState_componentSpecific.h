/**
 * @file app_vehicleState_componentSpecific.h
 * @brief Header file for the component specific vehicle state application
 */

#pragma once

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

#define VEHICLESTATE_CANRX_MESSAGE    CANRX_get_message_func(VEH, VCPDU_vehicleState)
