# ADR-0002 · 12px 圆角下的真实背景模糊

- 状态：**已接受（分阶段）**
- 日期：2026-12-09

## 背景

用户确定栏圆角为 **12px**。但 Windows DWM 的原生窗口圆角只有两档：`DWMWCP_ROUND`（8px）与 `DWMWCP_ROUNDSMALL`（4px），且系统 Acrylic/Mica 背景作用于整个窗口矩形。WebView2 中的 CSS `backdrop-filter` 只能模糊 WebView 自身内容，**无法模糊桌面**。

## 方案

1. **SnapshotBlur（v1 默认）**：唤起前用 `Windows.Graphics.Capture` 或 GDI `BitBlt` 截取栏后方区域（本窗口设置 `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` 避免截到自己）→ 缩小 4 倍做高斯模糊（σ≈10）→ 放大 → 叠加 tint/噪点 → 以 `data:`/asset URL 设为栏背景。12px 圆角由 CSS 完成，抗锯齿完美。缺点：背后内容变化（视频）不会实时更新——对「即用即走」几乎无感。
2. **CompositionHostBackdrop（v2 目标）**：Rust 创建 `WS_EX_NOREDIRECTIONBITMAP` 宿主窗口，用 `Windows.UI.Composition` 的 `Compositor::CreateHostBackdropBrush()` + `CompositionRoundedRectangleGeometry(12px)` 裁剪 + 自绘投影；WebView 窗口作为其 owned 窗口叠在上方。实时模糊 + 12px + 阴影不占 WebView 点击区。
3. **DwmAcrylic（兜底）**：`DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW`（Win11 22H2+）或 `window-vibrancy::apply_acrylic`（Win10），圆角退化为系统 8px。
4. **Solid（降级）**：透明效果关闭/高对比度/远程桌面。

## 决定

M2 实现 `BackdropProvider` trait + `SnapshotBlur` + `DwmAcrylic` + `Solid`；M2 内做 `CompositionHostBackdrop` 的技术验证（spike，限时 2 天），成功则在 M12 前切为默认。

## 验收

- 截图对比：12px 圆角边缘无锯齿、无黑边、无 1px 白缝（100%/150%/200% 缩放）。
- 快照截图 + 模糊耗时 ≤ 12ms（1080p 区域 800×200）。
