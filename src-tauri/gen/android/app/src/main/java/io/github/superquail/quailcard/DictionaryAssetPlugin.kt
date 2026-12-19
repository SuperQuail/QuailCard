package io.github.superquail.quailcard

import android.app.Activity
import android.content.res.AssetManager
import android.util.Log
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin
import java.io.File
import java.io.FileOutputStream

@InvokeArg
class CopyDictionaryAssetArgs {
  lateinit var assetPath: String
  lateinit var destinationPath: String
}

/**
 * 在后台线程把打包在 APK assets 里的 ECDICT 流式复制到应用私有临时文件。
 *
 * 不能使用 Android 主线程复制 851MB：Tauri 的插件命令经 wry MainPipe 在主线程
 * 执行。这里只解析参数并立即返回，文件 IO 完成后通过 Invoke 回调 Rust。
 */
@TauriPlugin
class DictionaryAssetPlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun copyAsset(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(CopyDictionaryAssetArgs::class.java)
    } catch (error: Exception) {
      Log.e("QuailCard", "dictionary asset args invalid", error)
      invoke.reject("无法读取内置词典资源参数")
      return
    }

    Thread({
      try {
        val target = File(args.destinationPath)
        FileOutputStream(target, false).use { output ->
          activity.assets.open(args.assetPath, AssetManager.ACCESS_STREAMING).use { input ->
            val buffer = ByteArray(64 * 1024)
            while (true) {
              val read = input.read(buffer)
              if (read < 0) break
              output.write(buffer, 0, read)
            }
          }
          output.flush()
          output.fd.sync()
        }
        invoke.resolve()
      } catch (error: Exception) {
        runCatching { File(args.destinationPath).delete() }
        Log.e("QuailCard", "dictionary asset copy failed", error)
        invoke.reject("无法从应用资源准备内置词典")
      }
    }, "QuailCardDictionaryAsset").start()
  }
}
