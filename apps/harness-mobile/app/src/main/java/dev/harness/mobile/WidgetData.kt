package dev.harness.mobile

import android.content.Context
import android.content.Intent
import androidx.core.content.edit
import androidx.core.graphics.toColorInt
import org.json.JSONObject

/**
 * Home-screen widget snapshot pushed by the web client through [WidgetBridge] (contract v1).
 * Android has no data of its own: the widgets show the last snapshot and say when it is stale.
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

data class WidgetSnapshot(
    val updatedAt: Long,
    val connected: Boolean,
    val host: String,
    val running: Int,
    val review: Int,
    val sessions: List<WidgetSession>,
) {
    /** Counts may be outdated: the page has not pushed for 30 min or lost the desktop. */
    fun isStale(now: Long): Boolean = !connected || now - updatedAt > STALE_MS

    companion object {
        const val STALE_MS = 30L * 60 * 1000
    }
}

object WidgetData {

    const val PREFS = "harness_widgets"
    const val KEY_SNAPSHOT = "snapshot"
    const val MAX_JSON = 64 * 1024
    private const val MAX_SESSIONS = 5
    private const val MAX_TEXT = 200
    private val SESSION_ID = Regex("^[A-Za-z0-9_-]{1,80}$")
    private val STATES = setOf("review", "running", "idle")

    /** @return the parsed snapshot, or null when [raw] is not a valid v1 snapshot. */
    fun parse(raw: String?): WidgetSnapshot? {
        if (raw.isNullOrEmpty() || raw.length >= MAX_JSON) return null
        val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return null
        if (obj.optInt("v", 0) != 1) return null
        val list = obj.optJSONArray("sessions")
        val sessions = ArrayList<WidgetSession>()
        if (list != null) {
            for (i in 0 until list.length()) {
                if (sessions.size >= MAX_SESSIONS) break
                val s = list.optJSONObject(i) ?: continue
                val id = s.optString("id")
                if (!SESSION_ID.matches(id)) continue
                val state = s.optString("state").takeIf { it in STATES } ?: "idle"
                sessions += WidgetSession(
                    id = id,
                    title = text(s, "title"),
                    project = text(s, "project"),
                    agent = text(s, "agent"),
                    tone = text(s, "tone"),
                    state = state,
                    updatedAt = s.optLong("updatedAt", 0L),
                )
            }
        }
        return WidgetSnapshot(
            updatedAt = obj.optLong("updatedAt", 0L),
            connected = obj.optBoolean("connected", false),
            host = text(obj, "host"),
            running = obj.optInt("running", 0).coerceAtLeast(0),
            review = obj.optInt("review", 0).coerceAtLeast(0),
            sessions = sessions,
        )
    }

    private fun text(obj: JSONObject, key: String): String {
        if (obj.isNull(key)) return ""
        return obj.optString(key).trim().take(MAX_TEXT)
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

    /** Agent dot colour for a session `tone`. */
    fun toneColor(tone: String): Int = when (tone) {
        "claude" -> "#E27D58".toColorInt()
        "codex" -> "#7CD4B0".toColorInt()
        "deepseek" -> "#6384FF".toColorInt()
        "agy" -> "#B299FF".toColorInt()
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
