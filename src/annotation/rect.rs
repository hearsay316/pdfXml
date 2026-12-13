//! 矩形：注释在页面上占的那一块。

use super::*;

/// 矩形范围，表示注释大概占据页面上的哪一块区域。
///
/// 很多注释都需要一个“边界框”，告诉 PDF：
/// “这个注释大概在页面上的哪里。”
///
/// 坐标是 PDF 用户空间坐标。单位是 point，1 磅等于 1/72 英寸。原点在页面**左下角**，向右、向上为正。
///
/// 这里的四个值分别是：
/// - `left`：左边界
/// - `bottom`：下边界
/// - `right`：右边界
/// - `top`：上边界
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rect {
    /// 左边界的 x 坐标。
    pub left: f64,
    /// 下边界的 y 坐标。
    pub bottom: f64,
    /// 右边界的 x 坐标。
    pub right: f64,
    /// 上边界的 y 坐标。
    pub top: f64,
}

impl Rect {
    /// 解析 XFDF 属性里的矩形写法 `left,bottom,right,top`，例如 `100,200,300,400`。
    ///
    /// 必须是 4 个逗号分隔的有限数，否则返回 `None`。
    ///
    /// ```
    /// use pdfxml::Rect;
    ///
    /// let rect = Rect::from_string("100,200,300,400").unwrap();
    /// assert_eq!((rect.left, rect.top), (100.0, 400.0));
    /// assert!(Rect::from_string("100,200,300").is_none());
    /// ```
    pub fn from_string(s: &str) -> Option<Self> {
        let parts: Vec<&str> = s.split(',').collect();
        if parts.len() != 4 {
            return None;
        }

        let rect = Rect {
            left: parts[0].trim().parse().ok()?,
            bottom: parts[1].trim().parse().ok()?,
            right: parts[2].trim().parse().ok()?,
            top: parts[3].trim().parse().ok()?,
        };
        [rect.left, rect.bottom, rect.right, rect.top]
            .iter()
            .all(|v| v.is_finite() && (*v as f32).is_finite())
            .then_some(rect)
    }

    /// 转成 PDF 的矩形数组 `[left bottom right top]`，数值按 PDF 的单精度浮点写。
    pub fn to_pdf_array(&self) -> Vec<lopdf::Object> {
        vec![
            crate::pdf::number(self.left),
            crate::pdf::number(self.bottom),
            crate::pdf::number(self.right),
            crate::pdf::number(self.top),
        ]
    }
}
