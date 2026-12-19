package io.github.superquail.quailcard.audio

import java.io.Closeable
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * 把单声道 16-bit PCM 流写成标准 16 kHz WAV。
 * 只保留 44 字节头部的占位，数据流式写盘，结束时回填长度；不得把整段音频留在内存。
 */
internal class WavWriter(file: java.io.File) : Closeable {
  private val output = RandomAccessFile(file, "rw")
  private var finished = false

  /** 已写入的 PCM 采样数；用于完成前确认确实有有效音频。 */
  var sampleCount: Long = 0
    private set

  init {
    output.setLength(0)
    output.write(ByteArray(HEADER_SIZE))
  }

  /** 追加一段 16-bit 小端 PCM；超过 RIFF 32 位长度时明确失败而不是截断。 */
  fun writeSamples(samples: ShortArray, count: Int) {
    if (count < 0 || count > samples.size) throw IllegalArgumentException("invalid sample count")
    if (count == 0) return
    val newDataBytes = (sampleCount + count) * 2L
    if (newDataBytes > MAX_DATA_BYTES) {
      throw AudioDecodeException(AudioDecodeException.FAILED, "音频过长，无法写入 WAV 文件")
    }
    val bytes = ByteArray(count * 2)
    var cursor = 0
    for (index in 0 until count) {
      val value = samples[index].toInt()
      bytes[cursor++] = (value and 0xFF).toByte()
      bytes[cursor++] = ((value shr 8) and 0xFF).toByte()
    }
    output.write(bytes)
    sampleCount += count
  }

  /** 在全部 PCM 完成后回填 RIFF/data 长度并落盘，调用方随后 close。 */
  fun finish() {
    if (finished) return
    finished = true
    output.seek(0)
    output.write(buildHeader(sampleCount * 2L))
    output.setLength(HEADER_SIZE + sampleCount * 2L)
    output.fd.sync()
  }

  /** 关闭文件；异常路径没有 finish 时由插件删除未完成的临时文件。 */
  override fun close() {
    output.close()
  }

  companion object {
    const val SAMPLE_RATE = 16000
    private const val HEADER_SIZE = 44
    private const val MAX_DATA_BYTES = 0xFFFFFFFFL - 36L

    /** 构造 canonical PCM WAV 头：1 声道、16-bit little-endian、16 kHz。 */
    private fun buildHeader(dataBytes: Long): ByteArray {
      val header = ByteBuffer.allocate(HEADER_SIZE).order(ByteOrder.LITTLE_ENDIAN)
      header.put("RIFF".toByteArray(Charsets.US_ASCII))
      header.putInt((36L + dataBytes).toInt())
      header.put("WAVEfmt ".toByteArray(Charsets.US_ASCII))
      header.putInt(16)
      header.putShort(1)
      header.putShort(1)
      header.putInt(SAMPLE_RATE)
      header.putInt(SAMPLE_RATE * 2)
      header.putShort(2)
      header.putShort(16)
      header.put("data".toByteArray(Charsets.US_ASCII))
      header.putInt(dataBytes.toInt())
      return header.array()
    }
  }
}
