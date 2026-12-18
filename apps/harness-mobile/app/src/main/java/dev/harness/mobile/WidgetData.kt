package dev.harness.mobile

import android.content.Context
import android.content.Intent
import androidx.core.content.edit
import androidx.core.graphics.toColorInt
import org.json.JSONArray
import org.json.JSONObject

/**
 * Home-screen widget snapshot pushed by the web client through [WidgetBridge] (contract v2, v1 still
 * accepted with the v2 fields empty). Android has no data of its own: the widgets show the last
 * snapshot and say when it is stale.
 */
data class WidgetSession(
    val id: String,
    val title: String,
    val project: String,
    val agent: String,
    val tone: String,
    val state: String,
    val updatedAt: Long,
) {
    val isRunning: Boolean get() = state == "running"
    val isReview: Boolean get() = state == "review"
}

/** One tool step of the lead chat's last turn: `done`, `running` or `failed`. */
data class WidgetStep(val title: String, val status: String)

/** A pending permission request; widgets only show it (approving needs the end-to-end relay). */
data class WidgetApproval(val tool: String, val agent: String)

/** The lead chat (running or waiting for review) with its last steps. */
data class WidgetCurrent(
    val session: WidgetSession,
    val since: Long,
    val steps: List<WidgetStep>,
    val approval: WidgetApproval?,
)

data class WidgetBar(val label: String, val used: Int, val reset: String)

data class WidgetQuota(val id: String, val label: String, val tone: String, val bars: List<WidgetBar>)

data class WidgetSnapshot(
    val updatedAt: Long,
    val connected: Boolean,
    val host: String,
    val running: Int,
    val review: Int,
    val sessions: List<WidgetSession>,
    val doneToday: Int = 0,
    val hours: List<Int> = List(24) { 0 },
    val current: WidgetCurrent? = null,
    val quotas: List<WidgetQuota> = emptyList(),
) {
    /** Counts may be outdated: the page has not pushed for 30 min or lost the desktop. */
    fun isStale(now: Long): Boolean = !connected || now - updatedAt > STALE_MS

    /** Every (quota, bar) pair; first bar of each quota first, so short lists mix agents. */
    fun quotaBars(): List<Pair<WidgetQuota, WidgetBar>> {
        val first = quotas.map { it to it.bars.first() }
        val rest = quotas.flatMap { q -> q.bars.drop(1).map { q to it } }
        return first + rest
    }

    companion object {
        const val STALE_MS = 30L * 60 * 1000
    }
}

object WidgetData {

    const val PREFS = "harness_widgets"
    const val KEY_SNAPSHOT = "snapshot"
    const val MAX_JSON = 64 * 1024
    private const val MAX_SESSIONS = 5
    private const val MAX_STEPS = 3
    private const val MAX_QUOTAS = 4
    private const val MAX_BARS = 3
    private const val MAX_TEXT = 200
    private const val MAX_HOUR = 100_000
    private val SESSION_ID = Regex("^[A-Za-z0-9_-]{1,80}$")
    private val STATES = setOf("review", "running", "idle")
    private val STEP_STATES = setOf("done", "running", "failed")

    /** @return the parsed snapshot, or null when [raw] is not a valid v1/v2 snapshot. */
    fun parse(raw: String?): WidgetSnapshot? {
        if (raw.isNullOrEmpty() || raw.length >= MAX_JSON) return null
        val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return null
        if (obj.optInt("v", 0) !in 1..2) return null
        val sessions = ArrayList<WidgetSession>()
        val list = obj.optJSONArray("sessions")
        if (list != null) {
            for (i in 0 until list.length()) {
                if (sessions.size >= MAX_SESSIONS) break
                sessions += session(list.optJSONObject(i)) ?: continue
            }
        }
        return WidgetSnapshot(
            updatedAt = obj.optLong("updatedAt", 0L),
            connected = obj.optBoolean("connected", false),
            host = text(obj, "host"),
            running = obj.optInt("running", 0).coerceAtLeast(0),
            review = obj.optInt("review", 0).coerceAtLeast(0),
            sessions = sessions,
            doneToday = obj.optInt("doneToday", 0).coerceAtLeast(0),
            hours = hours(obj.optJSONArray("hours")),
            current = current(obj.optJSONObject("current")),
            quotas = quotas(obj.optJSONArray("quotas")),
        )
    }

