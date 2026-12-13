//! 这个文件只做一件事：定义“注释数据长什么样”。
//!
//! 它不负责读 XML，也不负责写 PDF。
//! 它负责的是把项目里会用到的注释数据，整理成统一、稳定、可传递的 Rust 结构。
//!
//! 你可以把这里理解成“整套注释模型的说明书”：
//! - [`Color`] 和 [`Rect`] 是基础零件
//! - [`AnnotationBase`] 是大多数注释都会共用的公共字段
//! - 各种具体注释类型是在公共字段基础上，再加自己的专属字段
//! - 最后的 [`Annotation`] 枚举负责把所有注释统一收口到一个入口
//!
//! 如果你要做二次开发，这个文件通常是最值得先看的地方之一，
//! 因为它决定了：
//! “一条注释在程序里到底有哪些字段、长什么样、怎么被统一表示。”

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ===== 基础小零件：颜色和矩形 =====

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
            lopdf::Object::Real(self.r),
            lopdf::Object::Real(self.g),
            lopdf::Object::Real(self.b),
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

/// 矩形范围，表示注释大概占据页面上的哪一块区域。
///
/// 很多注释都需要一个“边界框”，告诉 PDF：
/// “这个注释大概在页面上的哪里。”
///
/// 坐标是 PDF 用户空间坐标：单位是 point（1/72 英寸），原点在页面**左下角**，向右、向上为正。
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
            lopdf::Object::Real(self.left as f32),
            lopdf::Object::Real(self.bottom as f32),
            lopdf::Object::Real(self.right as f32),
            lopdf::Object::Real(self.top as f32),
        ]
    }
}

/// 所有注释都会共用的基础字段。
///
/// 可以把它理解成“注释的公共部分”。
///
/// 不管是文本注释、高亮、图章、线条还是 FreeText，
/// 大多数都会共享这些信息：
/// - 在第几页
/// - 大概位于哪里
/// - 内容是什么
/// - 颜色是什么
/// - 作者、时间、透明度这些元数据
///
/// 后面的具体注释类型，基本都是：
/// “先带上一个 `AnnotationBase`，再补自己专属的字段”。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnotationBase {
    /// 注释的唯一标识（XFDF `name`，PDF `/NM`）。
    /// 弹窗靠它找到父注释，回复关系也用它。
    #[serde(rename = "name", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,

    /// 注释所在的页，**从 0 开始**的页索引（XFDF 的 `page` 属性）。
    #[serde(default)]
    pub page: usize,

    /// 边界矩形（XFDF `rect`，PDF `/Rect`），坐标原点在页面左下角。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect: Option<Rect>,

    /// 标题栏文字，通常是作者名（XFDF `title`，PDF `/T`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,

    /// 主题，常用来记录用的是哪种工具（XFDF `subject`，PDF `/Subj`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,

    /// 注释的正文文字（XFDF 元素的文本内容，PDF `/Contents`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contents: Option<String>,

    /// 创建日期，XFDF 的 `D:YYYYMMDDHHmmSS…` 格式，原样保存、不解析。
    #[serde(rename = "creationdate", skip_serializing_if = "Option::is_none")]
    pub creation_date: Option<String>,

    /// 最后修改日期，格式同上（XFDF `date`，PDF `/M`）。
    #[serde(rename = "date", skip_serializing_if = "Option::is_none")]
    pub modification_date: Option<String>,

    /// 注释的主颜色，`#RRGGBB`。含义随类型变化：
    /// 便签是图标的颜色，高亮是高亮色，图形是边框色，自由文本是背景色。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,

    /// 不透明度，`0.0` 完全透明到 `1.0` 完全不透明。
    #[serde(default = "default_opacity")]
    pub opacity: f32,

    /// 标志位，按位组合：1 invisible、2 hidden、4 print、8 nozoom、16 norotate、
    /// 32 noview、64 readonly、128 locked、256 togglenoview、512 lockedcontents。
    #[serde(default)]
    pub flags: u32,

    /// 意图名称（XFDF `intent` / `IT`，PDF `/IT`），例如 `FreeTextCallout`、`LineDimension`。
    /// 只是原样保存的名字：库不会据此做测量、云线等专用绘制。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,

    /// 边框样式（XFDF `style`，PDF `/BS /S`）。
    /// `None` 表示没有指定：有 `dashes` 时按虚线，否则按实线。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_style: Option<BorderStyle>,

    /// 虚线的线段和间隔长度，单位 point，例如 `[3.0, 2.0]` 表示画 3 空 2。
    /// `None` 表示没有指定；空数组保持为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dashes: Option<Vec<f32>>,

    /// 没有放进上面这些专门字段的属性和子元素：键是属性名，值是字符串。
    ///
    /// 解析时，库里不认识的注释属性和未实现的子元素会原样放在这里（子元素的键形如 `_xml:0`），
    /// 导出 XFDF 时再写回去，所以 XFDF 往返不丢。它们**不会**写进 PDF，
    /// 可以先用 [`XfdfDocument::pdf_conversion_warnings`](crate::XfdfDocument::pdf_conversion_warnings) 查出来。
    /// 从 PDF 读回的旋转、回复关系和状态也在这里，键分别是 `rotation`、`inreplyto`、
    /// `replyType`、`state`、`statemodel`；富文本正文在 `contents-richtext` 下。
    ///
    /// 以 `_` 开头的少数键是库自己的内部标记，请不要依赖它们。
    #[serde(flatten)]
    pub extra: HashMap<String, String>,
}

