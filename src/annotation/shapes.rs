//! 画出来的注释：方框、圆、直线、多边形、墨迹。

use super::*;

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
