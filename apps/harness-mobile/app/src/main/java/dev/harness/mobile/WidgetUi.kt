package dev.harness.mobile

import android.content.Context
import android.os.SystemClock
import android.view.View
import android.widget.RemoteViews

/** Helpers shared by the widget renderers (design: harness-phone-widgets-v2). */
object WidgetUi {

    private const val WARN_USED = 75
    private const val ALERT_USED = 90

    fun views(context: Context, layout: Int): RemoteViews = RemoteViews(context.packageName, layout)

    fun tint(v: RemoteViews, id: Int, color: Int) = v.setInt(id, "setColorFilter", color)

    fun show(v: RemoteViews, id: Int, visible: Boolean) =
        v.setViewVisibility(id, if (visible) View.VISIBLE else View.GONE)

    /** Sets [text] and hides the view when it is empty. */
    fun text(v: RemoteViews, id: Int, text: CharSequence?) {
        show(v, id, !text.isNullOrEmpty())
        v.setTextViewText(id, text ?: "")
    }

    /**
     * Stale snapshots stay readable but the headline text is dimmed. 修复：View.setAlpha(float) 不能经
     * RemoteViews 调用（启动器会报错），所以改用文字颜色变暗。
     */
    fun dim(v: RemoteViews, context: Context, id: Int, stale: Boolean) =
        v.setTextColor(id, context.getColor(if (stale) R.color.widget_text2 else R.color.widget_text))

    fun click(v: RemoteViews, id: Int, context: Context, hash: String, req: Int, label: String) {
        v.setOnClickPendingIntent(id, WidgetUpdater.openIntent(context, hash, req))
        v.setContentDescription(id, label)
    }

    fun openSession(v: RemoteViews, id: Int, context: Context, s: WidgetSession, req: Int) =
        click(v, id, context, OpenHash.session(s.id), req, sessionLabel(context, s))

    fun openList(v: RemoteViews, id: Int, context: Context, req: Int) =
        click(v, id, context, OpenHash.LIST, req, context.getString(R.string.widget_open_list))

    /** Open [s] when there is one, else the chat list. */
    fun open(v: RemoteViews, id: Int, context: Context, s: WidgetSession?, req: Int) =
        if (s != null) openSession(v, id, context, s, req) else openList(v, id, context, req)

    private fun sessionLabel(context: Context, s: WidgetSession): String =
        context.getString(R.string.widget_open_session, s.title.ifEmpty { s.id })

    /** Live elapsed time ("04:18") ticking in the launcher; hidden when [live] is false. */
    fun elapsed(v: RemoteViews, id: Int, since: Long, now: Long, live: Boolean) {
        if (!live || since <= 0L) {
            show(v, id, false)
            return
        }
        val base = SystemClock.elapsedRealtime() - (now - since).coerceAtLeast(0L)
        v.setChronometer(id, base, null, true)
        show(v, id, true)
    }

    /** Lime while fresh, grey once the snapshot is stale. */
    fun liveColor(context: Context, snap: WidgetSnapshot, now: Long): Int =
        context.getColor(if (snap.isStale(now)) R.color.widget_grey else R.color.widget_lime)

    /** Agent colour, orange from 75 %, red from 90 %. */
    fun usageColor(context: Context, used: Int, tone: String): Int = when {
        used >= ALERT_USED -> context.getColor(R.color.widget_red)
        used >= WARN_USED -> context.getColor(R.color.widget_orange)
        else -> WidgetData.toneColor(tone)
    }

    fun footer(context: Context, snap: WidgetSnapshot, now: Long): String =
        if (snap.isStale(now)) {
            context.getString(R.string.widget_refresh)
        } else {
            context.getString(R.string.widget_updated, WidgetData.relative(context, snap.updatedAt, now))
        }

    fun agentProject(context: Context, agent: String, project: String): String = when {
        agent.isEmpty() -> project
        project.isEmpty() -> agent
        else -> context.getString(R.string.widget_agent_project, agent, project)
    }

    /** A session row (dot, title, "agent · project", status) that opens its chat. */
    fun row(context: Context, snap: WidgetSnapshot, s: WidgetSession, now: Long, req: Int): RemoteViews {
        val r = views(context, R.layout.widget_large_row)
        tint(r, R.id.row_agent_dot, WidgetData.toneColor(s.tone))
        r.setTextViewText(R.id.row_title, s.title.ifEmpty { s.id })
        text(r, R.id.row_sub, agentProject(context, s.agent, s.project))
        status(r, context, snap, s, now, R.id.row_status_dot, R.id.row_status)
        openSession(r, R.id.row_root, context, s, req)
        return r
    }

    /** Trailing status: lime dot "Running", orange "Review", or the session's age. */
    fun status(
        v: RemoteViews,
        context: Context,
        snap: WidgetSnapshot,
        s: WidgetSession,
        now: Long,
        dotId: Int,
        textId: Int,
    ) {
        v.setViewVisibility(textId, View.VISIBLE)
        when {
            s.isRunning -> {
                val color = liveColor(context, snap, now)
                show(v, dotId, true)
                tint(v, dotId, color)
                v.setTextViewText(textId, context.getString(R.string.widget_status_running))
                v.setTextColor(textId, color)
            }
            s.isReview -> {
                show(v, dotId, true)
                tint(v, dotId, context.getColor(R.color.widget_orange))
                v.setTextViewText(textId, context.getString(R.string.widget_status_review_short))
                v.setTextColor(textId, context.getColor(R.color.widget_orange))
            }
            else -> {
                show(v, dotId, false)
                v.setTextViewText(textId, WidgetData.relative(context, s.updatedAt, now))
                v.setTextColor(textId, context.getColor(R.color.widget_text3))
            }
        }
    }
}
