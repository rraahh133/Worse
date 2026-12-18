package dev.harness.mobile

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import androidx.core.graphics.ColorUtils
import androidx.core.graphics.createBitmap
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * Anti-aliased shapes RemoteViews cannot draw itself (usage ring, progress bars, hourly chart).
 * Sizes are in dp and rendered at the screen density so nothing gets scaled by the launcher.
 */
object WidgetBitmaps {

    private const val MAX_DP = 480
    private const val FAINT = 0x22
    private const val EMPTY = 0x10
    private const val LIME_SHARE = 0.6f

    private fun density(context: Context) = context.resources.displayMetrics.density

    private fun px(context: Context, dp: Float) = max(1, (dp.coerceAtMost(MAX_DP.toFloat()) * density(context)).roundToInt())

    private fun paint(color: Int) = Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = color }

    /** Circular gauge: [track] full circle, [color] arc from 12 o'clock for [used] percent. */
    fun ring(context: Context, sizeDp: Float, strokeDp: Float, used: Int, color: Int, track: Int): Bitmap {
        val size = px(context, sizeDp)
        val stroke = strokeDp * density(context)
        val bmp = createBitmap(size, size)
        val canvas = Canvas(bmp)
        val inset = stroke / 2f + 1f
        val oval = RectF(inset, inset, size - inset, size - inset)
        val p = paint(track).apply {
            style = Paint.Style.STROKE
            strokeWidth = stroke
            strokeCap = Paint.Cap.ROUND
        }
        canvas.drawOval(oval, p)
        if (used > 0) {
            p.color = color
            canvas.drawArc(oval, -90f, 360f * used.coerceAtMost(100) / 100f, false, p)
        }
        return bmp
    }

    /** Thin rounded progress bar. */
    fun bar(context: Context, widthDp: Float, heightDp: Float, used: Int, color: Int, track: Int): Bitmap {
        val w = px(context, widthDp)
        val h = px(context, heightDp)
        val bmp = createBitmap(w, h)
        val canvas = Canvas(bmp)
        val r = h / 2f
        canvas.drawRoundRect(RectF(0f, 0f, w.toFloat(), h.toFloat()), r, r, paint(track))
        if (used > 0) {
            val fill = max(h.toFloat(), w * used.coerceAtMost(100) / 100f)
            canvas.drawRoundRect(RectF(0f, 0f, fill, h.toFloat()), r, r, paint(color))
        }
        return bmp
    }

    /**
     * Hourly activity: 24 rounded bars over [barsDp] dp, labels "00 06 12 18 now" below. Bars at
     * 60 % of the busiest hour or more, and the current hour, are [accent]; the rest faint.
     */
    @Suppress("LongParameterList")
    fun chart(
        context: Context,
        widthDp: Float,
        barsDp: Float,
        hours: List<Int>,
        currentHour: Int,
        accent: Int,
        labelColor: Int,
        nowLabel: String,
    ): Bitmap {
        val d = density(context)
        val labelPx = 11f * d
        val w = px(context, widthDp)
        val barsH = barsDp * d
        val h = (barsH + labelPx + 6f * d).roundToInt()
        val bmp = createBitmap(w, h)
        val canvas = Canvas(bmp)
        val unit = w / (24f + 23f * 0.4f)
        val gap = unit * 0.4f
        val top = hours.maxOrNull() ?: 0
        val minH = 3f * d
        val bar = paint(accent)
        val faint = paint(ColorUtils.setAlphaComponent(0xFFEBEBF5.toInt(), FAINT))
        val empty = paint(ColorUtils.setAlphaComponent(0xFFEBEBF5.toInt(), EMPTY))
        for (i in 0 until 24) {
            val v = hours.getOrElse(i) { 0 }
            val bh = if (top <= 0) minH else max(minH, v.toFloat() / top * barsH)
            val x = i * (unit + gap)
            val p = when {
                i == currentHour -> bar
                v > 0 && v >= top * LIME_SHARE -> bar
                v > 0 -> faint
                else -> empty
            }
            val r = unit * 0.3f
            canvas.drawRoundRect(RectF(x, barsH - bh, x + unit, barsH), r, r, p)
        }
        val text = paint(labelColor).apply { textSize = labelPx }
        val baseline = h - 2f * d
        val nowX = currentHour.coerceIn(0, 23) * (unit + gap) + unit / 2f
        val nowW = text.measureText(nowLabel)
        val nowLeft = (nowX - nowW / 2f).coerceIn(0f, w - nowW)
        for (i in intArrayOf(0, 6, 12, 18)) {
            val x = i * (unit + gap)
            val label = i.toString().padStart(2, '0')
            val lw = text.measureText(label)
            // "now" wins when the two labels would overlap.
            if (x + lw + 4f * d > nowLeft && x < nowLeft + nowW + 4f * d) continue
            canvas.drawText(label, x, baseline, text)
        }
        canvas.drawText(nowLabel, nowLeft, baseline, text)
        return bmp
    }
}