fn default_opacity() -> f32 {
    1.0
}

/// 注释边框的样式，对应 XFDF 的 `style` 属性和 PDF 的 `/BS /S`。
///
/// 实线（`Solid`）和虚线（`Dashed`）由库自己画外观流；斜面（`Bevelled`）、内凹（`Inset`）
/// 和下划线（`Underline`）只写进 PDF 字典，交给阅读器显示，
/// 导出前 [`XfdfDocument::pdf_conversion_warnings`](crate::XfdfDocument::pdf_conversion_warnings) 会提示这一点。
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
    /// 从 XFDF 的属性值或 PDF 的名称得到样式，**区分大小写**：
    /// `solid`/`S`、`dash`/`dashed`/`D`、`bevelled`/`beveled`/`B`、`inset`/`I`、`underline`/`U`。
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

/// 自由文本引出线（callout）的几何，用 PDF 用户空间坐标（原点在页面左下角，单位 point）。
///
/// 一条引出线由三个点组成：
/// - [`CalloutLine::start`]：被标记的位置，线从这里出发，端点样式画在这一端；
/// - [`CalloutLine::knee`]：可选的折点，有它时线是两段折线；
/// - [`CalloutLine::end`]：文字框上的连接点，线的另一头。
///
/// 对应 XFDF 的 `callout="x1,y1,x2,y2"`（没有折点）或 `callout="x1,y1,x2,y2,x3,y3"`（有折点），
/// 以及 PDF 的 `/CL` 数组。
///
/// ```
/// use pdfxml::CalloutLine;
///
/// let straight = CalloutLine::from_coordinates(&[10.0, 20.0, 90.0, 60.0]).unwrap();
/// assert_eq!(straight.knee, None);
/// assert_eq!(straight.coordinates(), vec![10.0, 20.0, 90.0, 60.0]);
///
/// // 必须是 4 个或 6 个有限的数
/// assert!(CalloutLine::from_coordinates(&[1.0, 2.0, 3.0]).is_none());
/// assert!(CalloutLine::from_string("0,0,NaN,5").is_none());
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalloutLine {
    /// 线的起点：被标记的位置。
    pub start: [f64; 2],
    /// 折点。`None` 表示没有折点，线是从 `start` 到 `end` 的直线。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knee: Option<[f64; 2]>,
    /// 线的终点：文字框上的连接点。
    pub end: [f64; 2],
}

impl CalloutLine {
    /// 用 4 个数（`x1,y1,x2,y2`）或 6 个数（`x1,y1,x2,y2,x3,y3`）构造。
    ///
    /// 个数不对，或者有一个不是有限数（NaN、无穷、超出单精度浮点范围），都返回 `None`。
    pub fn from_coordinates(values: &[f64]) -> Option<Self> {
        if !matches!(values.len(), 4 | 6)
            || values
                .iter()
                .any(|v| !v.is_finite() || !(*v as f32).is_finite())
        {
            return None;
        }
        Some(Self {
            start: [values[0], values[1]],
            knee: (values.len() == 6).then(|| [values[2], values[3]]),
            end: [values[values.len() - 2], values[values.len() - 1]],
        })
    }

    /// 解析 XFDF 属性里的写法，例如 `"10,20,90,60"`。规则同 [`from_coordinates`](Self::from_coordinates)。
    pub fn from_string(value: &str) -> Option<Self> {
        let values = value
            .split(',')
            .map(|v| v.trim().parse::<f64>())
            .collect::<std::result::Result<Vec<_>, _>>()
            .ok()?;
        Self::from_coordinates(&values)
    }

