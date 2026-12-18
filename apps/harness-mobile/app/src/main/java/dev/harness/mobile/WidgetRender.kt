package dev.harness.mobile

import android.content.Context
import android.view.View
import android.widget.RemoteViews

/** RemoteViews builders for the three widget sizes (design: harness-phone-widgets-v2). */
object WidgetRender {

    private const val REQ_SMALL = 100
    private const val REQ_MED_PRIMARY = 200
    private const val REQ_MED_SECONDARY = 201
    private const val REQ_MED_ROOT = 202
    private const val REQ_LARGE_ROW = 300
    private const val REQ_LARGE_ALL = 310
    private const val REQ_LARGE_ROOT = 311
    private const val LARGE_ROWS = 4

    fun small(context: Context, snap: WidgetSnapshot?, now: Long): RemoteViews {
        val v = RemoteViews(context.packageName, R.layout.widget_small)
        v.setTextViewText(R.id.header_label, context.getString(R.string.widget_harness))
        if (snap == null) {
            v.setViewVisibility(R.id.small_counts, View.GONE)
            showMessage(v, context.getString(R.string.widget_connect))
            v.setViewVisibility(R.id.small_review, View.GONE)
            v.setViewVisibility(R.id.small_footer, View.GONE)
            click(v, android.R.id.background, context, OpenHash.LIST, REQ_SMALL, listLabel(context))
            return v
        }
        if (snap.running == 0 && snap.review == 0) {
            v.setViewVisibility(R.id.small_counts, View.GONE)
            showMessage(v, context.getString(R.string.widget_all_clear))
        } else {
            v.setViewVisibility(R.id.small_counts, View.VISIBLE)
            v.setViewVisibility(R.id.small_message, View.GONE)
            v.setTextViewText(R.id.small_count, snap.running.toString())
            tint(v, R.id.small_dot, runningColor(context, snap, now))
        }
        if (snap.review > 0) {
            v.setViewVisibility(R.id.small_review, View.VISIBLE)
            v.setTextViewText(R.id.small_review, reviewCount(context, snap.review))
        } else {
            v.setViewVisibility(R.id.small_review, View.GONE)
        }
        v.setViewVisibility(R.id.small_footer, View.VISIBLE)
        v.setTextViewText(R.id.small_footer, footer(context, snap, now))
        val top = snap.sessions.firstOrNull()
        if (top != null) {
            click(v, android.R.id.background, context, OpenHash.session(top.id), REQ_SMALL, sessionLabel(context, top))
        } else {
            click(v, android.R.id.background, context, OpenHash.LIST, REQ_SMALL, listLabel(context))
        }
        return v
    }

    fun medium(context: Context, snap: WidgetSnapshot?, now: Long): RemoteViews {
        val v = RemoteViews(context.packageName, R.layout.widget_medium)
        val s = snap?.sessions?.firstOrNull()
        if (snap == null || s == null) {
            v.setTextViewText(R.id.med_project, context.getString(R.string.widget_harness))
            v.setViewVisibility(R.id.med_agent_dot, View.GONE)
            v.setTextViewText(R.id.med_agent, "")
            v.setViewVisibility(R.id.med_status_dot, View.GONE)
            v.setViewVisibility(R.id.med_status, View.GONE)
            val title = if (snap == null) R.string.widget_connect else R.string.widget_no_chats
            v.setTextViewText(R.id.med_title, context.getString(title))
            if (snap == null) {
                v.setTextViewText(R.id.med_sub, "")
            } else {
                v.setTextViewText(R.id.med_sub, footer(context, snap, now))
            }
            v.setTextViewText(R.id.med_primary, context.getString(R.string.widget_open_harness))
            click(v, R.id.med_primary, context, OpenHash.LIST, REQ_MED_PRIMARY, listLabel(context))
            v.setViewVisibility(R.id.med_secondary, View.GONE)
            click(v, android.R.id.background, context, OpenHash.LIST, REQ_MED_ROOT, listLabel(context))
            return v
        }
        val hash = OpenHash.session(s.id)
        v.setTextViewText(R.id.med_project, s.project.ifEmpty { context.getString(R.string.widget_harness) })
        tint(v, R.id.med_agent_dot, WidgetData.toneColor(s.tone))
        v.setTextViewText(R.id.med_agent, s.agent)
        status(v, context, snap, s, now, R.id.med_status_dot, R.id.med_status, R.string.widget_status_review)
        v.setTextViewText(R.id.med_title, s.title)
        v.setTextViewText(R.id.med_sub, footer(context, snap, now))
        val primary = if (s.isReview) R.string.widget_review else R.string.widget_open_chat
        v.setTextViewText(R.id.med_primary, context.getString(primary))
        click(v, R.id.med_primary, context, hash, REQ_MED_PRIMARY, sessionLabel(context, s))
        v.setViewVisibility(R.id.med_secondary, View.VISIBLE)
        click(v, R.id.med_secondary, context, OpenHash.LIST, REQ_MED_SECONDARY, listLabel(context))
        click(v, android.R.id.background, context, hash, REQ_MED_ROOT, sessionLabel(context, s))
        return v
    }

