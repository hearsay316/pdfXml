//! 链接注释和它的目标。

use super::*;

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