    /// 还原成有序的坐标列表：先是 `start`，有折点再接 `knee`，最后是 `end`。
    /// 顺序和 XFDF 属性、PDF `/CL` 数组一致。
    pub fn coordinates(&self) -> Vec<f64> {
        let mut values = self.start.to_vec();
        if let Some(knee) = self.knee {
            values.extend(knee);
        }
        values.extend(self.end);
        values
    }
}

/// 文本注释，也就是常见的小便签注释。
///
/// 这是最常见的一类批注：
/// 页面上通常显示成一个小图标，点开后能看到具体内容。
///
/// 它在公共字段基础上，主要再补两类信息：
/// - 是否默认展开 (`open`)
/// - 图标长什么样 (`icon_type`)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 打开状态：弹窗是否默认展开。
    #[serde(default)]
    pub open: bool,

    /// 图标类型：`Comment`、`Help`、`Insert`、`Key`、`NewParagraph`、`Note`、`Paragraph`，默认 `Note`（XFDF `icon`，PDF `/Name`）。
    #[serde(rename = "icon", default = "default_icon")]
    pub icon_type: String,
}

fn default_icon() -> String {
    "Note".to_string()
}

/// 高亮注释。
///
/// 核心数据不是一个矩形，而是一组四边形（QuadPoints），
/// 用来标出被高亮文字所在的区域。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HighlightAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 被高亮区域的顶点，格式 `x1,y1,x2,y2,x3,y3,x4,y4,...`，每 8 个数是一个四边形。
    /// 点的顺序和 PDF `/QuadPoints` 一致：左上、右上、左下、右下。
    #[serde(rename = "coords", skip_serializing_if = "Option::is_none")]
    pub coords: Option<String>,
}

/// 下划线注释：在一段文字下面画线。
///
/// 被标注的区域和 [`HighlightAnnotation`] 一样，用一组四边形表示。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnderlineAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 被标注区域的顶点，格式和点序同 [`HighlightAnnotation::coords`]。
    #[serde(rename = "coords", skip_serializing_if = "Option::is_none")]
    pub coords: Option<String>,
}

/// 删除线注释：在一段文字中间画一条线。
///
/// 被标注的区域和 [`HighlightAnnotation`] 一样，用一组四边形表示。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrikeOutAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 被标注区域的顶点，格式和点序同 [`HighlightAnnotation::coords`]。
    #[serde(rename = "coords", skip_serializing_if = "Option::is_none")]
    pub coords: Option<String>,
}

/// 波浪线注释：在一段文字下面画波浪线。
///
/// 被标注的区域和 [`HighlightAnnotation`] 一样，用一组四边形表示。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SquigglyAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 被标注区域的顶点，格式和点序同 [`HighlightAnnotation::coords`]。
    #[serde(rename = "coords", skip_serializing_if = "Option::is_none")]
    pub coords: Option<String>,
}

