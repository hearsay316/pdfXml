//! 便签、四种标记、图章、弹窗。

use super::*;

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
