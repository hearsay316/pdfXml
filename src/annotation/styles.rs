//! 边框和线端的样式。

use super::*;

/// 注释边框的样式，对应 XFDF 的 `style` 属性和 PDF 的 `/BS /S`。
///
/// 实线（`Solid`）和虚线（`Dashed`）由库自己画外观；斜面（`Bevelled`）、
/// 内凹（`Inset`）和下划线（`Underline`）只写进 PDF 的注释字典。显示交给阅读器。
/// 导出前 [`XfdfDocument::pdf_conversion_warnings`](crate::XfdfDocument::pdf_conversion_warnings)
/// 会提示这一点。
///
/// ```
/// use pdfxml::BorderStyle;
///
/// assert_eq!(BorderStyle::from_name("dash"), Some(BorderStyle::Dashed));
/// assert_eq!(BorderStyle::Dashed.xfdf_name(), "dashed");
/// assert_eq!(BorderStyle::Dashed.pdf_name(), "D");
/// assert!(BorderStyle::from_name("dotted").is_none());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BorderStyle {
    /// 实线（XFDF `solid`，PDF `/S`）。
    Solid,
    /// 虚线（XFDF `dashed`，PDF `/D`）。线段和间隔长度见 [`AnnotationBase::dashes`]。
    Dashed,
    /// 斜面边框（XFDF `bevelled`，PDF `/B`）。
    Bevelled,
    /// 内凹边框（XFDF `inset`，PDF `/I`）。
    Inset,
    /// 下划线（XFDF `underline`，PDF `/U`）。
    Underline,
}

impl BorderStyle {
    /// 从 XFDF 的属性值或 PDF 的名称得到样式，**区分大小写**。认的名字：
    ///
    /// - `solid`、`S`：实线
    /// - `dash`、`dashed`、`D`：虚线
    /// - `bevelled`、`beveled`、`B`：斜面
    /// - `inset`、`I`：内凹
    /// - `underline`、`U`：下划线
    ///
    /// 不认识的名字返回 `None`。
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "solid" | "S" => Some(Self::Solid),
            "dash" | "dashed" | "D" => Some(Self::Dashed),
            "bevelled" | "beveled" | "B" => Some(Self::Bevelled),
            "inset" | "I" => Some(Self::Inset),
            "underline" | "U" => Some(Self::Underline),
            _ => None,
        }
    }

    /// XFDF 规范里的写法。虚线是 `dashed`（Apryse WebViewer 也这么写）；
    /// `dash` 是历史写法，只在读取时兼容。
    pub fn xfdf_name(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Dashed => "dashed",
            Self::Bevelled => "bevelled",
            Self::Inset => "inset",
            Self::Underline => "underline",
        }
    }

    /// PDF `/BS /S` 里的名称。
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::Solid => "S",
            Self::Dashed => "D",
            Self::Bevelled => "B",
            Self::Inset => "I",
            Self::Underline => "U",
        }
    }
}

/// 线端的样式：箭头、圆点、方块等。
///
/// 用在直线的两端（[`LineAnnotation::head_style`]、[`LineAnnotation::tail_style`]）、
/// 折线的首尾顶点和自由文本引出线的端点。
/// 名字和 XFDF 的属性值、PDF `/LE` 里的名称完全一致，**区分大小写**；`R` 开头的是反向版本。
///
/// ```
/// use pdfxml::LineEndingStyle;
///
/// assert_eq!(LineEndingStyle::from_name("OpenArrow"), Some(LineEndingStyle::OpenArrow));
/// assert_eq!(LineEndingStyle::ClosedArrow.name(), "ClosedArrow");
/// assert_eq!(LineEndingStyle::default(), LineEndingStyle::None);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineEndingStyle {
    /// 没有端点图形，也是默认值。
    #[default]
    None,
    /// 实心方块。
    Square,
    /// 实心圆点。
    Circle,
    /// 实心菱形。
    Diamond,
    /// 开口箭头：只有两条线，不填充。
    OpenArrow,
    /// 实心箭头。
    ClosedArrow,
    /// 垂直于线条的短横线。
    Butt,
    /// 反向的开口箭头。
    ROpenArrow,
    /// 反向的实心箭头。
    RClosedArrow,
    /// 斜线。
    Slash,
}

impl LineEndingStyle {
    /// 按 XFDF / PDF 的名称解析，**区分大小写**；不认识的名字返回 `None`。
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "None" => Some(Self::None),
            "Square" => Some(Self::Square),
            "Circle" => Some(Self::Circle),
            "Diamond" => Some(Self::Diamond),
            "OpenArrow" => Some(Self::OpenArrow),
            "ClosedArrow" => Some(Self::ClosedArrow),
            "Butt" => Some(Self::Butt),
            "ROpenArrow" => Some(Self::ROpenArrow),
            "RClosedArrow" => Some(Self::RClosedArrow),
            "Slash" => Some(Self::Slash),
            _ => None,
        }
    }

    /// XFDF 属性值和 PDF `/LE` 里使用的名称。
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Square => "Square",
            Self::Circle => "Circle",
            Self::Diamond => "Diamond",
            Self::OpenArrow => "OpenArrow",
            Self::ClosedArrow => "ClosedArrow",
            Self::Butt => "Butt",
            Self::ROpenArrow => "ROpenArrow",
            Self::RClosedArrow => "RClosedArrow",
            Self::Slash => "Slash",
        }
    }
}