    fun large(context: Context, snap: WidgetSnapshot?, now: Long): RemoteViews {
        val v = RemoteViews(context.packageName, R.layout.widget_large)
        v.setTextViewText(R.id.header_label, context.getString(R.string.widget_harness))
        v.setViewVisibility(R.id.header_trailing, View.VISIBLE)
        v.removeAllViews(R.id.large_rows)
        click(v, R.id.large_all, context, OpenHash.LIST, REQ_LARGE_ALL, listLabel(context))
        click(v, android.R.id.background, context, OpenHash.LIST, REQ_LARGE_ROOT, listLabel(context))
        if (snap == null) {
            v.setTextViewText(R.id.header_trailing, "")
            v.setViewVisibility(R.id.large_counts, View.GONE)
            v.setViewVisibility(R.id.large_empty, View.VISIBLE)
            v.setTextViewText(R.id.large_empty, context.getString(R.string.widget_connect))
            return v
        }
        v.setTextViewText(R.id.header_trailing, footer(context, snap, now))
        v.setViewVisibility(R.id.large_counts, View.VISIBLE)
        v.setTextViewText(R.id.large_running, snap.running.toString())
        v.setTextViewText(R.id.large_review, snap.review.toString())
        tint(v, R.id.large_running_dot, runningColor(context, snap, now))
        if (snap.sessions.isEmpty()) {
            v.setViewVisibility(R.id.large_empty, View.VISIBLE)
            v.setTextViewText(R.id.large_empty, context.getString(R.string.widget_no_chats))
            return v
        }
        v.setViewVisibility(R.id.large_empty, View.GONE)
        snap.sessions.take(LARGE_ROWS).forEachIndexed { i, s ->
            v.addView(R.id.large_rows, row(context, snap, s, now, REQ_LARGE_ROW + i))
        }
        return v
    }

    private fun row(context: Context, snap: WidgetSnapshot, s: WidgetSession, now: Long, req: Int): RemoteViews {
        val r = RemoteViews(context.packageName, R.layout.widget_large_row)
        tint(r, R.id.row_agent_dot, WidgetData.toneColor(s.tone))
        r.setTextViewText(R.id.row_title, s.title)
        val sub = when {
            s.agent.isEmpty() -> s.project
            s.project.isEmpty() -> s.agent
            else -> context.getString(R.string.widget_agent_project, s.agent, s.project)
        }
        r.setTextViewText(R.id.row_sub, sub)
        status(r, context, snap, s, now, R.id.row_status_dot, R.id.row_status, R.string.widget_status_review_short)
        click(r, R.id.row_root, context, OpenHash.session(s.id), req, sessionLabel(context, s))
        return r
    }

    /** Trailing status: lime dot "Running", orange "Needs review", or the session's age. */
    private fun status(
        v: RemoteViews,
        context: Context,
        snap: WidgetSnapshot,
        s: WidgetSession,
        now: Long,
        dotId: Int,
        textId: Int,
        reviewText: Int,
    ) {
        v.setViewVisibility(textId, View.VISIBLE)
        when {
            s.isRunning -> {
                v.setViewVisibility(dotId, View.VISIBLE)
                tint(v, dotId, runningColor(context, snap, now))
                v.setTextViewText(textId, context.getString(R.string.widget_status_running))
                v.setTextColor(textId, context.getColor(R.color.widget_text))
            }
            s.isReview -> {
                v.setViewVisibility(dotId, View.VISIBLE)
                tint(v, dotId, context.getColor(R.color.widget_orange))
                v.setTextViewText(textId, context.getString(reviewText))
                v.setTextColor(textId, context.getColor(R.color.widget_orange))
            }
            else -> {
                v.setViewVisibility(dotId, View.GONE)
                v.setTextViewText(textId, WidgetData.relative(context, s.updatedAt, now))
                v.setTextColor(textId, context.getColor(R.color.widget_text3))
            }
        }
    }

    private fun showMessage(v: RemoteViews, text: String) {
        v.setViewVisibility(R.id.small_message, View.VISIBLE)
        v.setTextViewText(R.id.small_message, text)
    }

    /** Stale counts keep showing, but the live (lime) dot turns grey. */
    private fun runningColor(context: Context, snap: WidgetSnapshot, now: Long): Int =
        context.getColor(if (snap.isStale(now)) R.color.widget_grey else R.color.widget_lime)

    private fun footer(context: Context, snap: WidgetSnapshot, now: Long): String =
        if (snap.isStale(now)) {
            context.getString(R.string.widget_refresh)
        } else {
            context.getString(R.string.widget_updated, WidgetData.relative(context, snap.updatedAt, now))
        }

    private fun reviewCount(context: Context, n: Int): String =
        context.resources.getQuantityString(R.plurals.widget_review_count, n, n)

    private fun tint(v: RemoteViews, id: Int, color: Int) = v.setInt(id, "setColorFilter", color)

    private fun click(v: RemoteViews, id: Int, context: Context, hash: String, req: Int, label: String) {
        v.setOnClickPendingIntent(id, WidgetUpdater.openIntent(context, hash, req))
        v.setContentDescription(id, label)
    }

    private fun sessionLabel(context: Context, s: WidgetSession): String =
        context.getString(R.string.widget_open_session, s.title.ifEmpty { s.id })

    private fun listLabel(context: Context): String = context.getString(R.string.widget_open_list)
}