/// 自由文本注释。
///
/// 它和普通便签注释最大的区别是：
/// 内容通常直接显示在页面上，而不是点开图标后再看。
///
/// 所以除了公共字段，它还会关心：
/// - 文本样式
/// - 默认外观
/// - 文字颜色
/// - 左中右对齐方式
///
/// 颜色分三处，互不相干：`base.color` 是背景色，[`default_appearance`](Self::default_appearance)
/// 里的填充色 `rg` 是边框色，[`text_color`](Self::text_color) 是文字色。
///
/// 构造时别忘了 `width`：结构体默认是 `0`，也就是没有边框；从 XFDF 读入时没写 `width` 按 1 处理。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FreeTextAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。其中 `color` 是背景色。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 默认文字样式（XFDF 的 `<defaultstyle>` 子元素，PDF `/DS`）。
    /// CSS 风格的声明串，例如 `font: Helvetica 12pt; text-align: left; color: #216EDC`。
    /// 导出 PDF 时，文字色靠这里的 `color:` 传给阅读器。
    #[serde(rename = "defaultstyle", skip_serializing_if = "Option::is_none")]
    pub default_style: Option<String>,

    /// 默认外观串（XFDF 的 `<defaultappearance>` 子元素，PDF `/DA`）：
    /// 字体、字号和颜色算子，例如 `0.894 0.259 0.204 rg /Helvetica 12 Tf`。
    ///
    /// 导出 PDF 时原样保留（中日韩文字会把字体换成 `STSong-Light`）。里面的填充色 `rg` 是**边框色**，
    /// Apryse WebViewer 读 XFDF 和读 PDF 都这样取；文字色请用 `text_color` 或默认样式里的 `color:`。
    #[serde(rename = "defaultappearance", skip_serializing_if = "Option::is_none")]
    pub default_appearance: Option<String>,

    /// 文字颜色，`#RRGGBB`（XFDF `TextColor`）。它优先于默认样式里的 `color:`。
    ///
    /// 从 PDF 读入时依次取 `/TextColor`、`/DS` 里的 `color:`、`/DA` 的 `rg`，都没有就是空，
    /// 导出时按黑色。注释主色（`base.color`，PDF 的 `/C`）不会被当成文字色：在自由文本上它是背景色。
    #[serde(rename = "TextColor", skip_serializing_if = "Option::is_none")]
    pub text_color: Option<String>,

    /// 对齐方式：`0` 左对齐（默认），`1` 居中，`2` 右对齐。
    /// 读 XFDF 时认 `justification` 属性（`left` / `center` / `centered` / `right`）。
    #[serde(default)]
    pub align: i32,

    /// 引出线。有它时导出 XFDF 会写 `callout` 属性；没有显式指定意图时，意图推断为 `FreeTextCallout`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callout: Option<CalloutLine>,

    /// 文字框四周的内边距（XFDF `fringe="left,bottom,right,top"`，PDF `/RD`）。
    /// 是矩形的每条边向内缩多少，不是绝对坐标；四边都必须是非负数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fringe: Option<Rect>,

    /// 引出线在被标记那一端的样式（XFDF `head`）。没有引出线时忽略。
    #[serde(default)]
    pub head_style: LineEndingStyle,

    /// 边框宽度，单位 point。
    ///
    /// 从 XFDF 读入时，没写 `width` 按 **1** 处理（和 Apryse WebViewer 的缺省值一致）；
    /// 写 `width="0"` 才是没有边框和引出线。手工构造结构体时不会自动变成 1，需要自己设置。
    #[serde(default)]
    pub width: f32,
}

/// 方形注释。
///
/// 本质上是一个矩形框标记，通常最关心边框宽度和颜色。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SquareAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。其中 `color` 是边框色。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 边框宽度，单位 point；`0` 表示只画填充、不画边框。
    #[serde(default)]
    pub width: f32,

    /// 内部填充色（XFDF 标准写法 `interior-color`，PDF `/IC`）
    #[serde(
        rename = "interiorcolor",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub interior_color: Option<String>,
}

/// 圆形注释。
///
/// 它的外接区域仍然由 `rect` 决定，但画出来的外观是圆/椭圆。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CircleAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。其中 `color` 是边框色。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 边框宽度，单位 point；`0` 表示只画填充、不画边框。
    #[serde(default)]
    pub width: f32,

    /// 内部填充色（XFDF `interior-color`，PDF `/IC`）
    #[serde(rename = "interiorcolor", skip_serializing_if = "Option::is_none")]
    pub interior_color: Option<String>,
}

/// 线条注释。
///
/// 它最重要的数据是：
/// - 起点
/// - 终点
/// - 两端样式（比如箭头、圆点、方块）
///
/// 两端样式分两头：`head_style` 在**起点**那一端，`tail_style` 在**终点**那一端
/// （XFDF 的 `head` / `tail`，PDF `/LE` 数组也是按这个顺序写）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。其中 `color` 是线条颜色。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 起点，格式 `"x,y"`（XFDF `start`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,

    /// 终点，格式 `"x,y"`（XFDF `end`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,

    /// 起点一端的线端样式（XFDF `head`），名字见 [`LineEndingStyle`]，例如 `"OpenArrow"`。
    /// 空字符串表示没有端点图形。
    #[serde(rename = "head", default)]
    pub head_style: String,

    /// 终点一端的线端样式（XFDF `tail`），规则同 `head_style`。
    #[serde(rename = "tail", default)]
    pub tail_style: String,

    /// 线宽，单位 point；默认 1。
    #[serde(default = "default_line_width")]
    pub width: f32,

    /// 端点图形内部的填充色（XFDF `interior-color`，PDF `/IC`），比如实心箭头的颜色。
    #[serde(
        rename = "interiorcolor",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub interior_color: Option<String>,
}

fn default_line_width() -> f32 {
    1.0
}

