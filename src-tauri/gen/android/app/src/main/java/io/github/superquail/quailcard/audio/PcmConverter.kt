package io.github.superquail.quailcard.audio

import java.nio.ByteBuffer
import java.nio.ByteOrder

/** MediaCodec 输出字节到单声道浮点的转换；声道数只支持 1/2，避免错误 downmix。 */
internal object PcmConverter {
  /** Android AudioFormat.ENCODING_PCM_16BIT 的协议值；纯 JVM 单测不依赖 Android 类。 */
  const val ENCODING_PCM_16BIT = 2
  /** Android AudioFormat.ENCODING_PCM_FLOAT 的协议值。 */
  const val ENCODING_PCM_FLOAT = 4

  /**
   * 消费 buffer 当前 position..limit 的完整 PCM 帧。
   * 双声道按 (L+R)/2 降为单声道，中间结果用 Float，避免 16-bit 相加溢出。
   */
  fun toMono(buffer: ByteBuffer, channels: Int, encoding: Int): FloatArray {
    if (channels != 1 && channels != 2) {
      throw AudioDecodeException(AudioDecodeException.UNSUPPORTED, "暂不支持多声道音频")
    }
    val bytesPerSample = when (encoding) {
      ENCODING_PCM_16BIT -> 2
      ENCODING_PCM_FLOAT -> 4
      else -> throw AudioDecodeException(AudioDecodeException.UNSUPPORTED, "当前设备的音频输出格式不受支持")
    }
    val frameBytes = bytesPerSample * channels
    val bytes = buffer.remaining()
    if (bytes <= 0) return FloatArray(0)
    if (bytes % frameBytes != 0) {
      throw AudioDecodeException(AudioDecodeException.FAILED, "解码出的 PCM 数据不完整")
    }
    val frames = bytes / frameBytes
    val data = buffer.duplicate().order(ByteOrder.LITTLE_ENDIAN)
    val mono = FloatArray(frames)
    when (encoding) {
      ENCODING_PCM_16BIT -> {
        val samples = data.asShortBuffer()
        if (channels == 1) {
          for (index in 0 until frames) mono[index] = samples.get().toFloat() / 32768f
        } else {
          for (index in 0 until frames) {
            val left = samples.get().toInt()
            val right = samples.get().toInt()
            mono[index] = ((left + right) * 0.5f) / 32768f
          }
        }
      }
      ENCODING_PCM_FLOAT -> {
        val samples = data.asFloatBuffer()
        if (channels == 1) {
          for (index in 0 until frames) mono[index] = samples.get()
        } else {
          for (index in 0 until frames) {
            val left = samples.get()
            val right = samples.get()
            mono[index] = (left + right) * 0.5f
          }
        }
      }
    }
    return mono
  }
}
