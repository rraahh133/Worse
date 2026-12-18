package dev.harness.mobile

import android.content.Context
import android.widget.RemoteViews
import dev.harness.mobile.WidgetUi.show
import dev.harness.mobile.WidgetUi.text

/** 2x2 Status (design s_live / s_review / s_idle) and 4x2 Current task (m_current / m_review). */
object WidgetRenderStatus {

    private const val REQ_SMALL = 100
    private const val REQ_SMALL_REVIEW = 101
    private const val REQ_MED_ROOT = 200
    private const val REQ_MED_REVIEW = 201
    private const val REQ_MED_OPEN = 202
    private const val MAX_BADGE = 9

    private val DOTS = intArrayOf(R.id.st_dot1, R.id.st_dot2, R.id.st_dot3)
    private val STEPS = intArrayOf(R.id.cur_step1, R.id.cur_step2, R.id.cur_step3)

    @Suppress("UNUSED_PARAMETER")
    fun small(context: Context, snap: WidgetSnapshot?, now: Long, size: WidgetSize): RemoteViews {
        val v = WidgetUi.views(context, R.layout.widget_small)
        v.setTextViewText(R.id.header_label, context.getString(R.string.widget_harness))
        show(v, R.id.st_badge, false)
        show(v, R.id.st_ring, false)
        val stale = snap?.isStale(now) ?: false
        WidgetUi.dim(v, context, R.id.st_count, stale)
        WidgetUi.dim(v, context, R.id.st_idle_title, stale)
        val target = when {
            snap == null -> idle(v, context, null, now)
            snap.review > 0 -> review(v, context, snap, now)
            snap.running > 0 -> live(v, context, snap, now)
            else -> idle(v, context, snap, now)
        }
        WidgetUi.open(v, android.R.id.background, context, target, REQ_SMALL)
        return v
    }

    private fun mode(v: RemoteViews, id: Int) {
        show(v, R.id.st_live, id == R.id.st_live)
        show(v, R.id.st_review, id == R.id.st_review)
        show(v, R.id.st_idle, id == R.id.st_idle)
    }

    private fun review(v: RemoteViews, context: Context, snap: WidgetSnapshot, now: Long): WidgetSession? {
        mode(v, R.id.st_review)
        v.setTextViewText(R.id.header_label, context.getString(R.string.widget_review))
        show(v, R.id.st_badge, true)
        v.setTextViewText(R.id.st_badge, if (snap.review > MAX_BADGE) "9+" else snap.review.toString())
        val cur = snap.current?.takeIf { it.session.isReview }
        val target = cur?.session ?: snap.sessions.firstOrNull { it.isReview }
        val approval = cur?.approval
        text(v, R.id.st_cmd, approval?.tool ?: target?.title)
        val agent = approval?.agent?.ifEmpty { null } ?: target?.agent?.ifEmpty { null }
        val line = when {
            snap.isStale(now) -> context.getString(R.string.widget_refresh)
            approval == null -> context.getString(R.string.widget_needs_review)
            agent != null -> context.getString(R.string.widget_wants_command, agent)
            else -> context.getString(R.string.widget_wants_command_generic)
        }
        v.setTextViewText(R.id.st_review_text, line)
        WidgetUi.open(v, R.id.st_review_btn, context, target, REQ_SMALL_REVIEW)
        return target
    }

    private fun live(v: RemoteViews, context: Context, snap: WidgetSnapshot, now: Long): WidgetSession? {
        mode(v, R.id.st_live)
        val stale = snap.isStale(now)
        show(v, R.id.st_ring, !stale)
        v.setTextViewText(R.id.st_count, snap.running.toString())
        val cur = snap.current?.takeIf { it.session.isRunning }
        val step = cur?.steps?.lastOrNull { it.status == "running" }
        val running = snap.sessions.filter { it.isRunning }
        text(v, R.id.st_live_sub, step?.title ?: cur?.session?.title ?: running.firstOrNull()?.title)
        DOTS.forEachIndexed { i, id ->
            val s = running.getOrNull(i)
            show(v, id, s != null)
            if (s != null) WidgetUi.tint(v, id, WidgetData.toneColor(s.tone))
        }
        WidgetUi.elapsed(v, R.id.st_elapsed, cur?.since ?: 0L, now, cur != null && !stale)
        text(v, R.id.st_note, if (stale) context.getString(R.string.widget_refresh) else "")
        return cur?.session ?: running.firstOrNull()
    }