/// 多边形/折线注释。
///
/// 这两种类型公用一个结构体：
/// - `polygon`：闭合图形
/// - `polyline`：不闭合折线
///
/// 真正区分它们的是 `is_closed`。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolygonAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。其中 `color` 是边框色。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 顶点列表，空格分隔的 `x,y` 对，例如 `"0,0 100,0 50,50"`。
    /// 读入时分号分隔的写法也认；导出 XFDF 时写成 `<vertices>` 子元素。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertices: Option<String>,

    /// `true` 表示 polygon（闭合），`false` 表示 polyline（不闭合）
    #[serde(default = "default_polygon_closed")]
    pub is_closed: bool,

    /// 边框宽度，单位 point；默认 1。
    #[serde(default = "default_line_width")]
    pub width: f32,

    /// 闭合图形的填充色（XFDF `interior-color`，PDF `/IC`）
    #[serde(
        rename = "interiorcolor",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub interior_color: Option<String>,

    /// 折线**第一个顶点**处的线端样式（XFDF `head`）。只有折线使用，多边形忽略。
    #[serde(default)]
    pub head_style: LineEndingStyle,
    /// 折线**最后一个顶点**处的线端样式（XFDF `tail`）。只有折线使用，多边形忽略。
    #[serde(default)]
    pub tail_style: LineEndingStyle,
}

fn default_polygon_closed() -> bool {
    true
}

/// 墨水注释（手绘）。
///
/// 这类注释通常不是规则图形，而是用户手绘出来的一串轨迹。
/// 所以这里保存的是多段路径数据。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InkAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。其中 `color` 是墨迹颜色。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 墨迹路径列表，每个元素对应 XFDF `<inklist>` 里的一个 `<gesture>`，
    /// 内容是 `"x,y;x,y;..."` 形式的坐标串。这里原样保存，写 PDF 时再解析成 `/InkList`。
    #[serde(rename = "inklist", default)]
    pub ink_list: Vec<String>,

    /// 线宽，单位 point；默认 1。
    #[serde(default = "default_line_width")]
    pub width: f32,
}

/// 图章注释。
///
/// 可以是预设图章，也可能直接带一段图片数据。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StampAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 图章名称（Approved, Draft, Final, etc.）；默认是空字符串。
    #[serde(default)]
    pub icon: String,

    /// XFDF 中的图章图片数据（data:image/...;base64,...）
    #[serde(rename = "imagedata", skip_serializing_if = "Option::is_none")]
    pub image_data: Option<String>,
}

/// 弹出窗口注释。
///
/// 它一般不是独立内容本体，而是挂在别的注释旁边的“弹出说明框”：
/// 阅读器打开一条便签时显示的那个小窗口就是它。
/// 导出 XFDF 时，能在文档里找到父注释（`parent_name` 等于对方的 `name`）的弹窗会嵌进父注释里。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PopupAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。
    #[serde(flatten)]
    pub base: AnnotationBase,

    /// 打开状态
    #[serde(default)]
    pub open: bool,

    /// 关联的父注释名称（XFDF `parent`）
    #[serde(rename = "parent", skip_serializing_if = "Option::is_none")]
    pub parent_name: Option<String>,
}

/// 点击链接时阅读器高亮链接区域的方式，对应 PDF 的 `/H`。
///
/// 它只影响点击时的视觉效果；跳转到目标页后怎么显示是另一回事，见 [`LinkDestinationMode`]。
///
/// ```
/// use pdfxml::LinkHighlightMode;
///
/// assert_eq!(LinkHighlightMode::default(), LinkHighlightMode::Invert);
/// assert_eq!(LinkHighlightMode::Outline.pdf_name(), "O");
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkHighlightMode {
    /// 不高亮（PDF `/N`）。
    None,
    /// 反色显示，默认值（PDF `/I`）。
    #[default]
    Invert,
    /// 只描一圈边框（PDF `/O`）。
    Outline,
    /// 按下的效果（PDF `/P`）。
    Push,
}

impl LinkHighlightMode {
    /// PDF `/H` 里的名称。
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::None => "N",
            Self::Invert => "I",
            Self::Outline => "O",
            Self::Push => "P",
        }
    }
}

