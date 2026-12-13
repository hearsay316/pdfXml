//! 这个文件专门放项目里统一使用的错误类型。
//!
//! 你可以把它理解成“项目对外的统一失败出口”。
//! 不管底层问题来自哪里，最后都会尽量收口成这里定义的错误。
//!
//! 这样做的好处很直接：
//! - 错误来源虽然很多，但外部只需要处理一个主错误类型 [`PdfXmlError`]
//! - 调用方不用同时关心 XML、PDF、颜色、日期等多套错误体系
//! - 日后如果内部实现换库，对外错误模型也更稳定

use thiserror::Error;

/// 项目统一使用的错误枚举，所有公开函数的错误都是它。
///
/// 它实现了 `std::error::Error`。只需要展示或记录错误时，用 `to_string()` 取中文说明即可；
/// 要按类别做不同处理（比如严格模式下直接放弃、兼容模式下提示用户）时再 `match` 具体的变体。
/// 错误信息是给人看的，措辞可能随版本变化，不要拿字符串匹配来做程序判断。
///
/// ```
/// use pdfxml::{PdfXmlError, XfdfDocument};
///
/// // 根元素不是 xfdf：XML 合法，但内容不符合预期
/// let error = XfdfDocument::parse("<root/>").unwrap_err();
/// assert!(matches!(error, PdfXmlError::InvalidXfdfFormat(_)));
///
/// // 未定义的实体：不是合法的 XML
/// let error = XfdfDocument::parse("<xfdf xmlns='http://ns.adobe.com/xfdf/'><annots>&nope;</annots></xfdf>").unwrap_err();
/// assert!(matches!(error, PdfXmlError::XmlParse(_)));
/// ```
#[allow(dead_code)]
#[derive(Error, Debug)]
pub enum PdfXmlError {
    /// XFDF 不是合法的 XML：标签没有闭合、用了未定义的实体、含非法字符等。
    ///
    /// 由底层 XML 解析器报告，可以通过 `?` 自动转换得到。
    #[error("XML 解析错误: {0}")]
    XmlParse(#[from] quick_xml::Error),

    /// 和文件或 PDF 打交道时出错：文件读不了、写不了，PDF 结构解析不了，保存失败；
    /// 也包括注释数据写不进 PDF 的情况，例如坐标不是有限数、边框宽度为负、找不到中文字体。
    #[error("PDF 处理错误: {0}")]
    PdfProcessing(String),

    /// XFDF 能读成 XML，但内容不符合预期：根元素不是 `xfdf`、命名空间不对、同一个元素重复出现、
    /// 链接目标不合法、超过资源上限。严格模式下遇到警告级的诊断也归到这里。
    /// 从文件读入时内容不是 UTF-8 编码同样是这一类。
    #[error("无效的 XFDF 格式: {0}")]
    InvalidXfdfFormat(String),

    /// 遇到了当前没有实现的注释类型。
    ///
    /// 解析时遇到 `fileattachment`、`sound`、`widget` 不会返回这个错误，它们会被原样保留并产生一条诊断；
    /// 只有自己构造的数据里出现未知类型时才可能碰到。
    #[error("不支持的注释类型: {0}")]
    UnsupportedAnnotationType(String),

    /// 库从来没有返回过这个变体，保留它只是为了兼容已有的匹配分支。
    #[deprecated(note = "库从来没有返回过这个变体，0.3.0 会删除它。匹配它的分支可以直接删掉。")]
    #[error("日期解析错误: {0}")]
    DateParse(String),

    /// 库从来没有返回过这个变体，保留它只是为了兼容已有的匹配分支。
    #[deprecated(note = "库从来没有返回过这个变体，0.3.0 会删除它。匹配它的分支可以直接删掉。")]
    #[error("颜色解析错误: {0}")]
    ColorParse(String),

    /// 库从来没有返回过这个变体，保留它只是为了兼容已有的匹配分支。
    #[deprecated(note = "库从来没有返回过这个变体，0.3.0 会删除它。匹配它的分支可以直接删掉。")]
    #[error("坐标解析错误: {0}")]
    CoordinateParse(String),

    /// 库从来没有返回过这个变体，保留它只是为了兼容已有的匹配分支。
    #[deprecated(note = "库从来没有返回过这个变体，0.3.0 会删除它。匹配它的分支可以直接删掉。")]
    #[error("无效的页面对象")]
    InvalidPageObject,

    /// 库从来没有返回过这个变体，保留它只是为了兼容已有的匹配分支。
    #[deprecated(note = "库从来没有返回过这个变体，0.3.0 会删除它。匹配它的分支可以直接删掉。")]
    #[error("更新页面失败")]
    UpdatePageFailed,
}

// 把 `lopdf` 的底层错误统一转换成我们自己的错误类型。
// 这样项目对外只暴露 `PdfXmlError`，
// 上层就不需要同时记住一堆第三方库的错误类型。
impl From<lopdf::Error> for PdfXmlError {
    fn from(err: lopdf::Error) -> Self {
        PdfXmlError::PdfProcessing(format!("{}", err))
    }
}

/// 项目统一使用的结果类型别名。
///
/// 写成 `Result<T>`，实际等于：
/// `std::result::Result<T, PdfXmlError>`
pub type Result<T> = std::result::Result<T, PdfXmlError>;
