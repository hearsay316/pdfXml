//! 每种注释都有的公共字段，在 [`AnnotationBase`] 里。

use super::*;

/// 所有注释都会共用的基础字段。
///
/// 它是注释的公共部分。
///
/// 不管是文本注释、高亮、图章、线条还是 FreeText，
/// 大多数都会共享这些信息：
/// - 在第几页
/// - 大概位于哪里
/// - 内容是什么
/// - 颜色是什么
/// - 作者、时间、透明度这些元数据
///
/// 每一种注释结构体都带一个 `AnnotationBase`，再补上自己的字段。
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

    /// 标题栏文字，一般写作者名（XFDF `title`，PDF `/T`）。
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

    /// 标志位，按位组合，可以同时设几位。每一位的含义：
    ///
    /// - 1 `invisible`：不显示，也不响应操作
    /// - 2 `hidden`：不显示、不打印，也不响应操作
    /// - 4 `print`：打印页面时一起打印
    /// - 8 `nozoom`：页面缩放时，注释不跟着缩放
    /// - 16 `norotate`：页面旋转时，注释不跟着转
    /// - 32 `noview`：屏幕上不显示，打印不受影响
    /// - 64 `readonly`：显示，但不让用户操作
    /// - 128 `locked`：不让用户删除，也不让改位置、大小这些属性
    /// - 256 `togglenoview`：某些事件下把 `noview` 的意思反过来，比如鼠标移上去
    /// - 512 `lockedcontents`：不让用户修改内容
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
    /// 解析时，库里不认识的注释属性放在这里，原样保存。未实现的子元素也放在这里，键形如 `_xml:0`。
    /// 导出 XFDF 时再写回去，所以 XFDF 往返不丢。它们**不会**写进 PDF。
    /// 导出前可以用 [`XfdfDocument::pdf_conversion_warnings`](crate::XfdfDocument::pdf_conversion_warnings)
    /// 查出来。从 PDF 读回的旋转、回复关系和状态也在这里，键分别是 `rotation`、`inreplyto`、
    /// `replyType`、`state`、`statemodel`；富文本正文在 `contents-richtext` 下。
    ///
    /// 以 `_` 开头的少数键是库自己的内部标记，请不要依赖它们。
    #[serde(flatten)]
    pub extra: HashMap<String, String>,
}

fn default_opacity() -> f32 {
    1.0
}
