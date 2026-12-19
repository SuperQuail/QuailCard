package io.github.superquail.quailcard.audio

import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.sin

/** 重采样输出接收器；实现方必须在 accept 返回前消费数组，resampler 会复用内部临时数组。 */
internal fun interface FloatBlockSink {
  fun accept(samples: FloatArray, count: Int)
}

/**
 * 面向 16 kHz 单声道 ASR 的流式窗函数 sinc 重采样器。
 *
 * 以 Blackman 窗低通避免降采样混叠，按有理数相位直接计算每个输出点；
 * 输出序号用 Long 计算，长时间音频不会因浮点步进积累漂移。
 * 只处理单声道浮点输入，跨任意的输入分块保持滤波状态与相位连续。
 */
internal class MonoResampler(
  private val inputRate: Int,
  private val outputRate: Int = 16000
) {
  private val passthrough = inputRate == outputRate
  private val divisor = gcd(inputRate, outputRate)
  private val halfWidth = maxOf(32, ceil(inputRate / 1000.0).toInt())
  private val phases: Array<FloatArray> =
    if (passthrough) emptyArray() else Array(outputRate / divisor) { phase -> buildCoefficients(phase) }

  private var pending = FloatArray(0)
  private var pendingStart = 0L
  private var received = 0L
  private var nextOutput = 0L
  private var finished = false
  private val scratch = FloatArray(256)
  private var scratchFill = 0

  init {
    if (inputRate !in 8000..192000 || outputRate <= 0) {
      throw AudioDecodeException(AudioDecodeException.UNSUPPORTED, "当前设备的输出采样率不受支持")
    }
  }

  /** 追加任意长度的单声道浮点输入；可能同步输出零个或多个块。 */
  fun push(samples: FloatArray, count: Int, sink: FloatBlockSink) {
    if (finished) throw IllegalStateException("resampler already finished")
    if (count < 0 || count > samples.size) throw IllegalArgumentException("invalid sample count")
    if (passthrough) {
      if (count > 0) sink.accept(samples, count)
      return
    }
    if (count == 0) return
    val merged = FloatArray(pending.size + count)
    pending.copyInto(merged)
    samples.copyInto(merged, pending.size, 0, count)
    pending = merged
    received += count.toLong()
    drain(sink, padded = false)
    trim()
    flushScratch(sink)
  }

  /** 输入结束后补零 flush 滤波器尾部，使输出采样数与输入时长一致。 */
  fun finish(sink: FloatBlockSink) {
    if (finished) return
    finished = true
    if (passthrough) return
    val tail = FloatArray(halfWidth + 1)
    val merged = FloatArray(pending.size + tail.size)
    pending.copyInto(merged)
    pending = merged
    drain(sink, padded = true)
    flushScratch(sink)
    pending = FloatArray(0)
  }

  /** 尽可能消费已有输入；padded 时按输入总帧数限制输出，并允许尾部读零。 */
  private fun drain(sink: FloatBlockSink, padded: Boolean) {
    val target = if (padded) (received * outputRate) / inputRate else Long.MAX_VALUE
    while (nextOutput < target) {
      val numerator = nextOutput * inputRate.toLong()
      val centerFloor = numerator / outputRate
      val rightEdge = centerFloor + halfWidth - pendingStart
      if (rightEdge >= pending.size.toLong()) break
      val phaseIndex = ((numerator % outputRate) / divisor).toInt()
      val coefficients = phases[phaseIndex]
      var sum = 0f
      var sourceIndex = centerFloor - halfWidth - pendingStart
      for (tap in coefficients.indices) {
        if (sourceIndex >= 0L && sourceIndex < pending.size.toLong()) {
          sum += coefficients[tap] * pending[sourceIndex.toInt()]
        }
        sourceIndex += 1L
      }
      scratch[scratchFill++] = sum
      if (scratchFill == scratch.size) {
        sink.accept(scratch, scratchFill)
        scratchFill = 0
      }
      nextOutput += 1L
    }
  }

  /** 丢掉下一次输出不再需要的旧输入，避免待处理数组随音频无限增长。 */
  private fun trim() {
    val nextCenter = (nextOutput * inputRate.toLong()) / outputRate
    val keepFrom = maxOf(0L, nextCenter - halfWidth)
    val drop = minOf(keepFrom - pendingStart, pending.size.toLong()).toInt()
    if (drop <= 0) return
    pending = if (drop == pending.size) FloatArray(0) else pending.copyOfRange(drop, pending.size)
    pendingStart += drop.toLong()
  }

  /** 把临时数组里剩余的输出交给调用方并清空。 */
  private fun flushScratch(sink: FloatBlockSink) {
    if (scratchFill > 0) {
      sink.accept(scratch, scratchFill)
      scratchFill = 0
    }
  }

  /** 为一个有理数相位预计算归一化的低通 sinc 系数表。 */
  private fun buildCoefficients(phase: Int): FloatArray {
    val fraction = phase.toDouble() * divisor / outputRate
    val cutoff = CUTOFF_RATIO * minOf(inputRate, outputRate) / inputRate
    val coefficients = FloatArray(halfWidth * 2 + 1)
    var sum = 0.0
    for (tap in -halfWidth..halfWidth) {
      val distance = tap - fraction
      if (abs(distance) > halfWidth) continue
      val window = 0.42 + 0.5 * cos(PI * distance / halfWidth) + 0.08 * cos(2.0 * PI * distance / halfWidth)
      val x = 2.0 * cutoff * distance
      val sinc = if (abs(x) < 1e-12) 1.0 else sin(PI * x) / (PI * x)
      val value = 2.0 * cutoff * sinc * window
      coefficients[tap + halfWidth] = value.toFloat()
      sum += value
    }
    if (sum <= 1e-12) throw AudioDecodeException(AudioDecodeException.FAILED, "无法初始化音频重采样器")
    for (index in coefficients.indices) coefficients[index] = (coefficients[index] / sum).toFloat()
    return coefficients
  }

  companion object {
    /** 截止频率相对较低采样率的比例；留出过渡带，保护 16 kHz 的 8 kHz Nyquist。 */
    private const val CUTOFF_RATIO = 0.42

    /** 两个采样率的最大公约数；用于把有理数相位压到互质步长。 */
    private fun gcd(left: Int, right: Int): Int {
      var a = left
      var b = right
      while (b != 0) {
        val remainder = a % b
        a = b
        b = remainder
      }
      return a
    }
  }
}
