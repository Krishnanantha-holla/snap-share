package com.example.phonelink

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.widget.Button
import android.widget.EditText
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import com.example.phonelink.service.PhoneLinkService

class MainActivity : AppCompatActivity() {
    private lateinit var statusText: TextView
    private lateinit var hostInput: EditText
    private lateinit var deviceIdInput: EditText
    private lateinit var deviceNameInput: EditText
    private lateinit var clipboardInput: EditText

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        statusText = findViewById(R.id.statusText)
        hostInput = findViewById(R.id.hostInput)
        deviceIdInput = findViewById(R.id.deviceIdInput)
        deviceNameInput = findViewById(R.id.deviceNameInput)
        clipboardInput = findViewById(R.id.clipboardInput)

        val defaultId = Settings.Secure.getString(contentResolver, Settings.Secure.ANDROID_ID)
            ?.takeIf { it.isNotBlank() }
            ?: Build.MODEL

        hostInput.setText("192.168.1.20")
        deviceIdInput.setText(defaultId)
        deviceNameInput.setText(Build.MODEL)

        maybeRequestNotificationPermission()

        findViewById<Button>(R.id.startServiceButton).setOnClickListener {
            val host = hostInput.text.toString().trim()
            val deviceId = deviceIdInput.text.toString().trim().ifBlank { defaultId }
            val deviceName = deviceNameInput.text.toString().trim().ifBlank { Build.MODEL }

            PhoneLinkService.start(
                context = applicationContext,
                host = host,
                port = 7878,
                deviceId = deviceId,
                deviceName = deviceName
            )

            statusText.text = "Service started. Trying to connect to Ubuntu $host:7878"
        }

        findViewById<Button>(R.id.sendBatteryButton).setOnClickListener {
            val deviceId = deviceIdInput.text.toString().trim().ifBlank { defaultId }
            PhoneLinkService.sendBatteryTest(applicationContext, deviceId = deviceId, percent = 78)
            statusText.text = "Sent battery test packet"
        }

        findViewById<Button>(R.id.sendMediaButton).setOnClickListener {
            val deviceId = deviceIdInput.text.toString().trim().ifBlank { defaultId }
            PhoneLinkService.sendMediaTest(
                context = applicationContext,
                deviceId = deviceId,
                title = "Demo Track",
                artist = "Demo Artist",
                isPlaying = true
            )
            statusText.text = "Sent media test packet"
        }

        findViewById<Button>(R.id.sendClipboardButton).setOnClickListener {
            val deviceId = deviceIdInput.text.toString().trim().ifBlank { defaultId }
            val text = clipboardInput.text.toString().ifBlank { "Clipboard from Android demo" }
            PhoneLinkService.sendClipboardTest(applicationContext, deviceId = deviceId, text = text)
            statusText.text = "Sent clipboard_sync packet"
        }
    }

    private fun maybeRequestNotificationPermission() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) {
            return
        }
        ActivityCompat.requestPermissions(this, arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1001)
    }
}
