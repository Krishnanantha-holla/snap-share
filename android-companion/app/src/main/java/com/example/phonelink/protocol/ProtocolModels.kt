package com.example.phonelink.protocol

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
sealed interface ClientMessage {
    @Serializable
    @SerialName("hello")
    data class Hello(
        @SerialName("device_id") val deviceId: String,
        @SerialName("device_name") val deviceName: String,
        val version: String? = "0.1.0",
        val capabilities: List<String> = listOf("battery", "media", "notifications", "clipboard", "file_share")
    ) : ClientMessage

    @Serializable
    @SerialName("battery_status")
    data class BatteryStatus(
        @SerialName("device_id") val deviceId: String,
        val percent: Int
    ) : ClientMessage

    @Serializable
    @SerialName("media_status")
    data class MediaStatus(
        @SerialName("device_id") val deviceId: String,
        val title: String,
        val artist: String? = null,
        @SerialName("is_playing") val isPlaying: Boolean
    ) : ClientMessage

    @Serializable
    @SerialName("notification")
    data class Notification(
        @SerialName("device_id") val deviceId: String,
        val title: String,
        val body: String
    ) : ClientMessage

    @Serializable
    @SerialName("file_offer")
    data class FileOffer(
        @SerialName("device_id") val deviceId: String,
        @SerialName("file_name") val fileName: String,
        @SerialName("size_bytes") val sizeBytes: Long
    ) : ClientMessage

    @Serializable
    @SerialName("clipboard_sync")
    data class ClipboardSync(
        @SerialName("device_id") val deviceId: String,
        val text: String
    ) : ClientMessage

    @Serializable
    @SerialName("pong")
    data object Pong : ClientMessage
}

@Serializable
sealed interface ServerMessage {
    @Serializable
    @SerialName("hello_ack")
    data class HelloAck(
        val server: String,
        @SerialName("session_id") val sessionId: String,
        @SerialName("require_bluetooth_pairing") val requireBluetoothPairing: Boolean
    ) : ServerMessage

    @Serializable
    @SerialName("media_control")
    data class MediaControl(
        val action: String
    ) : ServerMessage

    @Serializable
    @SerialName("file_share_request")
    data class FileShareRequest(
        @SerialName("file_name") val fileName: String,
        @SerialName("size_bytes") val sizeBytes: Long
    ) : ServerMessage

    @Serializable
    @SerialName("clipboard_push")
    data class ClipboardPush(
        val text: String
    ) : ServerMessage

    @Serializable
    @SerialName("ping")
    data object Ping : ServerMessage

    @Serializable
    @SerialName("ack")
    data class Ack(
        val message: String
    ) : ServerMessage

    @Serializable
    @SerialName("error")
    data class Error(
        val message: String
    ) : ServerMessage
}

enum class ConnectionState {
    Disconnected,
    Connecting,
    Connected
}
