//! 把 PDF 里的注释读回来，转成 [`XfdfDocument`]。
//!
//! - `reader`：打开文件，解析交叉引用表
//! - `dict`：从字典里按名字取值的小工具
//! - `annotation`：按类型把注释字典转成模型
//! - `border`、`link`、`review`、`image`：边框、链接、回复关系、图章里的图片
//! - `format`：把数字写成 XFDF 用的字符串
//!
//! 单条注释读不了不让整个文件失败，记进 [`SkippedAnnotation`] 交给调用方。

use super::*;

mod annotation;
mod border;
mod dict;
mod format;
mod image;
mod link;
pub(super) mod reader;
mod review;
