# 旧版 Rui Kit 控件验证

这里保留归档时尚未接入当前 Rui Kit 的六个源文件，目录沿用原先在 `crates/rui-kit/` 下的相对路径。

- [内存位图](src/bitmap.rs)验证像素格式和尺寸。
- [虚拟行](src/virtual_rows.rs)与[测试](tests/virtual_rows.rs)记录可见范围、主题传递及位图输入校验。
- [查找输入框](src/forms/find_field.rs)记录窗口快捷键与编辑器的配合。
- [迷你曲线](src/sparkline.rs)和[时间曲线](src/time_chart.rs)记录采样缺口、时间刻度和数据点选择。

这些文件依赖旧版接口。当前工作区没有导出 `BitmapData` 和 `VirtualRows`，也没有原来的 `forms::editor` 模块。为保留实验原貌并避免 Cargo 把旧测试当作当前工作区的集成测试，归档时将它们单独存放。它们未纳入本次复测。
