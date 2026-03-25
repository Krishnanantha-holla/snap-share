# Ubuntu ↔ Android Companion Protocol (MVP)

Transport: TCP over same Wi-Fi network, newline-delimited JSON packets.

Ubuntu server bind address: `0.0.0.0:7878`

## Handshake

Android sends first packet:

```json
{"type":"hello","device_id":"pixel8-123","device_name":"Pixel 8 Pro","version":"0.1.0","capabilities":["battery","media","notifications","clipboard","file_share"]}
```

Ubuntu responds:

```json
{"type":"hello_ack","server":"ubuntu-phone-link","session_id":"session-abc123","require_bluetooth_pairing":false}
```

## Android → Ubuntu Messages

### Battery

```json
{"type":"battery_status","device_id":"pixel8-123","percent":82}
```

### Media Status

```json
{"type":"media_status","device_id":"pixel8-123","title":"Song","artist":"Artist","is_playing":true}
```

### Notification

```json
{"type":"notification","device_id":"pixel8-123","title":"WhatsApp","body":"New message"}
```

### File Offer

```json
{"type":"file_offer","device_id":"pixel8-123","file_name":"photo.jpg","size_bytes":345678}
```

### Clipboard Sync

```json
{"type":"clipboard_sync","device_id":"pixel8-123","text":"Copied text"}
```

Android sends this whenever local clipboard text changes.

### Heartbeat

```json
{"type":"pong"}
```

## Ubuntu → Android Messages

### Media Control

```json
{"type":"media_control","action":"play_pause"}
```

Actions: `previous`, `play_pause`, `next`

### File Share Request

```json
{"type":"file_share_request","file_name":"sample.txt","size_bytes":1024}
```

### Clipboard Push

```json
{"type":"clipboard_push","text":"Copied on Ubuntu"}
```

Ubuntu sends this when user triggers "Send Ubuntu Clipboard".

### Ping

```json
{"type":"ping"}
```

### Generic Acknowledgement

```json
{"type":"ack","message":"file_offer_received:photo.jpg"}
```

### Error

```json
{"type":"error","message":"reason"}
```

## Android implementation hints

- Keep one persistent TCP socket to Ubuntu `IP:7878`.
- Send `hello` immediately after connect.
- Use `BufferedReader.readLine()` and `BufferedWriter.write(json + "\n")`.
- Serialize/deserialze with Kotlinx Serialization or Moshi/Gson.
- Reconnect with exponential backoff when disconnected.
- For bidirectional clipboard, listen to Android clipboard changes and send `clipboard_sync`, and apply incoming `clipboard_push` to Android clipboard.
