package com.example.phonelink.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.IBinder
import android.provider.Settings
import androidx.core.app.NotificationCompat
import com.example.phonelink.net.PhoneLinkClient
import com.example.phonelink.protocol.ClientMessage
import com.example.phonelink.protocol.ServerMessage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

class PhoneLinkService : Service() {
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val client = PhoneLinkClient()
    private var inboundJob: Job? = null
    private var clipboardManager: ClipboardManager? = null
    private var currentDeviceId: String = Build.MODEL
    private var suppressClipboardEcho = false
    private var lastClipboardText: String? = null
    private val clipboardListener = ClipboardManager.OnPrimaryClipChangedListener {
        val manager = clipboardManager ?: return@OnPrimaryClipChangedListener
        if (suppressClipboardEcho) return@OnPrimaryClipChangedListener

        val clip = manager.primaryClip ?: return@OnPrimaryClipChangedListener
        if (clip.itemCount == 0) return@OnPrimaryClipChangedListener

        val text = clip.getItemAt(0).coerceToText(this@PhoneLinkService)?.toString().orEmpty()
        if (text.isBlank() || text == lastClipboardText) return@OnPrimaryClipChangedListener

        lastClipboardText = text
        syncClipboard(currentDeviceId, text)
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        createNotificationChannel()
        startForeground(NOTIFICATION_ID, buildNotification("Starting phone link"))
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_SEND_BATTERY_TEST -> {
                val deviceId = intent.getStringExtra(EXTRA_DEVICE_ID).orEmpty().ifBlank { currentDeviceId }
                val percent = intent.getIntExtra(EXTRA_BATTERY_PERCENT, 77)
                reportBattery(deviceId = deviceId, percent = percent)
                return START_STICKY
            }

            ACTION_SEND_MEDIA_TEST -> {
                val deviceId = intent.getStringExtra(EXTRA_DEVICE_ID).orEmpty().ifBlank { currentDeviceId }
                val title = intent.getStringExtra(EXTRA_MEDIA_TITLE).orEmpty().ifBlank { "Demo Song" }
                val artist = intent.getStringExtra(EXTRA_MEDIA_ARTIST).orEmpty().ifBlank { "Demo Artist" }
                val isPlaying = intent.getBooleanExtra(EXTRA_MEDIA_PLAYING, true)
                reportMedia(deviceId = deviceId, title = title, artist = artist, isPlaying = isPlaying)
                return START_STICKY
            }

            ACTION_SEND_CLIPBOARD_TEST -> {
                val deviceId = intent.getStringExtra(EXTRA_DEVICE_ID).orEmpty().ifBlank { currentDeviceId }
                val text = intent.getStringExtra(EXTRA_CLIPBOARD_TEXT).orEmpty().ifBlank { "Clipboard from Android test" }
                syncClipboard(deviceId = deviceId, text = text)
                return START_STICKY
            }
        }

        val host = intent?.getStringExtra(EXTRA_HOST).orEmpty().ifBlank { "192.168.1.10" }
        val port = intent?.getIntExtra(EXTRA_PORT, 7878) ?: 7878
        val fallbackId = Settings.Secure.getString(contentResolver, Settings.Secure.ANDROID_ID)
            ?.takeIf { it.isNotBlank() }
            ?: Build.MODEL
        val deviceId = intent?.getStringExtra(EXTRA_DEVICE_ID).orEmpty().ifBlank { fallbackId }
        val deviceName = intent?.getStringExtra(EXTRA_DEVICE_NAME).orEmpty().ifBlank { Build.MODEL }
        currentDeviceId = deviceId
        startClipboardBridge()

        client.connect(host = host, port = port, deviceId = deviceId, deviceName = deviceName)

        inboundJob?.cancel()
        inboundJob = serviceScope.launch {
            client.incoming.collectLatest { message ->
                when (message) {
                    is ServerMessage.HelloAck -> updateNotification("Connected: ${message.server}")
                    is ServerMessage.MediaControl -> handleMediaControl(message.action)
                    is ServerMessage.FileShareRequest -> handleFileShareRequest(message.fileName, message.sizeBytes)
                    is ServerMessage.ClipboardPush -> applyClipboardFromUbuntu(message.text)
                    is ServerMessage.Ping -> client.send(ClientMessage.Pong)
                    is ServerMessage.Ack -> Unit
                    is ServerMessage.Error -> updateNotification("Error: ${message.message}")
                }
            }
        }

