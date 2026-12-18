package dev.harness.mobile

import android.content.Context
import android.util.Log
import android.webkit.JavascriptInterface

/**
 * `window.HarnessWidgets.update(json)`: the web client pushes the widget snapshot while the app is
 * open. Runs on the WebView's JavaBridge thread; malformed input is dropped (logged, no throw).
 */
class WidgetBridge(private val context: Context) {

    @JavascriptInterface
    fun update(json: String?) {
        val raw = json.orEmpty()
        if (raw.length >= WidgetData.MAX_JSON) {
            Log.w(TAG, "snapshot too large (${raw.length} chars)")
            return
        }
        val snapshot = WidgetData.parse(raw)
        if (snapshot == null) {
            Log.w(TAG, "malformed snapshot ignored")
            return
        }
        runCatching {
            WidgetData.save(context, raw)
            WidgetUpdater.updateAll(context, snapshot)
        }.onFailure { Log.w(TAG, "widget update failed: ${it.javaClass.simpleName}") }
    }

    private companion object {
        const val TAG = "HarnessWidgets"
    }
}
