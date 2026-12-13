//! 外观：pdfxml 自己画好、存进 PDF 注释里的那张图，也就是 `/AP`。
//!
//! 有的阅读器不自己画注释，只显示这张图，所以带图形的注释都尽量配上外观。
//!
//! - `text`：自由文本的底色、边框、文字
//! - `glyph`：中文，照着系统中文字体的字形把轮廓画出来
//! - `shapes`：方框、圆、直线、多边形、折线，还有箭头
//! - `image`：图章里的图片
//! - `caret`：插入符和段落标记

use super::*;

pub(super) use text::FreeTextRenderSpec;

mod caret;
mod glyph;
mod image;
mod shapes;
mod text;