    private fun session(s: JSONObject?): WidgetSession? {
        if (s == null) return null
        val id = s.optString("id")
        if (!SESSION_ID.matches(id)) return null
        return WidgetSession(
            id = id,
            title = text(s, "title"),
            project = text(s, "project"),
            agent = text(s, "agent"),
            tone = text(s, "tone"),
            state = s.optString("state").takeIf { it in STATES } ?: "idle",
            updatedAt = s.optLong("updatedAt", 0L),
        )
    }

    private fun current(obj: JSONObject?): WidgetCurrent? {
        val s = session(obj) ?: return null
        val steps = ArrayList<WidgetStep>()
        val list = obj?.optJSONArray("steps")
        if (list != null) {
            for (i in 0 until list.length()) {
                if (steps.size >= MAX_STEPS) break
                val step = list.optJSONObject(i) ?: continue
                val title = text(step, "title")
                if (title.isEmpty()) continue
                val status = step.optString("status").takeIf { it in STEP_STATES } ?: "done"
                steps += WidgetStep(title, status)
            }
        }
        val approval = obj?.optJSONObject("approval")?.let { a ->
            val tool = text(a, "tool")
            if (tool.isEmpty()) null else WidgetApproval(tool, text(a, "agent"))
        }
        val since = obj?.optLong("since", 0L) ?: 0L
        return WidgetCurrent(s, if (since > 0) since else s.updatedAt, steps, approval)
    }

    private fun hours(list: JSONArray?): List<Int> = List(24) { i ->
        if (list == null || i >= list.length()) 0 else list.optInt(i, 0).coerceIn(0, MAX_HOUR)
    }

    private fun quotas(list: JSONArray?): List<WidgetQuota> {
        val out = ArrayList<WidgetQuota>()
        if (list == null) return out
        for (i in 0 until list.length()) {
            if (out.size >= MAX_QUOTAS) break
            val q = list.optJSONObject(i) ?: continue
            val bars = ArrayList<WidgetBar>()
            val raw = q.optJSONArray("bars") ?: continue
            for (j in 0 until raw.length()) {
                if (bars.size >= MAX_BARS) break
                val b = raw.optJSONObject(j) ?: continue
                val used = b.optDouble("used", Double.NaN)
                if (used.isNaN() || used.isInfinite()) continue
                bars += WidgetBar(
                    label = text(b, "label").take(24),
                    used = Math.round(used).toInt().coerceIn(0, 100),
                    reset = text(b, "reset").take(40),
                )
            }
            if (bars.isEmpty()) continue
            val label = text(q, "label").take(40).ifEmpty { text(q, "id").take(40) }
            out += WidgetQuota(text(q, "id").take(60), label, text(q, "tone"), bars)
        }
        return out
    }

    private fun text(obj: JSONObject, key: String): String {
        if (obj.isNull(key)) return ""
        val value = obj.opt(key)
        if (value !is String) return ""
        return value.trim().take(MAX_TEXT)
    }

    fun load(context: Context): WidgetSnapshot? = parse(
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY_SNAPSHOT, null),
    )

    fun save(context: Context, raw: String) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit { putString(KEY_SNAPSHOT, raw) }
    }

    /** "just now", "4m ago", "2h ago", "3d ago". */
    fun relative(context: Context, at: Long, now: Long): String {
        val minutes = ((now - at).coerceAtLeast(0L) / 60_000L).toInt()
        return when {
            minutes < 1 -> context.getString(R.string.widget_just_now)
            minutes < 60 -> context.getString(R.string.widget_minutes_ago, minutes)
            minutes < 24 * 60 -> context.getString(R.string.widget_hours_ago, minutes / 60)
            else -> context.getString(R.string.widget_days_ago, minutes / (24 * 60))
        }
    }

    /** Agent dot colour for a session or quota `tone`. */
    fun toneColor(tone: String): Int = when (tone) {
        "claude" -> "#E27D58".toColorInt()
        "codex" -> "#7CD4B0".toColorInt()
        "deepseek" -> "#6384FF".toColorInt()
        "agy", "gemini" -> "#B299FF".toColorInt()
        else -> "#8E8E93".toColorInt()
    }
}

/** The `location.hash` a widget tap asks [MainActivity] to open. */
object OpenHash {

    const val LIST = "#/"
    private val VALID = Regex("^#/(s/[A-Za-z0-9_-]{1,80})?$")

    fun session(id: String): String = "#/s/$id"

    fun isValid(hash: String?): Boolean = hash != null && VALID.matches(hash)

    /** @return the validated hash carried by [intent], or null. */
    fun from(intent: Intent?): String? =
        intent?.getStringExtra(MainActivity.EXTRA_OPEN_HASH)?.takeIf { isValid(it) }
}
