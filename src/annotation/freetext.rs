//! 自由文本和它的引出线。

use super::*;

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