        return START_STICKY
    }

    override fun onDestroy() {
        inboundJob?.cancel()
        clipboardManager?.removePrimaryClipChangedListener(clipboardListener)
        serviceScope.cancel()
        client.disconnect()
        super.onDestroy()
    }

    fun reportBattery(deviceId: String, percent: Int) {
        client.send(ClientMessage.BatteryStatus(deviceId = deviceId, percent = percent.coerceIn(0, 100)))
    }

    fun reportMedia(deviceId: String, title: String, artist: String?, isPlaying: Boolean) {
        client.send(
            ClientMessage.MediaStatus(
                deviceId = deviceId,
                title = title,
                artist = artist,
                isPlaying = isPlaying
            )
        )
    }

    fun reportNotification(deviceId: String, title: String, body: String) {
        client.send(ClientMessage.Notification(deviceId = deviceId, title = title, body = body))
    }

    fun syncClipboard(deviceId: String, text: String) {
        client.send(ClientMessage.ClipboardSync(deviceId = deviceId, text = text))
    }

    fun sendFileOffer(deviceId: String, fileName: String, sizeBytes: Long) {
        client.send(
            ClientMessage.FileOffer(
                deviceId = deviceId,
                fileName = fileName,
                sizeBytes = sizeBytes
            )
        )
    }

    private fun handleMediaControl(action: String) {
        updateNotification("Media command: $action")
    }

    private fun handleFileShareRequest(fileName: String, sizeBytes: Long) {
        updateNotification("File share request: $fileName (${sizeBytes / 1024} KB)")
    }

    private fun startClipboardBridge() {
        val manager = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        clipboardManager = manager
        manager.removePrimaryClipChangedListener(clipboardListener)
        manager.addPrimaryClipChangedListener(clipboardListener)
    }

    private fun applyClipboardFromUbuntu(text: String) {
        if (text.isBlank()) return

        val manager = clipboardManager ?: run {
            startClipboardBridge()
            clipboardManager
        } ?: return

        if (text == lastClipboardText) return

        suppressClipboardEcho = true
        manager.setPrimaryClip(ClipData.newPlainText("phone_link", text))
        lastClipboardText = text
        updateNotification("Clipboard synced from Ubuntu")

        serviceScope.launch {
            delay(250)
            suppressClipboardEcho = false
        }
    }

    private fun buildNotification(content: String): Notification {
        val launchIntent = packageManager.getLaunchIntentForPackage(packageName)
        val pendingIntent = PendingIntent.getActivity(
            this,
            0,
            launchIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setContentTitle("Phone Link Companion")
            .setContentText(content)
            .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
            .setOngoing(true)
            .setContentIntent(pendingIntent)
            .build()
    }

    private fun updateNotification(content: String) {
        val manager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        manager.notify(NOTIFICATION_ID, buildNotification(content))
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val channel = NotificationChannel(
            CHANNEL_ID,
            "Phone Link Companion",
            NotificationManager.IMPORTANCE_LOW
        )
        manager.createNotificationChannel(channel)
    }

    companion object {
        private const val CHANNEL_ID = "phone_link_companion"
        private const val NOTIFICATION_ID = 101

        const val ACTION_SEND_BATTERY_TEST = "com.example.phonelink.action.SEND_BATTERY_TEST"
        const val ACTION_SEND_MEDIA_TEST = "com.example.phonelink.action.SEND_MEDIA_TEST"
        const val ACTION_SEND_CLIPBOARD_TEST = "com.example.phonelink.action.SEND_CLIPBOARD_TEST"

        const val EXTRA_HOST = "extra_host"
        const val EXTRA_PORT = "extra_port"
        const val EXTRA_DEVICE_ID = "extra_device_id"
        const val EXTRA_DEVICE_NAME = "extra_device_name"
        const val EXTRA_BATTERY_PERCENT = "extra_battery_percent"
        const val EXTRA_MEDIA_TITLE = "extra_media_title"
        const val EXTRA_MEDIA_ARTIST = "extra_media_artist"
        const val EXTRA_MEDIA_PLAYING = "extra_media_playing"
        const val EXTRA_CLIPBOARD_TEXT = "extra_clipboard_text"

        fun start(
            context: Context,
            host: String,
            port: Int = 7878,
            deviceId: String,
            deviceName: String
        ) {
            val intent = Intent(context, PhoneLinkService::class.java)
                .putExtra(EXTRA_HOST, host)
                .putExtra(EXTRA_PORT, port)
                .putExtra(EXTRA_DEVICE_ID, deviceId)
                .putExtra(EXTRA_DEVICE_NAME, deviceName)

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun sendBatteryTest(context: Context, deviceId: String, percent: Int = 77) {
            val intent = Intent(context, PhoneLinkService::class.java)
                .setAction(ACTION_SEND_BATTERY_TEST)
                .putExtra(EXTRA_DEVICE_ID, deviceId)
                .putExtra(EXTRA_BATTERY_PERCENT, percent)

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun sendMediaTest(
            context: Context,
            deviceId: String,
            title: String,
            artist: String,
            isPlaying: Boolean = true
        ) {
            val intent = Intent(context, PhoneLinkService::class.java)
                .setAction(ACTION_SEND_MEDIA_TEST)
                .putExtra(EXTRA_DEVICE_ID, deviceId)
                .putExtra(EXTRA_MEDIA_TITLE, title)
                .putExtra(EXTRA_MEDIA_ARTIST, artist)
                .putExtra(EXTRA_MEDIA_PLAYING, isPlaying)

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun sendClipboardTest(context: Context, deviceId: String, text: String) {
            val intent = Intent(context, PhoneLinkService::class.java)
                .setAction(ACTION_SEND_CLIPBOARD_TEST)
                .putExtra(EXTRA_DEVICE_ID, deviceId)
                .putExtra(EXTRA_CLIPBOARD_TEXT, text)

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }
    }
}
