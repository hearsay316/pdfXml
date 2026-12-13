//! 颜色的比较和格式化。颜色在模型里是 `#RRGGBB` 的字符串，在 PDF 里是 0 到 1 的三个数。

use super::*;

// 把 0.0 ~ 1.0 的三个分量写成 XFDF 用的 `#RRGGBB`（大写）。
pub(in crate::pdf) fn color_hex(color: &Color) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        (color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (color.b.clamp(0.0, 1.0) * 255.0).round() as u8
    )
}

/// 两个颜色是否相同（容差半级灰阶，默认外观串里的小数和十六进制颜色对得上就算相同）。
pub(in crate::pdf) fn color_close(rgb: (f32, f32, f32), color: &Color) -> bool {
    [(rgb.0, color.r), (rgb.1, color.g), (rgb.2, color.b)]
        .iter()
        .all(|(a, b)| (a - b).abs() <= 0.5 / 255.0 + f32::EPSILON)
}
