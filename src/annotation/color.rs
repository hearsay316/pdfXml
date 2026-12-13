//! 颜色。

use super::*;

/// 颜色，使用 RGB 三个分量表示。
///
/// 这个结构体是项目里最基础的小零件之一。
///
/// 你可以把它理解成“程序内部统一使用的颜色格式”：
/// - 外部常见输入可能是 `#FF0000` 这种十六进制字符串
/// - 进入程序后，会被转换成 `0.0 ~ 1.0` 的 RGB 浮点值
/// - 后面无论写 XFDF 还是写 PDF，都更容易统一处理
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Color {
    /// 红色分量，`0.0`（没有）到 `1.0`（满）。
    pub r: f32,
    /// 绿色分量，`0.0` 到 `1.0`。
    pub g: f32,
    /// 蓝色分量，`0.0` 到 `1.0`。
    pub b: f32,
}

impl Color {
    /// 解析 `#RRGGBB` 或 `RRGGBB` 形式的十六进制颜色。
    ///
    /// 只认 6 位十六进制，带不带 `#` 都行。三位缩写（`#F00`）、带透明度（`#FF000080`）、
    /// 颜色名（`red`）和非法的十六进制都返回 `None`。
    ///
    /// ```
    /// use pdfxml::Color;
    ///
    /// let red = Color::from_hex("#FF0000").unwrap();
    /// assert_eq!((red.r, red.g, red.b), (1.0, 0.0, 0.0));
    /// assert!(Color::from_hex("F00").is_none());
    /// assert!(Color::from_hex("red").is_none());
    /// ```
    pub fn from_hex(hex: &str) -> Option<Self> {
        let hex = hex.strip_prefix('#').unwrap_or(hex);
        if hex.len() != 6 || !hex.is_ascii() {
            return None;
        }

        let r = u8::from_str_radix(&hex[0..2], 16).ok()? as f32 / 255.0;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()? as f32 / 255.0;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()? as f32 / 255.0;

        Some(Color { r, g, b })
    }

    /// 转成 PDF 使用的颜色数组 `[r g b]`，三个分量都是 `0.0 ~ 1.0` 的浮点数。
    ///
    /// 返回的是底层 `lopdf` 库的对象，写 PDF 时用它生成 `/C`、`/IC`、`/TextColor` 这些键的值。
    pub fn to_pdf_array(&self) -> Vec<lopdf::Object> {
        vec![
            crate::pdf::number(self.r),
            crate::pdf::number(self.g),
            crate::pdf::number(self.b),
        ]
    }
}

/// 默认是黄色（`#FFFF00`），和便签注释常见的颜色一致。
impl Default for Color {
    fn default() -> Self {
        Color {
            r: 1.0,
            g: 1.0,
            b: 0.0,
        } // 默认黄色
    }
}