    private fun idle(v: RemoteViews, context: Context, snap: WidgetSnapshot?, now: Long): WidgetSession? {
        mode(v, R.id.st_idle)
        if (snap == null) {
            show(v, R.id.st_check, false)
            v.setTextViewText(R.id.st_idle_title, context.getString(R.string.widget_not_connected))
            text(v, R.id.st_idle_sub, context.getString(R.string.widget_connect))
            text(v, R.id.st_idle_foot, "")
            return null
        }
        show(v, R.id.st_check, true)
        v.setTextViewText(R.id.st_idle_title, context.getString(R.string.widget_all_clear))
        val done = snap.doneToday
        text(v, R.id.st_idle_sub, context.resources.getQuantityString(R.plurals.widget_done_today, done, done))
        val last = snap.sessions.maxOfOrNull { it.updatedAt }?.takeIf { it > 0 }
        val foot = when {
            snap.isStale(now) -> context.getString(R.string.widget_refresh)
            last != null -> context.getString(R.string.widget_last_turn, WidgetData.relative(context, last, now))
            else -> ""
        }
        text(v, R.id.st_idle_foot, foot)
        return null
    }

    // ---- 4x2 Current task ------------------------------------------------------------------

    fun medium(context: Context, snap: WidgetSnapshot?, now: Long, size: WidgetSize): RemoteViews {
        val v = WidgetUi.views(context, R.layout.widget_medium)
        show(v, R.id.cur_steps, false)
        show(v, R.id.cur_working, false)
        show(v, R.id.cur_cmd, false)
        show(v, R.id.cur_buttons, false)
        show(v, R.id.cur_elapsed, false)
        text(v, R.id.cur_sub, "")
        val cur = snap?.current
        val target = when {
            snap == null -> fallback(v, context, null, now)
            cur != null && cur.session.isReview -> review(v, context, snap, cur, now)
            cur != null && cur.session.isRunning -> running(v, context, snap, cur, now, size)
            else -> fallback(v, context, snap, now)
        }
        WidgetUi.dim(v, context, R.id.cur_title, snap?.isStale(now) ?: false)
        WidgetUi.open(v, android.R.id.background, context, target, REQ_MED_ROOT)
        return v
    }

    private fun header(v: RemoteViews, context: Context, s: WidgetSession?) {
        v.setTextViewText(R.id.cur_project, s?.project?.ifEmpty { null } ?: context.getString(R.string.widget_harness))
        show(v, R.id.cur_agent_dot, !s?.agent.isNullOrEmpty())
        if (s != null) WidgetUi.tint(v, R.id.cur_agent_dot, WidgetData.toneColor(s.tone))
        v.setTextViewText(R.id.cur_agent, s?.agent ?: "")
    }

    private fun headerStatus(v: RemoteViews, color: Int?, label: String) {
        show(v, R.id.cur_status_dot, color != null)
        show(v, R.id.cur_status, color != null)
        if (color == null) return
        WidgetUi.tint(v, R.id.cur_status_dot, color)
        v.setTextViewText(R.id.cur_status, label)
        v.setTextColor(R.id.cur_status, color)
    }

