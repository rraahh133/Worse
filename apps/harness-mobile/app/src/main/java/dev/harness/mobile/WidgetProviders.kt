package dev.harness.mobile

import android.app.AlarmManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.SystemClock
import android.widget.RemoteViews

/** Shared receiver: every size re-renders all widgets from the stored snapshot. */
open class HarnessWidgetProvider : AppWidgetProvider() {

    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        WidgetUpdater.updateAll(context)
    }

    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == WidgetUpdater.ACTION_TICK) {
            WidgetUpdater.updateAll(context)
            return
        }
        super.onReceive(context, intent)
    }
}

class WidgetSmall : HarnessWidgetProvider()

class WidgetMedium : HarnessWidgetProvider()

class WidgetLarge : HarnessWidgetProvider()

object WidgetUpdater {

    const val ACTION_TICK = "dev.harness.mobile.WIDGET_TICK"

    /** "Updated 4m ago" is baked into the RemoteViews, so re-render while the snapshot is fresh. */
    private const val TICK_MS = 5L * 60 * 1000
    private const val REQ_TICK = 1

    private val providers: List<Pair<Class<*>, (Context, WidgetSnapshot?, Long) -> RemoteViews>> =
        listOf(
            WidgetSmall::class.java to WidgetRender::small,
            WidgetMedium::class.java to WidgetRender::medium,
            WidgetLarge::class.java to WidgetRender::large,
        )

    fun updateAll(context: Context, snapshot: WidgetSnapshot? = WidgetData.load(context)) {
        val manager = AppWidgetManager.getInstance(context) ?: return
        val now = System.currentTimeMillis()
        var any = false
        for ((cls, render) in providers) {
            val ids = manager.getAppWidgetIds(ComponentName(context, cls))
            if (ids.isEmpty()) continue
            any = true
            manager.updateAppWidget(ids, render(context, snapshot, now))
        }
        scheduleTick(context, any && snapshot != null && !snapshot.isStale(now))
    }

    private fun scheduleTick(context: Context, on: Boolean) {
        val alarms = context.getSystemService(AlarmManager::class.java) ?: return
        val intent = Intent(context, WidgetSmall::class.java).setAction(ACTION_TICK)
        val pending = PendingIntent.getBroadcast(
            context,
            REQ_TICK,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        if (on) {
            // Inexact and non-waking: it only needs to be right when someone looks at the screen.
            alarms.set(AlarmManager.ELAPSED_REALTIME, SystemClock.elapsedRealtime() + TICK_MS, pending)
        } else {
            alarms.cancel(pending)
        }
    }

    /** Opens [MainActivity] on [hash]; [requestCode] keeps each tap target's PendingIntent distinct. */
    fun openIntent(context: Context, hash: String, requestCode: Int): PendingIntent {
        val intent = Intent(context, MainActivity::class.java)
            .putExtra(MainActivity.EXTRA_OPEN_HASH, hash)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        return PendingIntent.getActivity(
            context,
            requestCode,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
    }
}
