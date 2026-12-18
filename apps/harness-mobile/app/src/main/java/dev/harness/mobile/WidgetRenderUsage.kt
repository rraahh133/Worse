package dev.harness.mobile

import android.content.Context
import android.widget.RemoteViews
import dev.harness.mobile.WidgetUi.show
import dev.harness.mobile.WidgetUi.text

/** 2x2 Usage ring (design s_quota) and 4x2 Usage limits. Both open the chat list (`#/`). */
object WidgetRenderUsage {

    private const val REQ_SMALL = 150
    private const val REQ_MEDIUM = 250
    private const val PADDING_SMALL = 28
    private const val CHROME_SMALL = 58
    private const val PADDING = 32
    private const val ROW_DP = 34
    private const val HEADER_DP = 22
    private const val MAX_ROWS = 3

    fun small(context: Context, snap: WidgetSnapshot?, now: Long, size: WidgetSize): RemoteViews {
        val v = WidgetUi.views(context, R.layout.widget_usage_small)
        WidgetUi.openList(v, android.R.id.background, context, REQ_SMALL)
        val pick = snap?.quotaBars()?.maxByOrNull { it.second.used }
        if (snap == null || pick == null) {
            show(v, R.id.us_dot, false)
            v.setTextViewText(R.id.us_label, context.getString(R.string.widget_label_usage))
            text(v, R.id.us_bar_label, "")
            show(v, R.id.us_ring, false)
            show(v, R.id.us_center, false)
            show(v, R.id.us_empty, true)
            val empty = if (snap == null) R.string.widget_not_connected else R.string.widget_no_limits
            v.setTextViewText(R.id.us_empty, context.getString(empty))
            val foot = if (snap == null) R.string.widget_connect else R.string.widget_open_harness
            text(v, R.id.us_foot, context.getString(foot))
            return v
        }
        val (quota, bar) = pick
        val stale = snap.isStale(now)
        val tone = WidgetData.toneColor(quota.tone)
        val color = WidgetUi.usageColor(context, bar.used, quota.tone)
        show(v, R.id.us_dot, true)
        WidgetUi.tint(v, R.id.us_dot, tone)
        v.setTextViewText(R.id.us_label, quota.label)
        text(v, R.id.us_bar_label, bar.label)
        show(v, R.id.us_empty, false)
        show(v, R.id.us_center, true)
        show(v, R.id.us_ring, true)
        val ring = minOf(size.width - PADDING_SMALL, size.height - PADDING_SMALL - CHROME_SMALL)
            .coerceIn(48, 120).toFloat()
        v.setImageViewBitmap(
            R.id.us_ring,
            WidgetBitmaps.ring(context, ring, ring * 9f / 84f, bar.used, color, context.getColor(R.color.widget_cell)),
        )
        v.setTextViewText(R.id.us_pct, context.getString(R.string.widget_percent, bar.used))
        val foot = when {
            stale -> context.getString(R.string.widget_refresh)
            bar.reset.isNotEmpty() -> context.getString(R.string.widget_resets, bar.reset)
            else -> ""
        }
        text(v, R.id.us_foot, foot)
        WidgetUi.dim(v, context, R.id.us_pct, stale)
        return v
    }

    fun medium(context: Context, snap: WidgetSnapshot?, now: Long, size: WidgetSize): RemoteViews {
        val v = WidgetUi.views(context, R.layout.widget_usage_medium)
        WidgetUi.openList(v, android.R.id.background, context, REQ_MEDIUM)
        v.removeAllViews(R.id.um_rows)
        val bars = snap?.quotaBars().orEmpty()
        text(v, R.id.um_trailing, snap?.let { WidgetUi.footer(context, it, now) })
        if (snap == null || bars.isEmpty()) {
            show(v, R.id.um_rows, false)
            show(v, R.id.um_empty, true)
            val msg = if (snap == null) R.string.widget_connect else R.string.widget_no_limits
            v.setTextViewText(R.id.um_empty, context.getString(msg))
            return v
        }
        show(v, R.id.um_empty, false)
        show(v, R.id.um_rows, true)
        val fs = context.resources.configuration.fontScale.coerceAtLeast(1f)
        val room = ((size.height - PADDING - HEADER_DP * fs) / (ROW_DP * fs)).toInt().coerceIn(1, MAX_ROWS)
        val barWidth = (size.width - PADDING).coerceAtLeast(40).toFloat()
        for ((quota, bar) in bars.take(room)) {
            v.addView(R.id.um_rows, row(context, quota, bar, barWidth))
        }
        return v
    }

    private fun row(context: Context, quota: WidgetQuota, bar: WidgetBar, widthDp: Float): RemoteViews {
        val r = WidgetUi.views(context, R.layout.widget_usage_row)
        val color = WidgetUi.usageColor(context, bar.used, quota.tone)
        WidgetUi.tint(r, R.id.ur_dot, WidgetData.toneColor(quota.tone))
        r.setTextViewText(R.id.ur_label, quota.label)
        text(r, R.id.ur_bar_label, bar.label)
        text(r, R.id.ur_reset, if (bar.reset.isEmpty()) "" else context.getString(R.string.widget_resets, bar.reset))
        r.setTextViewText(R.id.ur_pct, context.getString(R.string.widget_percent, bar.used))
        r.setTextColor(R.id.ur_pct, color)
        r.setImageViewBitmap(
            R.id.ur_bar,
            WidgetBitmaps.bar(context, widthDp, 5f, bar.used, color, context.getColor(R.color.widget_cell)),
        )
        return r
    }
}