    private fun review(
        v: RemoteViews,
        context: Context,
        snap: WidgetSnapshot,
        cur: WidgetCurrent,
        now: Long,
    ): WidgetSession {
        val s = cur.session
        header(v, context, s)
        headerStatus(v, context.getColor(R.color.widget_orange), context.getString(R.string.widget_status_review))
        val approval = cur.approval
        if (approval != null) {
            v.setTextViewText(R.id.cur_title, context.getString(R.string.widget_run_command))
            text(v, R.id.cur_cmd, approval.tool)
        } else {
            v.setTextViewText(R.id.cur_title, s.title.ifEmpty { s.id })
            text(v, R.id.cur_working, context.getString(R.string.widget_needs_review))
        }
        if (snap.isStale(now)) text(v, R.id.cur_sub, context.getString(R.string.widget_refresh))
        // 小组件不能代替用户批准（中继端到端加密），两个按钮都只打开对话。
        show(v, R.id.cur_buttons, true)
        WidgetUi.openSession(v, R.id.cur_btn_review, context, s, REQ_MED_REVIEW)
        WidgetUi.openSession(v, R.id.cur_btn_open, context, s, REQ_MED_OPEN)
        return s
    }

    private fun running(
        v: RemoteViews,
        context: Context,
        snap: WidgetSnapshot,
        cur: WidgetCurrent,
        now: Long,
        size: WidgetSize,
    ): WidgetSession {
        val s = cur.session
        val stale = snap.isStale(now)
        header(v, context, s)
        headerStatus(v, WidgetUi.liveColor(context, snap, now), context.getString(R.string.widget_status_running))
        WidgetUi.elapsed(v, R.id.cur_elapsed, cur.since, now, !stale)
        v.setTextViewText(R.id.cur_title, s.title.ifEmpty { s.id })
        // 高度不足时少显示步骤，避免内容被裁剪。
        val room = if (size.height < 140 || stale) 2 else 3
        val steps = cur.steps.takeLast(room)
        if (steps.isEmpty()) {
            text(v, R.id.cur_working, context.getString(R.string.widget_working))
        } else {
            show(v, R.id.cur_steps, true)
            STEPS.forEachIndexed { i, id ->
                val step = steps.getOrNull(i)
                show(v, id, step != null)
                if (step != null) step(v, context, step, id)
            }
        }
        if (stale) text(v, R.id.cur_sub, context.getString(R.string.widget_refresh))
        return s
    }

    private fun step(v: RemoteViews, context: Context, step: WidgetStep, id: Int) {
        val icon = when (step.status) {
            "running" -> R.drawable.widget_step_running
            "failed" -> R.drawable.widget_step_failed
            else -> R.drawable.widget_step_done
        }
        v.setTextViewCompoundDrawablesRelative(id, icon, 0, 0, 0)
        v.setTextViewText(id, step.title)
        v.setTextColor(
            id,
            context.getColor(if (step.status == "running") R.color.widget_text else R.color.widget_text2),
        )
    }

    private fun fallback(v: RemoteViews, context: Context, snap: WidgetSnapshot?, now: Long): WidgetSession? {
        val s = snap?.sessions?.firstOrNull()
        header(v, context, s)
        if (snap != null && s != null) {
            WidgetUi.status(v, context, snap, s, now, R.id.cur_status_dot, R.id.cur_status)
        } else {
            headerStatus(v, null, "")
        }
        when {
            snap == null -> {
                v.setTextViewText(R.id.cur_title, context.getString(R.string.widget_not_connected))
                text(v, R.id.cur_sub, context.getString(R.string.widget_connect))
            }
            s == null -> {
                v.setTextViewText(R.id.cur_title, context.getString(R.string.widget_nothing_running))
                text(v, R.id.cur_sub, WidgetUi.footer(context, snap, now))
            }
            else -> {
                v.setTextViewText(R.id.cur_title, s.title.ifEmpty { s.id })
                text(v, R.id.cur_working, context.getString(R.string.widget_nothing_running))
                text(v, R.id.cur_sub, WidgetUi.footer(context, snap, now))
            }
        }
        return s
    }
}
