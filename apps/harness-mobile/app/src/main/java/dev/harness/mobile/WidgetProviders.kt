package dev.harness.mobile

import android.app.AlarmManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.util.SizeF
import android.widget.RemoteViews
import androidx.core.os.BundleCompat

/** Shared receiver: every widget re-renders all widgets from the stored snapshot. */
open class HarnessWidgetProvider : AppWidgetProvider() {

    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        WidgetUpdater.updateAll(context)
    }

    override fun onAppWidgetOptionsChanged(
        context: Context,
        manager: AppWidgetManager,
        id: Int,
        options: Bundle?,
    ) {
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

/** 2x2 Status (class name kept so placed widgets survive). */
class WidgetSmall : HarnessWidgetProvider()

/** 2x2 Usage ring. */
class WidgetUsageSmall : HarnessWidgetProvider()

/** 4x2 Current task (class name kept). */
class WidgetMedium : HarnessWidgetProvider()

/** 4x2 Usage limits. */
class WidgetUsageMedium : HarnessWidgetProvider()

/** 4x2 Recent chats. */
class WidgetChats : HarnessWidgetProvider()

/** 4x4 Activity (class name kept). */
class WidgetLarge : HarnessWidgetProvider()

/** Widget size in dp. */
data class WidgetSize(val width: Int, val height: Int)

typealias WidgetRenderer = (Context, WidgetSnapshot?, Long, WidgetSize) -> RemoteViews

object WidgetUpdater {

    const val ACTION_TICK = "dev.harness.mobile.WIDGET_TICK"

    /** "Updated 4m ago" is baked into the RemoteViews, so re-render while the snapshot is fresh. */
    private const val TICK_MS = 5L * 60 * 1000
    private const val REQ_TICK = 1
    private const val MAX_SIZES = 4

    private class Spec(val cls: Class<*>, val fallback: WidgetSize, val render: WidgetRenderer)

    private val specs = listOf(
        Spec(WidgetSmall::class.java, WidgetSize(170, 170), WidgetRenderStatus::small),
        Spec(WidgetUsageSmall::class.java, WidgetSize(170, 170), WidgetRenderUsage::small),
        Spec(WidgetMedium::class.java, WidgetSize(364, 170), WidgetRenderStatus::medium),
        Spec(WidgetUsageMedium::class.java, WidgetSize(364, 170), WidgetRenderUsage::medium),
        Spec(WidgetChats::class.java, WidgetSize(364, 170), WidgetRenderChats::render),
        Spec(WidgetLarge::class.java, WidgetSize(364, 382), WidgetRenderActivity::render),
    )

    fun updateAll(context: Context, snapshot: WidgetSnapshot? = WidgetData.load(context)) {
        val manager = AppWidgetManager.getInstance(context) ?: return
        val now = System.currentTimeMillis()
        var any = false
        for (spec in specs) {
            val ids = manager.getAppWidgetIds(ComponentName(context, spec.cls))
            for (id in ids) {
                any = true
                manager.updateAppWidget(id, build(context, manager, id, spec, snapshot, now))
            }
        }
        scheduleTick(context, any && snapshot != null && !snapshot.isStale(now))
    }

    /**
     * 修复：大组件按固定行数渲染，4x4 时第 3 行被裁掉。现在按实际尺寸渲染：
     * API 31+ 每个上报尺寸各渲染一份（RemoteViews(Map)），旧系统按方向取 min/max 宽高。
     */
    private fun build(
        context: Context,
        manager: AppWidgetManager,
        id: Int,
        spec: Spec,
        snap: WidgetSnapshot?,
        now: Long,
    ): RemoteViews {
        val options = manager.getAppWidgetOptions(id)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && options != null) {
            val sizes = BundleCompat.getParcelableArrayList(
                options,
                AppWidgetManager.OPTION_APPWIDGET_SIZES,
                SizeF::class.java,
            )?.filter { it.width > 0f && it.height > 0f }?.distinct()?.take(MAX_SIZES)
            if (!sizes.isNullOrEmpty()) {
                return RemoteViews(
                    sizes.associateWith {
                        spec.render(context, snap, now, WidgetSize(it.width.toInt(), it.height.toInt()))
                    },
                )
            }
        }
        return spec.render(context, snap, now, legacySize(context, options, spec.fallback))
    }

    /** Portrait: width = min width, height = max height; landscape the other way round. */
    private fun legacySize(context: Context, options: Bundle?, fallback: WidgetSize): WidgetSize {
        if (options == null) return fallback
        val portrait =
            context.resources.configuration.orientation != Configuration.ORIENTATION_LANDSCAPE
        val w = options.getInt(
            if (portrait) AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH else AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH,
        )
        val h = options.getInt(
            if (portrait) AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT else AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT,
        )
        return WidgetSize(if (w > 0) w else fallback.width, if (h > 0) h else fallback.height)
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
