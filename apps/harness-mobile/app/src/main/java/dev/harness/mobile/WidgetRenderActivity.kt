package dev.harness.mobile

import android.content.Context
import android.widget.RemoteViews
import dev.harness.mobile.WidgetUi.show
import java.util.Calendar

/** 4x4 Activity (design l_activity): counts, hourly chart, latest chats and two plan bars. */
object WidgetRenderActivity {

    private const val REQ_ROOT = 300
    private const val REQ_ROW = 310
    private const val MAX_ROWS = 3

    // Vertical budget in dp (text parts are multiplied by the font scale).
    private const val PADDING = 32f
    private const val HEADER = 20f
    private const val COUNTS = 58f
    private const val CHART_BARS = 52f
    private const val CHART = CHART_BARS + 30f
    private const val SEPARATOR = 11f
    private const val QUOTAS = 20f
    private const val ROW = 46f
    private const val QUOTA_LABEL = 70f
    private const val QUOTA_GAP = 22f

    fun render(context: Context, snap: WidgetSnapshot?, now: Long, size: WidgetSize): RemoteViews {
        val v = WidgetUi.views(context, R.layout.widget_large)
        v.removeAllViews(R.id.act_rows)
        WidgetUi.openList(v, android.R.id.background, context, REQ_ROOT)
        show(v, R.id.header_trailing, true)
        if (snap == null) {
            v.setTextViewText(R.id.header_label, context.getString(R.string.widget_harness))
            v.setTextViewText(R.id.header_trailing, "")
            for (id in intArrayOf(R.id.act_counts, R.id.act_chart, R.id.act_sep, R.id.act_rows, R.id.act_quotas)) {
                show(v, id, false)
            }
            show(v, R.id.act_empty, true)
            v.setTextViewText(R.id.act_empty, context.getString(R.string.widget_connect))
            return v
        }
        val stale = snap.isStale(now)
        val project = snap.current?.session?.project?.ifEmpty { null }
            ?: snap.sessions.firstOrNull()?.project?.ifEmpty { null }
            ?: snap.host.ifEmpty { null }
            ?: context.getString(R.string.widget_harness)
        v.setTextViewText(R.id.header_label, project)
        v.setTextViewText(
            R.id.header_trailing,
            if (stale) context.getString(R.string.widget_refresh) else context.getString(R.string.widget_today),
        )
        show(v, R.id.act_counts, true)
        v.setTextViewText(R.id.act_running, snap.running.toString())
        v.setTextColor(R.id.act_running, WidgetUi.liveColor(context, snap, now))
        v.setTextViewText(R.id.act_review, snap.review.toString())
        v.setTextViewText(R.id.act_done, snap.doneToday.toString())

        val bars = snap.quotaBars().take(2)
        val plan = plan(context, size, snap.sessions.size, bars.isNotEmpty())
        show(v, R.id.act_chart, plan.chart)
        if (plan.chart) {
            val hour = Calendar.getInstance().apply { timeInMillis = now }.get(Calendar.HOUR_OF_DAY)
            v.setImageViewBitmap(
                R.id.act_chart,
                WidgetBitmaps.chart(
                    context,
                    (size.width - PADDING).coerceAtLeast(120f),
                    CHART_BARS,
                    snap.hours,
                    hour,
                    WidgetUi.liveColor(context, snap, now),
                    context.getColor(R.color.widget_text3),
                    context.getString(R.string.widget_now),
                ),
            )
        }
        show(v, R.id.act_sep, plan.rows > 0)
        show(v, R.id.act_empty, snap.sessions.isEmpty())
        if (snap.sessions.isEmpty()) v.setTextViewText(R.id.act_empty, context.getString(R.string.widget_no_chats))
        show(v, R.id.act_rows, plan.rows > 0)
        snap.sessions.take(plan.rows).forEachIndexed { i, s ->
            v.addView(R.id.act_rows, WidgetUi.row(context, snap, s, now, REQ_ROW + i))
        }
        quotas(v, context, size, bars, plan.quotas)
        WidgetUi.dim(v, context, R.id.act_done, stale)
        return v
    }

    private class Plan(val chart: Boolean, val rows: Int, val quotas: Boolean)

    /**
     * 修复：4x4 时第 3 行被裁掉。按实际高度决定显示多少行；空间不够先隐藏图表，再隐藏额度条。
     */
    private fun plan(context: Context, size: WidgetSize, sessions: Int, hasQuotas: Boolean): Plan {
        val fs = context.resources.configuration.fontScale.coerceAtLeast(1f)
        val row = ROW * fs
        var avail = size.height - PADDING - HEADER * fs - COUNTS * fs - SEPARATOR
        var quotas = hasQuotas
        if (quotas) avail -= QUOTAS * fs
        val want = minOf(sessions, MAX_ROWS)
        var chart = true
        var rows = ((avail - CHART) / row).toInt()
        if (rows < minOf(want, 1)) {
            chart = false
            rows = (avail / row).toInt()
        }
        if (rows < minOf(want, 1) && quotas) {
            quotas = false
            rows = ((avail + QUOTAS * fs) / row).toInt()
        }
        return Plan(chart, rows.coerceIn(0, want), quotas)
    }

    private fun quotas(
        v: RemoteViews,
        context: Context,
        size: WidgetSize,
        bars: List<Pair<WidgetQuota, WidgetBar>>,
        visible: Boolean,
    ) {
        show(v, R.id.act_quotas, visible)
        if (!visible) return
        val slots = arrayOf(R.id.act_q1_label to R.id.act_q1_bar, R.id.act_q2_label to R.id.act_q2_bar)
        val width = ((size.width - PADDING - QUOTA_GAP) / 2f - QUOTA_LABEL).coerceAtLeast(24f)
        slots.forEachIndexed { i, (label, bar) ->
            val pair = bars.getOrNull(i)
            show(v, label, pair != null)
            show(v, bar, pair != null)
            if (pair == null) return@forEachIndexed
            val (q, b) = pair
            val name = if (b.label.isEmpty()) q.label else context.getString(R.string.widget_quota_label, q.label, b.label)
            v.setTextViewText(label, name)
            val color = WidgetUi.usageColor(context, b.used, q.tone)
            v.setImageViewBitmap(
                bar,
                WidgetBitmaps.bar(context, width, 5f, b.used, color, context.getColor(R.color.widget_cell)),
            )
        }
    }
}
