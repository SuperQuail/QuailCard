package io.github.superquail.quailcard.audio

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.file.Files
import kotlin.math.PI
import kotlin.math.sin
import kotlin.math.sqrt

/** 不依赖 Android 运行时的纯 DSP/WAV 单测；JVM Gradle test 可直接执行。 */
class AudioPcmPipelineTest {
  /** 收集重采样结果；必须复制 Block，因 MonoResampler 复用临时缓冲。 */
  private class Collector : FloatBlockSink {
    val values = ArrayList<Float>()
    override fun accept(samples: FloatArray, count: Int) {
      for (index in 0 until count) values.add(samples[index])
    }
  }

  private fun tone(rate: Int, frequency: Double, frames: Int, amplitude: Float = 0.5f): FloatArray {
    return FloatArray(frames) { index ->
      (amplitude * sin(2.0 * PI * frequency * index / rate)).toFloat()
    }
  }

  private fun rms(values: List<Float>, from: Int, until: Int): Double {
    var sum = 0.0
    for (index in from until until) { val value = values[index].toDouble(); sum += value * value }
    return sqrt(sum / (until - from))
  }

  @Test
  /** WAV 头必须严格是 16k 单声道 16-bit PCM，长度在 finish 时回填。 */
  fun wavWriterWritesCanonicalHeader() {
    val file = Files.createTempFile("quailcard-audio-", ".wav").toFile()
    try {
      val samples = shortArrayOf(0, 1, -1, 32767, -32768)
      WavWriter(file).use { writer ->
        writer.writeSamples(samples, samples.size)
        writer.finish()
      }
      val bytes = file.readBytes()
      assertEquals(44 + samples.size * 2, bytes.size)
      assertEquals("RIFF", String(bytes, 0, 4, Charsets.US_ASCII))
      assertEquals("WAVE", String(bytes, 8, 4, Charsets.US_ASCII))
      assertEquals("fmt ", String(bytes, 12, 4, Charsets.US_ASCII))
      assertEquals("data", String(bytes, 36, 4, Charsets.US_ASCII))
      assertEquals(16, leInt(bytes, 16))
      assertEquals(1, leShort(bytes, 20))
      assertEquals(1, leShort(bytes, 22))
      assertEquals(16000, leInt(bytes, 24))
      assertEquals(32000, leInt(bytes, 28))
      assertEquals(2, leShort(bytes, 32))
      assertEquals(16, leShort(bytes, 34))
      assertEquals(samples.size * 2, leInt(bytes, 40))
      assertEquals(36 + samples.size * 2, leInt(bytes, 4))
      for (index in samples.indices) assertEquals(samples[index].toInt(), leShort(bytes, 44 + index * 2))
    } finally { file.delete() }
  }

  @Test
  /** 双声道 int16 必须按 (L+R)/2 处理，极值求和不能溢出成反相。 */
  fun pcmConverterDownmixesStereo16Bit() {
    val bytes = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN)
    bytes.putShort(16384).putShort(-16384).putShort(-32768).putShort(-32768)
    bytes.flip()
    val mono = PcmConverter.toMono(bytes, 2, PcmConverter.ENCODING_PCM_16BIT)
    assertEquals(2, mono.size)
    assertEquals(0f, mono[0], 1e-6f)
    assertEquals(-1f, mono[1], 1e-6f)
  }

  @Test
  /** 浮点双声道同样要平均，且按 Android PCM 的小端布局读取。 */
  fun pcmConverterDownmixesFloatStereo() {
    val bytes = ByteBuffer.allocate(16).order(ByteOrder.LITTLE_ENDIAN)
    bytes.putFloat(0.5f).putFloat(0.25f).putFloat(-0.5f).putFloat(-0.125f)
    bytes.flip()
    val mono = PcmConverter.toMono(bytes, 2, PcmConverter.ENCODING_PCM_FLOAT)
    assertArrayEquals(floatArrayOf(0.375f, -0.3125f), mono, 1e-6f)
  }

  @Test
  /** 多于双声道的输出必须明确拒绝，不能错误地只取前两个声道。 */
  fun pcmConverterRejectsMultichannel() {
    val error = assertThrows(AudioDecodeException::class.java) {
      PcmConverter.toMono(ByteBuffer.allocate(12), 3, PcmConverter.ENCODING_PCM_16BIT)
    }
    assertEquals(AudioDecodeException.UNSUPPORTED, error.errorCode)
  }

  @Test
  /** 输入分块边界不能改变输出，且 48k→16k 一秒必须正好产生 16000 个采样。 */
  fun resamplerIsChunkInvariantAndPreservesDuration() {
    val input = tone(48000, 1000.0, 48000)
    val oneShot = Collector()
    MonoResampler(48000).apply { push(input, input.size, oneShot); finish(oneShot) }
    val chunked = Collector()
    MonoResampler(48000).apply {
      var cursor = 0
      var chunk = 1
      while (cursor < input.size) {
        val count = minOf(chunk, input.size - cursor)
        push(input.copyOfRange(cursor, cursor + count), count, chunked)
        cursor += count
        chunk = (chunk * 7 + 13) % 4099 + 1
      }
      finish(chunked)
    }
    assertEquals(16000, oneShot.values.size)
    assertEquals(oneShot.values.size, chunked.values.size)
    for (index in oneShot.values.indices) {
      assertEquals(oneShot.values[index], chunked.values[index], 1e-6f)
    }
  }

  @Test
  /** 44.1k 这类非整数比例也按有理数相位精确产生对应采样数。 */
  fun resamplerHandles44100RationalRatio() {
    val input = tone(44100, 440.0, 44100)
    val output = Collector()
    MonoResampler(44100).apply { push(input, input.size, output); finish(output) }
    assertEquals(16000, output.values.size)
    assertTrue(rms(output.values, 1000, 15000) > 0.3)
  }

  @Test
  /** 通带语音音调保留、8 kHz 以上的混叠音调被低通压制，而不是简单线性插值。 */
  fun resamplerSuppressesAliasingTone() {
    val pass = Collector()
    val passInput = tone(48000, 1000.0, 48000)
    MonoResampler(48000).apply { push(passInput, passInput.size, pass); finish(pass) }
    val stop = Collector()
    val stopInput = tone(48000, 10000.0, 48000)
    MonoResampler(48000).apply { push(stopInput, stopInput.size, stop); finish(stop) }
    assertTrue(rms(pass.values, 1024, 14976) > 0.3)
    assertTrue(rms(stop.values, 1024, 14976) < 0.01)
  }

  @Test
  /** 16k 输入直接透传，不引入滤波延迟或额外采样。 */
  fun resamplerPassesThroughAtTargetRate() {
    val input = FloatArray(257) { it.toFloat() }
    val output = Collector()
    MonoResampler(16000).apply { push(input, input.size, output); finish(output) }
    assertArrayEquals(input, output.values.toFloatArray(), 0f)
  }

  /** 小端读取测试 WAV 字段，同时按 16-bit 有符号数还原采样。 */
  private fun leShort(bytes: ByteArray, offset: Int): Int = (
    (bytes[offset].toInt() and 0xFF) or ((bytes[offset + 1].toInt() and 0xFF) shl 8)
    ).toShort().toInt()

  /** 小端读取测试 WAV 头字段。 */
  private fun leInt(bytes: ByteArray, offset: Int): Int =
    (bytes[offset].toInt() and 0xFF) or
      ((bytes[offset + 1].toInt() and 0xFF) shl 8) or
      ((bytes[offset + 2].toInt() and 0xFF) shl 16) or
      ((bytes[offset + 3].toInt() and 0xFF) shl 24)
}