/// 页内链接跳转后，目标页的显示方式。
///
/// 对应 XFDF `<Dest>` 里的子元素名和 PDF 目的地数组里的名称：
///
/// | 方式 | 含义 | 参数（按顺序） |
/// | --- | --- | --- |
/// | `XYZ` | 定位到指定位置，并缩放 | `Left`、`Top`、`Zoom` |
/// | `Fit` | 整页刚好放进窗口 | 无 |
/// | `FitH` | 页面宽度刚好放进窗口 | `Top` |
/// | `FitV` | 页面高度刚好放进窗口 | `Left` |
/// | `FitR` | 指定的矩形刚好放进窗口 | `Left`、`Bottom`、`Right`、`Top` |
/// | `FitB` | 页面内容（不含页边空白）刚好放进窗口 | 无 |
/// | `FitBH` | 内容的宽度刚好放进窗口 | `Top` |
/// | `FitBV` | 内容的高度刚好放进窗口 | `Left` |
///
/// 参数名用 [`parameter_names`](Self::parameter_names) 查询。
///
/// ```
/// use pdfxml::LinkDestinationMode;
///
/// assert_eq!(LinkDestinationMode::from_name("FitH"), Some(LinkDestinationMode::FitH));
/// assert_eq!(LinkDestinationMode::XYZ.parameter_names(), &["Left", "Top", "Zoom"]);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkDestinationMode {
    /// 定位到指定位置并缩放，参数 `Left`、`Top`、`Zoom`。
    XYZ,
    /// 整页刚好放进窗口，没有参数。
    Fit,
    /// 页面宽度刚好放进窗口，参数 `Top`。
    FitH,
    /// 页面高度刚好放进窗口，参数 `Left`。
    FitV,
    /// 指定的矩形刚好放进窗口，参数 `Left`、`Bottom`、`Right`、`Top`（四个都必须给）。
    FitR,
    /// 页面内容刚好放进窗口，没有参数。
    FitB,
    /// 内容的宽度刚好放进窗口，参数 `Top`。
    FitBH,
    /// 内容的高度刚好放进窗口，参数 `Left`。
    FitBV,
}

impl LinkDestinationMode {
    /// 按 XFDF / PDF 的名称解析，**区分大小写**；不认识的名称返回 `None`。
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "XYZ" => Self::XYZ,
            "Fit" => Self::Fit,
            "FitH" => Self::FitH,
            "FitV" => Self::FitV,
            "FitR" => Self::FitR,
            "FitB" => Self::FitB,
            "FitBH" => Self::FitBH,
            "FitBV" => Self::FitBV,
            _ => return None,
        })
    }

    /// XFDF `<Dest>` 子元素名，也是 PDF 目的地数组里的名称。
    pub fn name(self) -> &'static str {
        match self {
            Self::XYZ => "XYZ",
            Self::Fit => "Fit",
            Self::FitH => "FitH",
            Self::FitV => "FitV",
            Self::FitR => "FitR",
            Self::FitB => "FitB",
            Self::FitBH => "FitBH",
            Self::FitBV => "FitBV",
        }
    }

    /// 这种显示方式带的参数名，顺序和 XFDF 属性、PDF 目的地数组一致。
    /// 参数值是 `None`（XFDF 里写空串、`null` 或 `NaN`）表示沿用阅读器的当前值。
    pub fn parameter_names(self) -> &'static [&'static str] {
        match self {
            Self::XYZ => &["Left", "Top", "Zoom"],
            Self::FitH | Self::FitBH => &["Top"],
            Self::FitV | Self::FitBV => &["Left"],
            Self::FitR => &["Left", "Bottom", "Right", "Top"],
            Self::Fit | Self::FitB => &[],
        }
    }
}

/// 跳转到目标页后的显示方式和它的参数。
///
/// `parameters` 和 [`LinkDestinationMode::parameter_names`] 一一对应；
/// 某个参数是 `None` 表示沿用阅读器的当前值。默认是整页显示（`Fit`）。
///
/// 读 XFDF 时，空串、`null` 和 `NaN` 三种写法都算 `None`。Apryse WebViewer 在缩放比例还没定下来时
/// 会写 `Zoom="NaN"`，这种链接照常转换，不会丢。无穷大和写错的值仍然报错。
///
/// ```
/// use pdfxml::{LinkDestinationMode, LinkDestinationView};
///
/// let view = LinkDestinationView {
///     mode: LinkDestinationMode::XYZ,
///     // Left 沿用当前值，Top 是 500，Zoom 沿用当前值
///     parameters: vec![None, Some(500.0), None],
/// };
/// assert_eq!(view.parameters.len(), view.mode.parameter_names().len());
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkDestinationView {
    /// 显示方式。
    pub mode: LinkDestinationMode,
    /// 参数值，顺序见 [`LinkDestinationMode::parameter_names`]。
    pub parameters: Vec<Option<f64>>,
}

