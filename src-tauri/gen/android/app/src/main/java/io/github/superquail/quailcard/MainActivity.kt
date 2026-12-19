package io.github.superquail.quailcard

import android.graphics.Color
import android.os.Bundle
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    // App 的主题开关独立于系统深色模式且默认浅色；显式用浅色背景样式让状态栏/导航栏图标为深色，
    // 避免系统深色 + App 浅色时浅色图标叠在浅色页面上不可见。动态跟随 App 主题需原生桥接，暂不处理。
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT),
      navigationBarStyle = SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT),
    )
    super.onCreate(savedInstanceState)
  }
}
