package dev.harness.mobile

import android.content.Context
import android.widget.RemoteViews
import dev.harness.mobile.WidgetUi.show

/** 4x2 Recent chats: header plus as many session rows as fit (what the medium widget showed in v1). */
object WidgetRenderChats {

    private const val REQ_ROOT = 400
    private const val REQ_ROW = 410
    private const val PADDING = 32
    private const val HEADER_DP = 24
    private const val ROW_DP = 44
    private const val MAX_ROWS = 3

    fun render(context: Context, snap: WidgetSnapshot?, now: Long, size: WidgetSize): RemoteViews {
        val v = WidgetUi.views(context, R.layout.widget_chats)
        v.removeAllViews(R.id.ch_rows)
        WidgetUi.openList(v, android.R.id.background, context, REQ_ROOT)
        val label = snap?.host?.ifEmpty { null } ?: context.getString(R.string.widget_harness)
        v.setTextViewText(R.id.header_label, label)
        WidgetUi.text(v, R.id.header_trailing, snap?.let { WidgetUi.footer(context, it, now) })
        if (snap == null || snap.sessions.isEmpty()) {
            show(v, R.id.ch_rows, false)
            show(v, R.id.ch_empty, true)
            val msg = if (snap == null) R.string.widget_connect else R.string.widget_no_chats
            v.setTextViewText(R.id.ch_empty, context.getString(msg))
            return v
        }
        show(v, R.id.ch_empty, false)
        show(v, R.id.ch_rows, true)
        val fs = context.resources.configuration.fontScale.coerceAtLeast(1f)
        val room = ((size.height - PADDING - HEADER_DP * fs) / (ROW_DP * fs)).toInt().coerceIn(1, MAX_ROWS)
        snap.sessions.take(room).forEachIndexed { i, s ->
            v.addView(R.id.ch_rows, WidgetUi.row(context, snap, s, now, REQ_ROW + i))
        }
        return v
    }
}
