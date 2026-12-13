//! 注释的数据模型：一条注释在程序里有哪些字段。
//!
//! 这里不读 XML，也不写 PDF。读和写在 [`crate::xfdf`] 和 [`crate::pdf`]。
//!
//! - [`Annotation`] 是统一的入口：每种注释是它的一个变体，公共字段在 [`AnnotationBase`] 里
//! - `markup.rs`：便签、四种标记、图章、弹窗
//! - `shapes.rs`：方框、圆、直线、多边形、墨迹
//! - `freetext.rs`：自由文本和引出线
//! - `link.rs`：链接和它的目标
//! - `caret.rs`：插入符
//! - `base.rs`、`color.rs`、`rect.rs`、`styles.rs`：公共字段、颜色、矩形、边框和线端的样式
//!
//! 这些类型都从 crate 根导出。`pdfxml::Color` 和 `pdfxml::annotation::Color` 是同一个类型。

mod base;
mod caret;
mod color;
mod freetext;
mod link;
mod markup;
mod rect;
mod shapes;
mod styles;

pub use base::*;
pub use caret::*;
pub use color::*;
pub use freetext::*;
pub use link::*;
pub use markup::*;
pub use rect::*;
pub use shapes::*;
pub use styles::*;

// 子模块通过 use super::* 拿到这两样
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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