/// 默认是整页显示（`Fit`）。
impl Default for LinkDestinationView {
    fn default() -> Self {
        Self {
            mode: LinkDestinationMode::Fit,
            parameters: Vec::new(),
        }
    }
}

/// 链接的目标。支持外部地址、命名目的地和页内跳转三种。
///
/// 页内跳转的 `page` 在模型里始终是从 0 开始的页索引；XFDF 里 `Page` 属性从几起算
/// 由 [`LinkPageNumbering`](crate::LinkPageNumbering) 决定（默认从 1）。
///
/// 这里只保存目标信息，库不会访问网络、启动程序或执行脚本。
/// JavaScript、Launch、GoToR 这类动作不支持：从 PDF 读到时，这条链接会被跳过并报告原因。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum LinkTarget {
    /// 外部地址（PDF `/A << /S /URI >>`）。库只保存这个字符串，不会访问它。
    Uri {
        /// 要打开的地址。
        uri: String,
        /// 是否把点击位置的坐标拼进地址的查询串（PDF `/IsMap`）。
        #[serde(default)]
        is_map: bool,
    },
    /// 命名目的地（PDF `/Dest` 是一个名字）。只保存名称；库不创建也不查找名称树，
    /// 要跳得过去，目标 PDF 里得已经有同名的目的地。
    Named {
        /// 目的地的名字。
        name: String,
    },
    /// 跳到本文档的某一页。
    Page {
        /// 目标页，从 0 开始的页索引。
        page: usize,
        /// 跳转后目标页的显示方式，默认整页显示。
        #[serde(default)]
        view: LinkDestinationView,
    },
}

/// 链接注释：页面上一块可以点击的区域。
///
/// 对应 XFDF 的 `<link>`。标准写法把目标放在
/// `<OnActivation><Action Trigger="U"><GoTo><Dest>…</Dest></GoTo></Action></OnActivation>` 里；
/// 也兼容 `uri="…"`、`dest="…"` 两个简写属性，导出时统一写成标准结构。
///
/// 库只读写目标数据，不会访问地址，也不会执行任何动作。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。
    #[serde(flatten)]
    pub base: AnnotationBase,
    /// 链接目标。`None` 表示只有一块链接区域、点了不跳转
    /// （XFDF 里的链接没写目标时就是这样，同时会给一条提示）。
    pub target: Option<LinkTarget>,
    /// 点击时的高亮方式，默认反色。
    #[serde(default)]
    pub highlight_mode: LinkHighlightMode,
    /// 可点击区域的顶点，格式 `x1,y1,x2,y2,x3,y3,x4,y4,...`，每 8 个数是一个四边形。
    /// `None` 表示整块 `rect` 都可以点击。
    #[serde(default)]
    pub coords: Option<String>,
    /// 边框宽度，单位 point；默认 0，也就是不画边框。
    #[serde(default)]
    pub border_width: f32,
}

/// 插入符标记的形状（XFDF 的 `symbol` 属性）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaretSymbol {
    /// 插入符（∧ 形），默认值；XFDF 里写 `symbol="None"`。
    #[default]
    None,
    /// 段落标记（¶ 形）；XFDF 里写 `symbol="P"`。
    P,
}

/// 插入符标记；不是编辑或删除页面正文的操作。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaretAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。其中 `color` 是标记的颜色。
    #[serde(flatten)]
    pub base: AnnotationBase,
    /// 标记的形状，默认是插入符。
    #[serde(default)]
    pub symbol: CaretSymbol,
    /// PDF /RD：矩形四边与标记范围的差值，不是绝对坐标。
    #[serde(default)]
    pub fringe: Option<Rect>,
}

