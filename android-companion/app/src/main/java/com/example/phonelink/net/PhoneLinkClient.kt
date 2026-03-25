package com.example.phonelink.net

import com.example.phonelink.protocol.ClientMessage
import com.example.phonelink.protocol.ConnectionState
import com.example.phonelink.protocol.ServerMessage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.io.BufferedReader
import java.io.BufferedWriter
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.atomic.AtomicReference

class PhoneLinkClient {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val json = Json {
        ignoreUnknownKeys = true
        classDiscriminator = "type"
        encodeDefaults = true
    }

    private val _connectionState = MutableStateFlow(ConnectionState.Disconnected)
    val connectionState: StateFlow<ConnectionState> = _connectionState.asStateFlow()

    private val _incoming = MutableSharedFlow<ServerMessage>(extraBufferCapacity = 64)
    val incoming: SharedFlow<ServerMessage> = _incoming.asSharedFlow()

    private val writerRef = AtomicReference<BufferedWriter?>(null)

    fun connect(
        host: String,
        port: Int,
        deviceId: String,
        deviceName: String,
        capabilities: List<String> = listOf("battery", "media", "notifications", "clipboard", "file_share")
    ) {
        scope.launch {
            var attempt = 0
            while (isActive) {
                try {
                    _connectionState.value = ConnectionState.Connecting

                    val socket = withContext(Dispatchers.IO) {
                        Socket().apply {
                            connect(InetSocketAddress(host, port), 5_000)
                            tcpNoDelay = true
                            keepAlive = true
                        }
                    }

                    val reader = BufferedReader(InputStreamReader(socket.getInputStream()))
                    val writer = BufferedWriter(OutputStreamWriter(socket.getOutputStream()))
                    writerRef.set(writer)

                    send(
                        ClientMessage.Hello(
                            deviceId = deviceId,
                            deviceName = deviceName,
                            capabilities = capabilities
                        )
                    )

                    _connectionState.value = ConnectionState.Connected
                    attempt = 0

                    while (isActive) {
                        val line = withContext(Dispatchers.IO) { reader.readLine() } ?: break
                        parseIncoming(line)?.let { message ->
                            _incoming.tryEmit(message)
                            if (message is ServerMessage.Ping) {
                                send(ClientMessage.Pong)
                            }
                        }
                    }
                } catch (_: Exception) {
                } finally {
                    writerRef.getAndSet(null)?.runCatching { flush() }
                    _connectionState.value = ConnectionState.Disconnected
                }

                attempt += 1
                val delayMs = (1_000L * (1 shl (attempt.coerceAtMost(5) - 1))).coerceAtMost(30_000L)
                delay(delayMs)
            }
        }
    }

    fun disconnect() {
        writerRef.getAndSet(null)?.runCatching { close() }
        _connectionState.value = ConnectionState.Disconnected
        scope.cancel()
    }

    fun send(message: ClientMessage) {
        scope.launch {
            val encoded = json.encodeToString(ClientMessage.serializer(), message)
            val writer = writerRef.get() ?: return@launch
            runCatching {
                withContext(Dispatchers.IO) {
                    writer.write(encoded)
                    writer.newLine()
                    writer.flush()
                }
            }
        }
    }

    private fun parseIncoming(raw: String): ServerMessage? {
        return runCatching {
            val root = json.parseToJsonElement(raw)
            val type = root.jsonObject["type"]?.jsonPrimitive?.content
            when (type) {
                "hello_ack" -> json.decodeFromJsonElement<ServerMessage.HelloAck>(root)
                "media_control" -> json.decodeFromJsonElement<ServerMessage.MediaControl>(root)
                "file_share_request" -> json.decodeFromJsonElement<ServerMessage.FileShareRequest>(root)
                "clipboard_push" -> json.decodeFromJsonElement<ServerMessage.ClipboardPush>(root)
                "ping" -> ServerMessage.Ping
                "ack" -> json.decodeFromJsonElement<ServerMessage.Ack>(root)
                "error" -> json.decodeFromJsonElement<ServerMessage.Error>(root)
                else -> null
            }
        }.getOrNull()
    }
}
