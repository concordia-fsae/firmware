/**
 * @file app_vehicleState_componentSpecific.h
 * @brief Header file for the component specific vehicle state application
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#define VEHICLESTATE_CANRX_MESSAGE    CANRX_get_message_func(VEH, VCPDU_vehicleState)