/// 统一收口的注释总类型。
///
/// 当前项目支持的各种注释，最后都会被包进这个枚举里。
/// 这样外层逻辑就不用到处分别处理十几种结构体，
/// 而是可以先拿一个统一的 `Annotation`，
/// 再根据类型做分发：按页分组、判断类型、导出到 PDF 或 XFDF。
///
/// ```
/// use pdfxml::{Annotation, XfdfDocument};
///
/// let doc = XfdfDocument::parse(r##"<xfdf xmlns="http://ns.adobe.com/xfdf/">
///   <annots><highlight page="1" rect="0,0,10,10" color="#FFFF00"/></annots>
/// </xfdf>"##)?;
/// let annotation = &doc.annotations[0];
///
/// // 只关心公共信息时，不用先判断是哪种注释
/// assert_eq!(annotation.page(), 1);
/// assert_eq!(annotation.annotation_type(), "Highlight");
/// assert!(matches!(annotation, Annotation::Highlight(_)));
/// # Ok::<(), pdfxml::PdfXmlError>(())
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Annotation {
    /// 便签：页面上一个小图标，点开看内容。见 [`TextAnnotation`]。
    Text(TextAnnotation),
    /// 高亮。见 [`HighlightAnnotation`]。
    Highlight(HighlightAnnotation),
    /// 下划线。见 [`UnderlineAnnotation`]。
    Underline(UnderlineAnnotation),
    /// 删除线。见 [`StrikeOutAnnotation`]。
    StrikeOut(StrikeOutAnnotation),
    /// 波浪线。见 [`SquigglyAnnotation`]。
    Squiggly(SquigglyAnnotation),
    /// 自由文本，可以带引出线。见 [`FreeTextAnnotation`]。
    FreeText(FreeTextAnnotation),
    /// 矩形。见 [`SquareAnnotation`]。
    Square(SquareAnnotation),
    /// 椭圆。见 [`CircleAnnotation`]。
    Circle(CircleAnnotation),
    /// 直线。见 [`LineAnnotation`]。
    Line(LineAnnotation),
    /// 多边形或折线，由 [`PolygonAnnotation::is_closed`] 区分。
    Polygon(PolygonAnnotation),
    /// 手绘墨迹。见 [`InkAnnotation`]。
    Ink(InkAnnotation),
    /// 图章。见 [`StampAnnotation`]。
    Stamp(StampAnnotation),
    /// 弹窗，挂在别的注释上。见 [`PopupAnnotation`]。
    Popup(PopupAnnotation),
    /// 链接。见 [`LinkAnnotation`]。
    Link(LinkAnnotation),
    /// 插入符标记。见 [`CaretAnnotation`]。
    Caret(CaretAnnotation),
}

impl Annotation {
    /// 注释的类型名称，和 PDF 的 `/Subtype` 一致：
    /// `Text`、`Highlight`、`Underline`、`StrikeOut`、`Squiggly`、`FreeText`、`Square`、`Circle`、
    /// `Line`、`Polygon` 或 `PolyLine`、`Ink`、`Stamp`、`Popup`、`Link`、`Caret`。
    pub fn annotation_type(&self) -> &'static str {
        match self {
            Annotation::Text(_) => "Text",
            Annotation::Highlight(_) => "Highlight",
            Annotation::Underline(_) => "Underline",
            Annotation::StrikeOut(_) => "StrikeOut",
            Annotation::Squiggly(_) => "Squiggly",
            Annotation::FreeText(_) => "FreeText",
            Annotation::Square(_) => "Square",
            Annotation::Circle(_) => "Circle",
            Annotation::Line(_) => "Line",
            Annotation::Polygon(p) => {
                if p.is_closed {
                    "Polygon"
                } else {
                    "PolyLine"
                }
            }
            Annotation::Ink(_) => "Ink",
            Annotation::Stamp(_) => "Stamp",
            Annotation::Popup(_) => "Popup",
            Annotation::Link(_) => "Link",
            Annotation::Caret(_) => "Caret",
        }
    }

    /// 返回基础属性引用。
    ///
    /// 当外层逻辑只关心“公共字段”时，不需要先判断具体是哪种注释，
    /// 直接通过这个方法拿 `AnnotationBase` 就行。
    pub fn base(&self) -> &AnnotationBase {
        match self {
            Annotation::Text(a) => &a.base,
            Annotation::Highlight(a) => &a.base,
            Annotation::Underline(a) => &a.base,
            Annotation::StrikeOut(a) => &a.base,
            Annotation::Squiggly(a) => &a.base,
            Annotation::FreeText(a) => &a.base,
            Annotation::Square(a) => &a.base,
            Annotation::Circle(a) => &a.base,
            Annotation::Line(a) => &a.base,
            Annotation::Polygon(a) => &a.base,
            Annotation::Ink(a) => &a.base,
            Annotation::Stamp(a) => &a.base,
            Annotation::Popup(a) => &a.base,
            Annotation::Link(a) => &a.base,
            Annotation::Caret(a) => &a.base,
        }
    }

    /// 返回页码：注释所在的页，是从 0 开始的页索引。
    pub fn page(&self) -> usize {
        self.base().page
    }

    /// 返回边界矩形。
    #[allow(dead_code)]
    pub fn rect(&self) -> Option<&Rect> {
        self.base().rect.as_ref()
    }
}
