//! 这个文件是“真正处理 PDF 的地方”。
//!
//! 如果把整个项目想成一条流水线，可以这样理解：
//! - `annotation.rs` 定义“注释长什么样”
//! - `xfdf.rs` 负责“把 XFDF/XML 读进来，或再写回去”
//! - `pdf.rs` 负责“把这些注释真正写进 PDF，或者从 PDF 里读出来”
//!
//! 所以，这个文件做的事情很直接：
//! 1. 把 Rust 里的注释对象写进 PDF
//! 2. 从 PDF 里把注释重新读出来
//! 3. 为一部分注释生成外观流（AP）
//!
//! 这里的“外观流”可以简单理解成：
//! “不仅告诉 PDF 这是什么注释，还把它该怎么显示也直接画好。”
//!
//! 这样做的好处是：
//! - 不同 PDF 阅读器显示更稳定
//! - 降低“注释数据写进去了，但看起来没显示”的概率
//! - FreeText、图形注释在很多场景下更接近标注软件原始效果
//!
//! 如果你是第一次看这个文件，建议按下面顺序读：
//! 1. 先看前面的字符串、颜色、字体这些小工具函数
//! 2. 再看 FreeText 和图形注释的 AP 外观流生成逻辑
//! 3. 再看“从 PDF 读取注释”的逻辑
//! 4. 最后看“导出到新 PDF / 合并到现有 PDF”的主流程
//!
//! 如果你只是想会用，而不是研究实现，重点关注这些公开入口：
//! - [`PdfAnnotationExporter::load_annotations_from_pdf`]
//! - [`PdfAnnotationExporter::export_to_new_pdf`]
//! - [`PdfAnnotationExporter::export_to_existing_pdf`]

use crate::annotation::*;
use crate::error::{PdfXmlError, Result};
use crate::xfdf::XfdfDocument;
use base64::Engine;
use image::{DynamicImage, GenericImageView, ImageFormat, RgbaImage};
use log::{debug, info, warn};
use lopdf;
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::{hash_map::Entry, HashMap};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use ttf_parser::{Face, OutlineBuilder};

mod advanced;
mod interactive;
mod reader;

// 把文本写成 PDF 字符串对象：纯 ASCII 用字面量字符串（括在圆括号里），
// 含其他字符时转成带 BOM 的 UTF-16BE 十六进制串，中文这类内容只有这样才不会被读错。
fn pdf_text_string(value: &str) -> lopdf::Object {
    if value.is_ascii() {
        lopdf::Object::string_literal(value)
    } else {
        lopdf::Object::String(to_utf16be(value), lopdf::StringFormat::Hexadecimal)
    }
}

fn contains_chinese(s: &str) -> bool {
    // 这是一个很实用的小判断：
    // 如果内容里有中文，就不能完全按简单西文字体那套方式处理。
    // 后面的 FreeText 渲染、编码和字体选择都会用到它。
    s.chars().any(|c| {
        matches!(c,
            '\u{4E00}'..='\u{9FFF}' |
            '\u{3400}'..='\u{4DBF}' |
            '\u{3000}'..='\u{303F}' |
            '\u{FF00}'..='\u{FFEF}'
        )
    })
}

fn to_utf16be(s: &str) -> Vec<u8> {
    // PDF 里如果直接写中文，常常需要转成 UTF-16BE。
    // 可以简单理解成：把字符串变成 PDF 更容易正确识别的字节格式。
    let mut result = Vec::with_capacity(s.len() * 2 + 2);
    result.push(0xFE);
    result.push(0xFF);
    for ch in s.encode_utf16() {
        result.push((ch >> 8) as u8);
        result.push((ch & 0xFF) as u8);
    }
    result
}

// 正则表达式缓存 - 避免每次调用都重新编译
static FONT_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"/[A-Za-z][A-Za-z0-9_-]*\s+\d+(\.\d+)?\s*Tf").unwrap());

static FILL_COLOR_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?:\d*\.?\d+\s+){2}\d*\.?\d+\s+rg").unwrap());

static STROKE_COLOR_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?:\d*\.?\d+\s+){2}\d*\.?\d+\s+RG").unwrap());

static FILL_COLOR_CAPTURE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(\d*\.?\d+)\s+(\d*\.?\d+)\s+(\d*\.?\d+)\s+rg").unwrap());

static STROKE_COLOR_CAPTURE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(\d*\.?\d+)\s+(\d*\.?\d+)\s+(\d*\.?\d+)\s+RG").unwrap());

static ANY_COLOR_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(\d*\.?\d+)\s+(\d*\.?\d+)\s+(\d*\.?\d+)\s+r[gG]").unwrap());

static FONT_SIZE_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"/[A-Za-z][A-Za-z0-9_-]*\s+(\d+(?:\.\d+)?)\s*Tf").unwrap());

static FONT_NAME_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"/([^\s/]+)\s+\d+(?:\.\d+)?\s*Tf").unwrap());

// 转义 PDF 字面量字符串里的反斜杠和圆括号。
fn escape_pdf_literal_string(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

/// 渲染前整理文本：统一换行符，并把制表符展开成空格。
///
/// 注释正文可能来自不同工具，换行既可能是 `\n`、`\r\n` 或单独的 `\r`，
/// 制表符在 PDF 文本里没有意义，展开成空格才能正常显示。
fn normalize_ap_text(contents: &str) -> String {
    contents
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', "    ")
}

// 把默认外观串（DA）里的字体换成 `new_font`，字号保留。
// 串里没有字体时在末尾补一个 12 号的；空串直接变成 `/字体 12 Tf`。
fn replace_font_in_da(da: &str, new_font: &str) -> String {
    let trimmed = da.trim();
    if let Some(m) = FONT_PATTERN.find(trimmed) {
        let original = m.as_str();
        let parts: Vec<&str> = original.split_whitespace().collect();
        if parts.len() >= 3 {
            let size = parts[parts.len() - 2];
            let prefix = trimmed[..m.start()].trim_end();
            if prefix.is_empty() {
                format!("{} {} Tf", new_font, size)
            } else {
                format!("{} {} {} Tf", prefix, new_font, size)
            }
        } else {
            trimmed.to_string()
        }
    } else if trimmed.is_empty() {
        format!("{} 12 Tf", new_font)
    } else {
        format!("{} {} 12 Tf", trimmed, new_font)
    }
}

// 把文字颜色写进默认外观串：替换已有的填充色操作符 `rg` 和描边色操作符 `RG`，没有就加上。
// `text_color` 没给或解析不了时，只去掉首尾空白就返回。
fn apply_text_color_to_da(da: &str, text_color: Option<&str>) -> String {
    let Some(text_color) = text_color else {
        return da.trim().to_string();
    };
    let Some(color) = Color::from_hex(text_color) else {
        return da.trim().to_string();
    };

    let trimmed = da.trim();
    let replacement_rg = format!("{} {} {} rg", color.r, color.g, color.b);
    let replacement_rg_stroke = format!("{} {} {} RG", color.r, color.g, color.b);

    let with_fill = if FILL_COLOR_PATTERN.is_match(trimmed) {
        FILL_COLOR_PATTERN
            .replace_all(trimmed, replacement_rg.as_str())
            .to_string()
    } else if trimmed.is_empty() {
        replacement_rg.clone()
    } else {
        format!("{} {}", trimmed, replacement_rg)
    };

    if STROKE_COLOR_PATTERN.is_match(&with_fill) {
        STROKE_COLOR_PATTERN
            .replace_all(&with_fill, replacement_rg_stroke.as_str())
            .to_string()
    } else {
        format!("{} {}", replacement_rg_stroke, with_fill)
    }
}

// 从正则的三个捕获组里取出颜色分量，有一个不是数字就返回 `None`。
fn parse_da_color_captures(caps: &regex::Captures) -> Option<(f32, f32, f32)> {
    Some((
        caps.get(1)?.as_str().parse().ok()?,
        caps.get(2)?.as_str().parse().ok()?,
        caps.get(3)?.as_str().parse().ok()?,
    ))
}

// 默认外观串里的填充色（第一个 `rg`）；没有时退回描边色（`RG`），再没有就是黑色。
fn extract_fill_color_from_da(da: &str) -> (f32, f32, f32) {
    if let Some(caps) = FILL_COLOR_CAPTURE.captures(da) {
        if let Some(color) = parse_da_color_captures(&caps) {
            return color;
        }
    }

    STROKE_COLOR_CAPTURE
        .captures(da)
        .and_then(|caps| parse_da_color_captures(&caps))
        .unwrap_or((0.0, 0.0, 0.0))
}

// 外观流开头的背景填充：把整块画布涂成背景色。没有背景色时是空串，调用方不用再判断。
fn background_commands(background: Option<(f32, f32, f32)>, width: f32, height: f32) -> String {
    match background {
        Some((r, g, b)) => format!("{r} {g} {b} rg\n0 0 {width} {height} re\nf\n"),
        None => String::new(),
    }
}

/// FreeText 的边框色：只认默认外观串里的第一个 `rg`，没有就是“无边框色”。
///
/// WebViewer（12.2.1 实测）读 XFDF 和读 PDF 时都这样取边框色，`RG`、`g`、`k`、`sc` 一概不认。
fn border_color_from_da(da: &str) -> Option<(f32, f32, f32)> {
    FILL_COLOR_CAPTURE
        .captures(da)
        .and_then(|caps| parse_da_color_captures(&caps))
}

// 把 0.0 ~ 1.0 的三个分量写成 XFDF 用的 `#RRGGBB`（大写）。
fn color_hex(color: &Color) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        (color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (color.b.clamp(0.0, 1.0) * 255.0).round() as u8
    )
}

/// 两个颜色是否相同（容差半级灰阶，默认外观串里的小数和十六进制颜色对得上就算相同）。
fn color_close(rgb: (f32, f32, f32), color: &Color) -> bool {
    [(rgb.0, color.r), (rgb.1, color.g), (rgb.2, color.b)]
        .iter()
        .all(|(a, b)| (a - b).abs() <= 0.5 / 255.0 + f32::EPSILON)
}

// 从默认外观串里读出文字颜色，写成 `#RRGGBB`。
// 串里一个颜色操作符都没有时返回 `None`，调用方才能区分“写了黑色”和“没写颜色”这两种情况。
fn parse_text_color_from_da_hex(da: &str) -> Option<String> {
    let (r, g, b) = extract_fill_color_from_da(da);
    if r == 0.0 && g == 0.0 && b == 0.0 {
        ANY_COLOR_PATTERN.captures(da)?;
    }

    Some(format!(
        "#{:02X}{:02X}{:02X}",
        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
    ))
}

/// PDFDocEncoding 的单个码位（PDF 32000-1 表 D.2）。没有定义的码位按 U+FFFD 处理。
fn pdf_doc_encoding_char(byte: u8) -> char {
    match byte {
        0x00..=0x17 | 0x20..=0x7F => byte as char,
        0x18 => '\u{02D8}',
        0x19 => '\u{02C7}',
        0x1A => '\u{02C6}',
        0x1B => '\u{02D9}',
        0x1C => '\u{02DD}',
        0x1D => '\u{02DB}',
        0x1E => '\u{02DA}',
        0x80 => '\u{2022}',
        0x81 => '\u{2020}',
        0x82 => '\u{2021}',
        0x83 => '\u{2026}',
        0x84 => '\u{2014}',
        0x85 => '\u{2013}',
        0x86 => '\u{02C6}',
        0x87 => '\u{2030}',
        0x88 => '\u{2122}',
        0x89 => '\u{2039}',
        0x8A => '\u{203A}',
        // 0xA0–0xFF 与 Latin-1 相同；0x1F 和 0x8B–0x9F 没有定义。
        0xA0..=0xFF => byte as char,
        _ => '\u{FFFD}',
    }
}

/// 把没有 BOM 的 PDF 字节串解码成文本。
///
/// 顺序是：合法的 UTF-8 多字节序列 → UTF-8；否则按规范的 PDFDocEncoding；
/// 都不行时保留字节并用 U+FFFD 代替解不出的部分。纯 ASCII 三种结果相同。
pub(crate) fn decode_pdf_text_bytes(bytes: &[u8]) -> String {
    if bytes.is_ascii() {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let mut text = String::with_capacity(bytes.len());
    for &byte in bytes {
        match byte {
            0x00..=0x17 => text.push(byte as char),
            0x18..=0xFF => text.push(pdf_doc_encoding_char(byte)),
        }
    }
    text
}

// 默认外观串里的字号（`Tf` 前面那个数）。没有写、或者不是正数时按 12 算。
fn parse_font_size_from_da(da: &str) -> f32 {
    FONT_SIZE_PATTERN
        .captures(da)
        .and_then(|caps| caps.get(1))
        .and_then(|m| m.as_str().parse::<f32>().ok())
        .filter(|size| *size > 0.0)
        .unwrap_or(12.0)
}

fn parse_font_resource_name_from_da(da: &str) -> Option<String> {
    // 这一步是在 DA 字符串里找“字体的名字”。
    // 例如 `/Courier 14 Tf` 里，我们要拿到的就是 `Courier`。
    // 后面生成 AP 外观流时，必须用同一个名字，
    // 不然有些 PDF 阅读器会显示成另一种默认字体。
    FONT_NAME_PATTERN
        .captures(da)
        .and_then(|caps| caps.get(1))
        .map(|m| m.as_str().to_string())
}

fn normalize_base_font_name(font_resource: &str) -> String {
    // 有些名字是缩写。
    // 比如 `Helv` 实际表示 `Helvetica`。
    // PDF 里“资源名”和“真正的字体名”可以不是同一个东西，
    // 所以这里把常见缩写翻译成正式名字。
    match font_resource {
        "Helv" => "Helvetica".to_string(),
        "HeBo" => "Helvetica-Bold".to_string(),
        "HeOb" => "Helvetica-Oblique".to_string(),
        "HeBO" => "Helvetica-BoldOblique".to_string(),
        "Cour" => "Courier".to_string(),
        "CoBo" => "Courier-Bold".to_string(),
        "CoOb" => "Courier-Oblique".to_string(),
        "CoBO" => "Courier-BoldOblique".to_string(),
        "TiRo" => "Times-Roman".to_string(),
        "TiBo" => "Times-Bold".to_string(),
        "TiIt" => "Times-Italic".to_string(),
        "TiBI" => "Times-BoldItalic".to_string(),
        "Symb" => "Symbol".to_string(),
        "ZaDb" => "ZapfDingbats".to_string(),
        other => other.to_string(),
    }
}

// 从 `defaultstyle` 串里读对齐方式：`text-align` 写的是 `center` 得 1，`right` 得 2，
// 其余情况（包括没写）都是 0，也就是左对齐。
fn parse_alignment_from_style(style: Option<&str>) -> i32 {
    let Some(style) = style else {
        return 0;
    };

    for segment in style.split(';') {
        let mut parts = segment.splitn(2, ':');
        let property = parts.next().map(|s| s.trim().to_ascii_lowercase());
        let value = parts.next().map(|s| s.trim().to_ascii_lowercase());

        if property.as_deref() == Some("text-align") {
            return match value.as_deref() {
                Some("center") => 1,
                Some("right") => 2,
                _ => 0,
            };
        }
    }

    0
}

/// 从 FreeText 的 `defaultstyle` 串里取出文字颜色（`color:#4E7DE9`）。
///
/// Acrobat 这类工具常常把真正的文字颜色写在 `defaultstyle` 里，同时把默认外观串（`/DA`）里的颜色写成白色，
/// 因为它们指望外观流自己带上颜色。这里的外观流是库自己画的，所以要让样式里的颜色优先于 `/DA` 里的白色，
/// 否则文字会被画成白色，看起来就像没有显示出来。
fn parse_color_from_style(style: Option<&str>) -> Option<String> {
    let style = style?;
    for segment in style.split(';') {
        if let Some((property, value)) = segment.split_once(':') {
            if property.trim().eq_ignore_ascii_case("color") {
                let value = value.trim();
                if Color::from_hex(value).is_some() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

#[derive(Debug, Clone)]
struct FreeTextRenderSpec {
    // 真正要画出来的文字内容。
    contents: String,
    // PDF 里的默认外观字符串（DA）。
    // 里面通常带字体、字号、颜色这类信息。
    da: String,
    // 对齐方式：0=左对齐，1=居中，2=右对齐。
    align: i32,
    // 是否包含中文/中日韩文字。
    // 这个标记会决定后面走“普通文字 AP”还是“字形轮廓 AP”。
    is_cjk: bool,
    // 文本框的背景色，也就是 XFDF 的 `color`（PDF 的 `/C`）。`None` 表示没有底色。
    // WebViewer 导入 XFDF 时把它铺满文本框，再在上面画边框和文字，这里照做。
    background: Option<(f32, f32, f32)>,
}

// 这个结构体是给 ttf-parser 用的“画笔”。
// 字体库告诉我们：一个字形要 move_to / line_to / curve_to 到哪里，
// 我们就在这里把这些动作翻译成 PDF path 命令。
struct GlyphPathBuilder {
    path: String,
    current_x: f32,
    current_y: f32,
    start_x: f32,
    start_y: f32,
    has_current_point: bool,
}

impl GlyphPathBuilder {
    fn new() -> Self {
        Self {
            path: String::new(),
            current_x: 0.0,
            current_y: 0.0,
            start_x: 0.0,
            start_y: 0.0,
            has_current_point: false,
        }
    }
}

// ttf-parser 回调字形轮廓时用的“画笔”：直线写成 `l`，三次曲线写成 `c`。
// 二次曲线（TrueType 字形用它）PDF 里没有对应命令，按标准的 2/3 公式换算成三次曲线。
// 记住当前点和起点，是因为换算二次曲线要用当前点，闭合路径（`h`）后当前点要回到起点。
impl OutlineBuilder for GlyphPathBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.push_str(&format!("{} {} m\n", x, y));
        self.current_x = x;
        self.current_y = y;
        self.start_x = x;
        self.start_y = y;
        self.has_current_point = true;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.push_str(&format!("{} {} l\n", x, y));
        self.current_x = x;
        self.current_y = y;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if !self.has_current_point {
            self.move_to(x, y);
            return;
        }

        let x0 = self.current_x;
        let y0 = self.current_y;
        let c1x = x0 + (2.0 / 3.0) * (x1 - x0);
        let c1y = y0 + (2.0 / 3.0) * (y1 - y0);
        let c2x = x + (2.0 / 3.0) * (x1 - x);
        let c2y = y + (2.0 / 3.0) * (y1 - y);
        self.path
            .push_str(&format!("{} {} {} {} {} {} c\n", c1x, c1y, c2x, c2y, x, y));
        self.current_x = x;
        self.current_y = y;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path
            .push_str(&format!("{} {} {} {} {} {} c\n", x1, y1, x2, y2, x, y));
        self.current_x = x;
        self.current_y = y;
    }

    fn close(&mut self) {
        self.path.push_str("h\n");
        self.current_x = self.start_x;
        self.current_y = self.start_y;
    }
}

/// 负责 PDF 注释导入与导出的核心对象。
///
/// 它提供三类常见能力：
/// - 从 PDF 中读取注释
/// - 把 XFDF 注释导出到新的 PDF
/// - 把 XFDF 注释合并到现有 PDF
///
/// 创建它不需要任何参数，也不占文件句柄；一次调用结束后不保留状态，同一个实例可以反复使用。
/// 导出时涉及的页面大小只在 [`with_page_size`](Self::with_page_size) 里设置。
///
/// # 示例
///
/// 写出一个带注释的 PDF，再读回来：
///
/// ```
/// use pdfxml::{PdfAnnotationExporter, XfdfDocument};
///
/// let doc = XfdfDocument::parse(r##"<xfdf xmlns="http://ns.adobe.com/xfdf/">
///   <annots><square page="0" rect="100,600,300,750" color="#FF0000"/></annots>
/// </xfdf>"##)?;
/// # let output = std::env::temp_dir().join(format!("pdfxml-doctest-{}.pdf", std::process::id()));
/// # let output = output.as_path();
///
/// let mut exporter = PdfAnnotationExporter::new();
/// exporter.export_to_new_pdf(&doc, output)?;
///
/// let report = exporter.load_annotations_from_pdf_with_report(output)?;
/// assert_eq!(report.document.annotations.len(), 1);
/// assert!(report.skipped.is_empty());
/// # let _ = std::fs::remove_file(output);
/// # Ok::<(), pdfxml::PdfXmlError>(())
/// ```
pub struct PdfAnnotationExporter {
    // 默认页面大小。创建“新 PDF”时会用到它。
    // 目前默认值接近 A4（595 x 842 point）。
    page_size: (f64, f64),
    pending_link_destinations: Vec<(lopdf::ObjectId, usize)>,
}

/// 读 PDF 时被跳过的一条注释。
///
/// 跳过不代表整个文件读不了：其他注释照常返回，这里逐条列出没读进来的那些和原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedAnnotation {
    /// 这条注释所在的页，从 0 开始。
    pub page: usize,
    /// PDF 注释字典里的 `/Subtype`，读不到时是 `"未知"`。
    pub subtype: String,
    /// 注释名（`/NM`），只有类型不支持时才读。
    pub name: Option<String>,
    /// 跳过原因，一句给人看的中文说明。
    pub reason: String,
}

/// [`PdfAnnotationExporter::load_annotations_from_pdf_with_report`] 的结果。
#[derive(Debug, Clone)]
pub struct PdfReadReport {
    /// 读出来的注释，都在 [`annotations`](XfdfDocument::annotations) 里，页码已换算成从 0 开始。
    pub document: XfdfDocument,
    /// 没读进来的注释，按在 PDF 里出现的顺序排列。全部读进来时是空的。
    pub skipped: Vec<SkippedAnnotation>,
}

impl Default for PdfAnnotationExporter {
    fn default() -> Self {
        Self::new()
    }
}

impl PdfAnnotationExporter {
    /// 创建一个导出器，页面大小为 A4（595 × 842 磅）。
    ///
    /// 这个大小只用于导出器**自己新建**的页面；合并到已有 PDF 时，原有页面保持原来的大小。
    ///
    /// # 示例
    ///
    /// ```
    /// use pdfxml::PdfAnnotationExporter;
    ///
    /// let exporter = PdfAnnotationExporter::new();
    /// let _ = exporter;
    /// ```
    pub fn new() -> Self {
        Self {
            page_size: (595.0, 842.0),
            pending_link_destinations: Vec::new(),
        }
    }

    /// 创建一个自定义页面大小的导出器，单位是 PDF 磅（1 磅 = 1/72 英寸，Letter 是 616 × 792）。
    ///
    /// 和 [`new`](Self::new) 一样，只影响导出器新建的页面：导出到新 PDF 时的全部页面，
    /// 以及合并时因为 XFDF 页码超出原 PDF 而补建的页面。原 PDF 已有的页面不会被缩放或改写。
    ///
    /// # 示例
    ///
    /// ```
    /// use pdfxml::PdfAnnotationExporter;
    ///
    /// let exporter = PdfAnnotationExporter::with_page_size(616.0, 792.0);
    /// let _ = exporter;
    /// ```
    pub fn with_page_size(width: f64, height: f64) -> Self {
        Self {
            page_size: (width, height),
            pending_link_destinations: Vec::new(),
        }
    }

    fn candidate_chinese_font_paths() -> Vec<PathBuf> {
        // 先尊重外部显式指定的字体路径，再回退到各平台常见位置。
        let mut paths = Vec::new();

        if let Ok(path) = std::env::var("PDFXML_CJK_FONT") {
            let trimmed = path.trim();
            if !trimmed.is_empty() {
                paths.push(PathBuf::from(trimmed));
            }
        }

        paths.extend([
            PathBuf::from("C:/Windows/Fonts/simsun.ttc"),
            PathBuf::from("C:/Windows/Fonts/msyh.ttc"),
            PathBuf::from("C:/Windows/Fonts/simhei.ttf"),
            PathBuf::from("C:/Windows/Fonts/simkai.ttf"),
            PathBuf::from("C:/Windows/Fonts/simsunb.ttf"),
            PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
            PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"),
            PathBuf::from("/System/Library/Fonts/STHeiti Light.ttc"),
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc"),
            PathBuf::from("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttf"),
            PathBuf::from("/usr/share/fonts/truetype/arphic/ukai.ttc"),
            PathBuf::from("/usr/share/fonts/truetype/arphic/uming.ttc"),
        ]);

        paths
    }

    fn load_chinese_font_bytes() -> Result<(PathBuf, Vec<u8>)> {
        // 找到第一份可用中文字体后就直接读取。
        // 后面的中文 FreeText 外观流会拿它的字形轮廓来画字。
        for path in Self::candidate_chinese_font_paths() {
            if path.exists() {
                info!("使用中文字体轮廓: {:?}", path);
                let bytes = fs::read(&path).map_err(|e| {
                    PdfXmlError::PdfProcessing(format!("读取字体失败 {:?}: {}", path, e))
                })?;
                return Ok((path, bytes));
            }
        }
        Err(PdfXmlError::PdfProcessing(
            "未找到可用的中文字体文件；可通过环境变量 PDFXML_CJK_FONT 指定字体路径".to_string(),
        ))
    }

    fn parse_chinese_face<'a>(font_path: &Path, bytes: &'a [u8]) -> Result<Face<'a>> {
        // TTC/OTC 这类集合字体不能假设目标字库永远在 face 0。
        // 这里会依次尝试多个索引，提高跨平台兼容性。
        let max_faces = if font_path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "ttc" | "otc"))
            .unwrap_or(false)
        {
            8
        } else {
            1
        };

        let mut last_error = None;
        for index in 0..max_faces {
            match Face::parse(bytes, index) {
                Ok(face) => return Ok(face),
                Err(err) => last_error = Some((index, err)),
            }
        }

        match last_error {
            Some((index, err)) => Err(PdfXmlError::PdfProcessing(format!(
                "解析中文字体失败 {:?} (face index {}): {}",
                font_path, index, err
            ))),
            None => Err(PdfXmlError::PdfProcessing(format!(
                "解析中文字体失败 {:?}",
                font_path
            ))),
        }
    }

    fn build_freetext_render_spec(annotation: &FreeTextAnnotation) -> Option<FreeTextRenderSpec> {
        // 把 FreeText 画出来需要的信息先整理好：文字内容、带文字色的默认外观串、对齐方式、是不是中日韩文字。
        // 后面生成西文外观流和中文外观流时都只看这份说明。
        let base = &annotation.base;
        let contents = base.contents.as_ref()?.trim().to_string();
        if contents.is_empty() {
            return None;
        }

        // 文字色先看 TextColor，再看 defaultstyle 里的 color:。不看注释主色 `/C`：
        // FreeText 上它是填充色（背景），不是文字色；而且 Acrobat 常把 `/DA` 写成白色、真正的文字色放在 defaultstyle 里。
        let style_color = parse_color_from_style(annotation.default_style.as_deref());
        let preferred_text_color = annotation.text_color.as_deref().or(style_color.as_deref());
        let align = if annotation.align != 0 {
            annotation.align
        } else {
            parse_alignment_from_style(annotation.default_style.as_deref())
        };
        let is_cjk = contains_chinese(&contents);

        // 这里的 da 只给外观流画文字用：文字色已经放进去了。
        // 写进注释字典的 `/DA` 不带文字色，见 `build_freetext_annotation`。
        Some(FreeTextRenderSpec {
            contents,
            da: apply_text_color_to_da(
                &Self::freetext_base_da(annotation, is_cjk),
                preferred_text_color,
            ),
            align,
            is_cjk,
            background: Self::freetext_background(annotation),
        })
    }

    /// 写进 PDF `/DA` 的字符串：输入的默认外观串原样保留（包括颜色算子），只有中日韩文字才换字体。
    fn freetext_base_da(annotation: &FreeTextAnnotation, is_cjk: bool) -> String {
        let default_appearance = annotation
            .default_appearance
            .as_deref()
            .filter(|da| !da.trim().is_empty());
        // 中日韩文字必须引用一个阅读器重新生成外观时也找得到的字体。页面资源里的 `/F0` 不行：
        // 它带的是 GBK 编码，表示不了写进 `/Contents` 的 UTF-16 文本。所以用标准的不嵌入字体 STSong-Light。
        match default_appearance {
            Some(da) if is_cjk => replace_font_in_da(da, "/STSong-Light"),
            Some(da) => da.trim().to_string(),
            None if is_cjk => "/STSong-Light 12 Tf".to_string(),
            None => "/Helvetica 12 Tf".to_string(),
        }
    }

    /// FreeText 写进 PDF 的 `/DS`，以及是否还需要 `/TextColor`（WebViewer 自己的扩展键）。
    ///
    /// WebViewer 读 PDF 时的文字色是 `/TextColor` → `/DS` 的 `color:` → `/DA` 的 `rg` → 黑色，
    /// 和它读 XFDF 时的优先级一致（`TextColor` 属性压过默认样式），也就是模型里 `text_color` 的优先级。
    ///
    /// `/DA` 里的 `rg` 是边框色，不能再借它传文字色，所以：
    /// - 默认样式里没有文字色、按上面的顺序回退也得不到它时，补进 `/DS`（Acrobat 也认 `color:`）；
    /// - 默认样式里有、但和 `text_color` 不一致时，只能用 `/TextColor` 压过去。
    fn build_freetext_ds(
        annotation: &FreeTextAnnotation,
        da: &str,
    ) -> (Option<String>, Option<Color>) {
        let style = annotation.default_style.as_deref();
        let style_color = parse_color_from_style(style).and_then(|hex| Color::from_hex(&hex));
        let Some(text_color) = annotation.text_color.as_deref().and_then(Color::from_hex) else {
            return (annotation.default_style.clone(), None);
        };
        if let Some(style_color) = style_color {
            let conflicts =
                !color_close((style_color.r, style_color.g, style_color.b), &text_color);
            return (
                annotation.default_style.clone(),
                conflicts.then_some(text_color),
            );
        }
        let fallback = border_color_from_da(da).unwrap_or((0.0, 0.0, 0.0));
        if color_close(fallback, &text_color) {
            return (annotation.default_style.clone(), None);
        }
        let property = format!("color: {};", color_hex(&text_color));
        let style = match style {
            Some(existing) if !existing.trim().is_empty() => {
                let existing = existing.trim_end().trim_end_matches(';').trim_end();
                format!("{existing}; {property}")
            }
            _ => property,
        };
        (Some(style), None)
    }

    /// FreeText 最终写进 PDF 的 `/DA`，以及外观里边框和引出线用的颜色（`None` 表示不画）。
    ///
    /// 边框色只认默认外观串里的第一个 `rg`，没有就不画边框。WebViewer 没有边框色时也不画
    /// （只有同时给了填充色 `color` 时它把填充色当边框色，和底色同色，看不出来）。
    /// 引出线例外：没有边框色的引出线看不见，所以按文字色 → 填充色 → 黑色取一个，
    /// 并写进 `/DA`，让 WebViewer 读到的边框色和外观流里画的一致。
    fn freetext_border(
        annotation: &FreeTextAnnotation,
        base_da: &str,
        spec: Option<&FreeTextRenderSpec>,
    ) -> (String, Option<(f32, f32, f32)>) {
        if let Some(rgb) = border_color_from_da(base_da) {
            return (base_da.to_string(), Some(rgb));
        }
        if annotation.callout.is_none() {
            return (base_da.to_string(), None);
        }
        let rgb = spec
            .map(|s| extract_fill_color_from_da(&s.da))
            .or_else(|| Self::freetext_background(annotation))
            .unwrap_or((0.0, 0.0, 0.0));
        (
            format!("{} {} {} rg {}", rgb.0, rgb.1, rgb.2, base_da),
            Some(rgb),
        )
    }

    /// FreeText 的背景色，也就是 XFDF 的 `color`（PDF 的 `/C`）。
    /// WebViewer 导入 XFDF 时把它铺满文本框，再在上面画边框和文字。
    fn freetext_background(annotation: &FreeTextAnnotation) -> Option<(f32, f32, f32)> {
        annotation
            .base
            .color
            .as_deref()
            .and_then(Color::from_hex)
            .map(|c| (c.r, c.g, c.b))
    }

    /// 只有一层底色、没有文字的外观流，给正文为空的 FreeText 用：它仍然是一块有底色的框。
    fn build_background_ap_stream(
        rect: Option<&Rect>,
        background: (f32, f32, f32),
    ) -> lopdf::Object {
        // 画布和带文字的外观流一样大，都是注释矩形的宽高。
        let (width, height) = match rect {
            Some(rect) => (
                ((rect.right - rect.left).abs() as f32).max(1.0),
                ((rect.top - rect.bottom).abs() as f32).max(16.0),
            ),
            None => (100.0, 20.0),
        };
        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(width),
                    lopdf::Object::Real(height),
                ]),
            ),
        ]);
        let fill = background_commands(Some(background), width, height);
        let content = format!("q\n{fill}Q\n");
        lopdf::Object::Stream(lopdf::Stream::new(stream_dict, content.into_bytes()))
    }
    // 这里专门负责“公共字段”。
    // 也就是说，只要大多数注释都会有的字段，
    // 比如位置、名字、内容、颜色、日期，就统一在这里写进 PDF。
    fn set_common_annotation_fields(dict: &mut lopdf::Dictionary, base: &AnnotationBase) {
        if let Some(r) = base.rect.as_ref() {
            dict.set(
                "Rect",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(r.left as f32),
                    lopdf::Object::Real(r.bottom as f32),
                    lopdf::Object::Real(r.right as f32),
                    lopdf::Object::Real(r.top as f32),
                ]),
            );
        } else {
            dict.set(
                "Rect",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(100.0),
                    lopdf::Object::Real(700.0),
                    lopdf::Object::Real(200.0),
                    lopdf::Object::Real(720.0),
                ]),
            );
        }

        // `name` 是这条注释自己的名字。
        // 在 PDF 里，它要写到 `NM` 字段里。
        // 之后如果有 Popup 要找到它，或者我们想把 PDF 再导回 XFDF，
        // 都要靠这个名字，所以这里不能省略。
        // 没有 BOM 的字节串按规范是 PDFDocEncoding；非 ASCII 文本一律写成带 BOM 的 UTF-16BE，
        // 日文、韩文和带重音的字母才不会在规范的阅读器里变成乱码。
        if let Some(name) = &base.name {
            dict.set("NM", pdf_text_string(name));
        }

        if let Some(c) = &base.contents {
            dict.set("Contents", pdf_text_string(c));
        }
        if let Some(t) = &base.title {
            dict.set("T", pdf_text_string(t));
        }
        if let Some(s) = &base.subject {
            dict.set("Subj", pdf_text_string(s));
        }

        if let Some(cs) = &base.color {
            if let Some(c) = Color::from_hex(cs) {
                dict.set(
                    "C",
                    lopdf::Object::Array(vec![
                        lopdf::Object::Real(c.r),
                        lopdf::Object::Real(c.g),
                        lopdf::Object::Real(c.b),
                    ]),
                );
            }
        } else {
            dict.set(
                "C",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(1.0),
                    lopdf::Object::Real(1.0),
                    lopdf::Object::Real(0.0),
                ]),
            );
        }

        if let Some(rich) = base.extra.get("contents-richtext") {
            dict.set("RC", pdf_text_string(rich));
        }
        if let Some(intent) = &base.intent {
            dict.set("IT", lopdf::Object::Name(intent.as_bytes().to_vec()));
        }

        if let Some(dt) = &base.modification_date {
            dict.set(
                "M",
                lopdf::Object::String(dt.clone().into_bytes(), lopdf::StringFormat::Literal),
            );
        }
        if let Some(dt) = &base.creation_date {
            dict.set(
                "CreationDate",
                lopdf::Object::String(dt.clone().into_bytes(), lopdf::StringFormat::Literal),
            );
        }
        // XFDF 的 opacity 对应 PDF 注释字典里的 CA。
        // `opacity` 就是不透明度。
        // 1.0 表示完全不透明，0.4 表示比较透明。
        // PDF 里保存它的字段叫 `CA`。
        // 如果这里不写，之后从 PDF 读回来时就只会看到默认值 1.0。
        if (base.opacity - 1.0).abs() > f32::EPSILON {
            dict.set("CA", lopdf::Object::Real(base.opacity.clamp(0.0, 1.0)));
        }
        if base.flags != 0 {
            dict.set("F", lopdf::Object::Integer(base.flags as i64));
        }
    }

    // 每种注释都有的部分：`/Type /Annot`、按注释种类写的 `/Subtype`，再加上公共字段。
    fn build_base_annotation_dict(annotation: &Annotation) -> lopdf::Dictionary {
        let subtype = match annotation {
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
        };

        let mut dict = lopdf::Dictionary::new();
        dict.set("Type", lopdf::Object::Name(b"Annot".to_vec()));
        dict.set("Subtype", lopdf::Object::Name(subtype.as_bytes().to_vec()));
        Self::set_common_annotation_fields(&mut dict, annotation.base());
        dict
    }
    // AP 可以理解成“这条注释真正画出来长什么样”。
    // 对普通西文文字来说，这里做的事情就是：
    // 1. 算出一个框
    // 2. 选字体和颜色
    // 3. 把文字画进这个框里
    fn build_text_ap_stream(spec: &FreeTextRenderSpec, rect: Option<&Rect>) -> lopdf::Object {
        // 字体取默认外观串里写的那个；字号没有或无效时按 12 算。
        let font_size = parse_font_size_from_da(&spec.da);
        // 外观流里的字体资源名必须和 `/DA` 里的一致：阅读器显示 FreeText 时优先看外观流，
        // 两边字体不一样，显示出来的字就会和再次编辑时不一样。
        let font_resource =
            parse_font_resource_name_from_da(&spec.da).unwrap_or_else(|| "Helvetica".to_string());
        let base_font = normalize_base_font_name(&font_resource);
        let (width, height) = if let Some(rect) = rect {
            (
                ((rect.right - rect.left).abs() as f32).max(1.0),
                ((rect.top - rect.bottom).abs() as f32).max(font_size + 4.0),
            )
        } else {
            (100.0, (font_size + 4.0).max(20.0))
        };

        let (r, g, b) = extract_fill_color_from_da(&spec.da);
        // 注释内容可能包含多行文本。PDF 的一个 Tj 只画一行，
        // 所以这里按行拆分，每行单独设置文本矩阵，避免多行叠在一起。
        let line_height = font_size * 1.2;
        let top_baseline = (height - font_size).max(2.0);
        let max_lines = (((top_baseline - 2.0) / line_height).floor() as usize).max(1);
        let mut text_ops = String::new();
        let rendered = normalize_ap_text(&spec.contents);
        for (index, line) in rendered.lines().take(max_lines).enumerate() {
            // 这里的 text_width 只是一个近似值，目的不是排版系统级精确，
            // 而是让左中右对齐大致可用。
            let line_width = line.chars().count() as f32 * font_size * 0.55;
            let x = if spec.align == 1 {
                ((width - line_width) / 2.0).max(2.0)
            } else if spec.align == 2 {
                (width - line_width - 2.0).max(2.0)
            } else {
                2.0
            };
            let baseline = (top_baseline - index as f32 * line_height).max(2.0);
            text_ops.push_str(&format!(
                "1 0 0 1 {} {} Tm\n({}) Tj\n",
                x,
                baseline,
                escape_pdf_literal_string(line)
            ));
        }

        // 有底色时先把整块画布涂成背景色，再在上面画文字。
        let background = background_commands(spec.background, width, height);
        let content = format!(
            "q\n{background}{} {} {} rg\nBT\n/{} {} Tf\n{}ET\nQ\n",
            r, g, b, font_resource, font_size, text_ops
        );

        let mut helv = lopdf::Dictionary::new();
        helv.set("Type", lopdf::Object::Name(b"Font".to_vec()));
        helv.set("Subtype", lopdf::Object::Name(b"Type1".to_vec()));
        helv.set("BaseFont", lopdf::Object::Name(base_font.into_bytes()));

        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(width),
                    lopdf::Object::Real(height),
                ]),
            ),
            (
                "Resources",
                lopdf::Object::Dictionary({
                    let mut resources = lopdf::Dictionary::new();
                    resources.set(
                        "Font",
                        lopdf::Object::Dictionary({
                            let mut fonts = lopdf::Dictionary::new();
                            fonts.set(font_resource.as_bytes(), lopdf::Object::Dictionary(helv));
                            fonts
                        }),
                    );
                    resources
                }),
            ),
        ]);

        lopdf::Object::Stream(lopdf::Stream::new(stream_dict, content.into_bytes()))
    }

    fn build_cjk_ap_stream(
        spec: &FreeTextRenderSpec,
        rect: Option<&Rect>,
    ) -> Result<lopdf::Object> {
        // 标准 14 款字体里没有中文字形，所以不走“用字体写字”那条路，
        // 而是取出系统中文字体的字形轮廓，把每个字当成路径填出来。阅读器不需要装这款字体。
        let (font_path, font_bytes) = Self::load_chinese_font_bytes()?;
        let face = Self::parse_chinese_face(&font_path, &font_bytes)?;
        let font_size = parse_font_size_from_da(&spec.da);
        let (width, height) = if let Some(rect) = rect {
            (
                ((rect.right - rect.left).abs() as f32).max(1.0),
                ((rect.top - rect.bottom).abs() as f32).max(font_size + 4.0),
            )
        } else {
            (100.0, (font_size + 4.0).max(20.0))
        };

        let (r, g, b) = extract_fill_color_from_da(&spec.da);
        let units_per_em = face.units_per_em() as f32;
        let scale = font_size / units_per_em;
        // 多行文本：每行单独排版，行与行之间按字号推进。
        let line_height = font_size * 1.2;
        let top_baseline = (height - font_size).max(2.0) + font_size * 0.15;
        let max_lines = (((top_baseline - 2.0) / line_height).floor() as usize).max(1);

        // 有底色时先把整块画布涂成背景色，再填字形。
        let background = background_commands(spec.background, width, height);
        let mut content = format!("q\n{background}{} {} {} rg\n", r, g, b);
        let rendered = normalize_ap_text(&spec.contents);
        for (line_index, line) in rendered.lines().take(max_lines).enumerate() {
            let baseline = (top_baseline - line_index as f32 * line_height).max(2.0);
            let advances: Vec<f32> = line
                .chars()
                .map(|ch| {
                    face.glyph_index(ch)
                        .and_then(|gid| face.glyph_hor_advance(gid))
                        .map(|w| w as f32 * scale)
                        .unwrap_or(font_size)
                })
                .collect();
            let total_advance: f32 = advances.iter().sum();
            let mut x_cursor = if spec.align == 1 {
                ((width - total_advance) / 2.0).max(2.0)
            } else if spec.align == 2 {
                (width - total_advance - 2.0).max(2.0)
            } else {
                2.0
            };

            for (index, ch) in line.chars().enumerate() {
                if let Some(glyph_id) = face.glyph_index(ch) {
                    let mut builder = GlyphPathBuilder::new();
                    if face.outline_glyph(glyph_id, &mut builder).is_some() {
                        // 对每个字符：
                        // 1. 取字形轮廓
                        // 2. 缩放到目标字号
                        // 3. 平移到当前 x_cursor 位置
                        // 4. 用 path 填充出来
                        content.push_str("q\n");
                        content.push_str(&format!(
                            "{} 0 0 {} {} {} cm\n",
                            scale, scale, x_cursor, baseline
                        ));
                        content.push_str(&builder.path);
                        content.push_str("f\nQ\n");
                    }
                }
                x_cursor += advances[index].max(font_size * 0.5);
            }
        }
        content.push_str("Q\n");

        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(width),
                    lopdf::Object::Real(height),
                ]),
            ),
        ]);

        Ok(lopdf::Object::Stream(lopdf::Stream::new(
            stream_dict,
            content.into_bytes(),
        )))
    }

    fn decode_stamp_image_data(image_data: &str) -> Result<Vec<u8>> {
        // stamp 里的图片通常是 data URL/base64，这里先把它还原成原始字节。
        let encoded = image_data
            .split(",")
            .nth(1)
            .ok_or_else(|| PdfXmlError::PdfProcessing("无效的 stamp imagedata 格式".to_string()))?;
        let normalized = encoded
            .replace("\\n", "")
            .replace("\\r", "")
            .replace(char::is_whitespace, "");
        base64::engine::general_purpose::STANDARD
            .decode(normalized)
            .map_err(|e| PdfXmlError::PdfProcessing(format!("解码 stamp 图片失败: {}", e)))
    }

    // 图章注释的外观流。`imagedata` 是 data URL（base64 编码的图片）时，把图片嵌进 PDF，
    // 作为图像 XObject，透明通道拆成单独的 `/SMask`。没有图片数据或没有矩形时不生成外观。
    fn build_stamp_ap_stream(
        &self,
        document: &mut lopdf::Document,
        annotation: &StampAnnotation,
    ) -> Result<Option<lopdf::Object>> {
        let Some(image_data) = annotation.image_data.as_deref() else {
            return Ok(None);
        };
        let Some(rect) = annotation.base.rect.as_ref() else {
            return Ok(None);
        };

        let image_bytes = Self::decode_stamp_image_data(image_data)?;
        let image = image::load_from_memory(&image_bytes)
            .map_err(|e| PdfXmlError::PdfProcessing(format!("解析 stamp 图片失败: {}", e)))?;
        let rgba = image.to_rgba8();
        let (img_width, img_height) = image.dimensions();

        let mut rgb_bytes = Vec::with_capacity((img_width * img_height * 3) as usize);
        let mut alpha_bytes = Vec::with_capacity((img_width * img_height) as usize);
        for pixel in rgba.pixels() {
            rgb_bytes.extend_from_slice(&[pixel[0], pixel[1], pixel[2]]);
            alpha_bytes.push(pixel[3]);
        }

        let smask_id = document.add_object(lopdf::Stream::new(
            lopdf::Dictionary::from_iter(vec![
                ("Type", lopdf::Object::Name(b"XObject".to_vec())),
                ("Subtype", lopdf::Object::Name(b"Image".to_vec())),
                ("Width", lopdf::Object::Integer(img_width as i64)),
                ("Height", lopdf::Object::Integer(img_height as i64)),
                ("ColorSpace", lopdf::Object::Name(b"DeviceGray".to_vec())),
                ("BitsPerComponent", lopdf::Object::Integer(8)),
            ]),
            alpha_bytes,
        ));

        let image_stream = lopdf::Stream::new(
            lopdf::Dictionary::from_iter(vec![
                ("Type", lopdf::Object::Name(b"XObject".to_vec())),
                ("Subtype", lopdf::Object::Name(b"Image".to_vec())),
                ("Width", lopdf::Object::Integer(img_width as i64)),
                ("Height", lopdf::Object::Integer(img_height as i64)),
                ("ColorSpace", lopdf::Object::Name(b"DeviceRGB".to_vec())),
                ("BitsPerComponent", lopdf::Object::Integer(8)),
                ("SMask", lopdf::Object::Reference(smask_id)),
            ]),
            rgb_bytes,
        );
        let image_id = document.add_object(image_stream);

        let width = ((rect.right - rect.left).abs() as f32).max(1.0);
        let height = ((rect.top - rect.bottom).abs() as f32).max(1.0);
        let content = format!("q\n{} 0 0 {} 0 0 cm\n/Im0 Do\nQ\n", width, height);

        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(width),
                    lopdf::Object::Real(height),
                ]),
            ),
            (
                "Resources",
                lopdf::Object::Dictionary({
                    let mut resources = lopdf::Dictionary::new();
                    resources.set(
                        "XObject",
                        lopdf::Object::Dictionary({
                            let mut xobjects = lopdf::Dictionary::new();
                            xobjects.set("Im0", lopdf::Object::Reference(image_id));
                            xobjects
                        }),
                    );
                    resources
                }),
            ),
        ]);

        Ok(Some(lopdf::Object::Stream(lopdf::Stream::new(
            stream_dict,
            content.into_bytes(),
        ))))
    }
    // 方框注释的外观流。边框往里缩半个线宽，线正好压在 `/Rect` 的边界上；有填充色时一并填充。
    // 没有矩形就不生成外观。
    fn build_square_ap_stream(annotation: &SquareAnnotation) -> Option<lopdf::Object> {
        let rect = annotation.base.rect.as_ref()?;
        let width = ((rect.right - rect.left).abs() as f32).max(1.0);
        let height = ((rect.top - rect.bottom).abs() as f32).max(1.0);
        let line_width = annotation.width;
        let inset = line_width / 2.0;
        let draw_width = (width - line_width).max(0.0);
        let draw_height = (height - line_width).max(0.0);
        let color = annotation
            .base
            .color
            .as_deref()
            .and_then(Color::from_hex)
            .unwrap_or(Color {
                r: 0.894,
                g: 0.259,
                b: 0.204,
            });

        let fill = annotation
            .interior_color
            .as_deref()
            .and_then(Color::from_hex);
        let paint = match (&fill, line_width > 0.0) {
            (Some(_), true) => "B",
            (Some(_), false) => "f",
            (None, true) => "S",
            (None, false) => "n",
        };
        let content = format!(
            "q\n{} {} {} RG\n{}{} w\n{}{} {} {} {} re\n{}\nQ\n",
            color.r,
            color.g,
            color.b,
            fill.as_ref()
                .map(|c| format!("{} {} {} rg\n", c.r, c.g, c.b))
                .unwrap_or_default(),
            line_width,
            Self::border_dash_commands(&annotation.base),
            inset,
            inset,
            draw_width,
            draw_height,
            paint,
        );

        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            ("FormType", lopdf::Object::Integer(1)),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(width),
                    lopdf::Object::Real(height),
                ]),
            ),
            (
                "Matrix",
                lopdf::Object::Array(vec![
                    lopdf::Object::Integer(1),
                    lopdf::Object::Integer(0),
                    lopdf::Object::Integer(0),
                    lopdf::Object::Integer(1),
                    lopdf::Object::Integer(0),
                    lopdf::Object::Integer(0),
                ]),
            ),
            (
                "Resources",
                lopdf::Object::Dictionary(lopdf::Dictionary::new()),
            ),
        ]);

        Some(lopdf::Object::Stream(lopdf::Stream::new(
            stream_dict,
            content.into_bytes(),
        )))
    }

    // 圆注释的外观流。PDF 里没有画椭圆的命令，这里用四段三次贝塞尔曲线拼出来，
    // 系数 0.5523 是让曲线最接近圆弧的经验值。外接矩形不是正方形时画出来是椭圆。
    fn build_circle_ap_stream(annotation: &CircleAnnotation) -> Option<lopdf::Object> {
        let rect = annotation.base.rect.as_ref()?;
        let width = ((rect.right - rect.left).abs() as f32).max(1.0);
        let height = ((rect.top - rect.bottom).abs() as f32).max(1.0);
        let line_width = annotation.width;
        let inset = line_width / 2.0;
        let stroke = annotation
            .base
            .color
            .as_deref()
            .and_then(Color::from_hex)
            .unwrap_or(Color {
                r: 0.894,
                g: 0.259,
                b: 0.204,
            });
        let fill = annotation
            .interior_color
            .as_deref()
            .and_then(Color::from_hex);
        let has_fill = fill.is_some();

        let rx = ((width - line_width).max(0.0)) / 2.0;
        let ry = ((height - line_width).max(0.0)) / 2.0;
        let cx = inset + rx;
        let cy = inset + ry;
        let k = 0.552_284_8_f32;
        let ox = rx * k;
        let oy = ry * k;

        let mut content = format!(
            "q\n{} {} {} RG\n{} w\n",
            stroke.r, stroke.g, stroke.b, line_width
        );
        if let Some(fill) = &fill {
            content.push_str(&format!("{} {} {} rg\n", fill.r, fill.g, fill.b));
        }
        content.push_str(&format!(
            "{} {} m\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{}\nQ\n",
            cx + rx, cy,
            cx + rx, cy + oy, cx + ox, cy + ry, cx, cy + ry,
            cx - ox, cy + ry, cx - rx, cy + oy, cx - rx, cy,
            cx - rx, cy - oy, cx - ox, cy - ry, cx, cy - ry,
            cx + ox, cy - ry, cx + rx, cy - oy, cx + rx, cy,
            if has_fill { if line_width > 0.0 { "b" } else { "f" } }
                else if line_width > 0.0 { "S" } else { "n" }
        ));

        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            ("FormType", lopdf::Object::Integer(1)),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(width),
                    lopdf::Object::Real(height),
                ]),
            ),
            (
                "Resources",
                lopdf::Object::Dictionary(lopdf::Dictionary::new()),
            ),
        ]);

        Some(lopdf::Object::Stream(lopdf::Stream::new(
            stream_dict,
            content.into_bytes(),
        )))
    }

    // 画线段端点的小图形：开箭头、闭合箭头、方块、圆、菱形、短横线、斜杠。
    //
    // `(tip_x, tip_y)` 是端点的位置，`(base_x, base_y)` 是线上另一点，两点决定朝向。
    // `R` 开头的样式（反向箭头）把朝向反过来之后按对应的普通样式画；不认识的样式按开箭头画。
    fn build_arrowhead_path(
        tip_x: f32,
        tip_y: f32,
        base_x: f32,
        base_y: f32,
        size: f32,
        style: &str,
    ) -> Option<String> {
        // 返回一小段 PDF 路径命令，由调用方拼进外观流。
        let style = style.trim();
        if style.is_empty() || style.eq_ignore_ascii_case("None") {
            return None;
        }

        if matches!(style, "ROpenArrow" | "RClosedArrow") {
            return Self::build_arrowhead_path(
                tip_x,
                tip_y,
                tip_x * 2.0 - base_x,
                tip_y * 2.0 - base_y,
                size,
                if style == "ROpenArrow" {
                    "OpenArrow"
                } else {
                    "ClosedArrow"
                },
            );
        }
        let dx = tip_x - base_x;
        let dy = tip_y - base_y;
        let length = (dx * dx + dy * dy).sqrt();
        if length <= f32::EPSILON {
            return None;
        }

        let ux = dx / length;
        let uy = dy / length;
        let px = -uy;
        let py = ux;
        let arrow_len = size.max(6.0);
        let arrow_half_width = (arrow_len * 0.45).max(3.0);
        let bx = tip_x - ux * arrow_len;
        let by = tip_y - uy * arrow_len;
        let lx = bx + px * arrow_half_width;
        let ly = by + py * arrow_half_width;
        let rx = bx - px * arrow_half_width;
        let ry = by - py * arrow_half_width;

        match style {
            "OpenArrow" => Some(format!(
                "{} {} m\n{} {} l\n{} {} m\n{} {} l\nS\n",
                lx, ly, tip_x, tip_y, rx, ry, tip_x, tip_y
            )),
            "ClosedArrow" => Some(format!(
                "{} {} m\n{} {} l\n{} {} l\nh\nB\n",
                lx, ly, tip_x, tip_y, rx, ry
            )),
            "Square" => {
                let half = arrow_half_width.max(3.0);
                Some(format!(
                    "{} {} {} {} re\nB\n",
                    tip_x - half,
                    tip_y - half,
                    half * 2.0,
                    half * 2.0
                ))
            }
            "Circle" => {
                let r = arrow_half_width.max(3.0);
                let k = 0.552_284_8_f32;
                let ox = r * k;
                let oy = r * k;
                Some(format!(
                    "{} {} m\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\nB\n",
                    tip_x + r, tip_y,
                    tip_x + r, tip_y + oy, tip_x + ox, tip_y + r, tip_x, tip_y + r,
                    tip_x - ox, tip_y + r, tip_x - r, tip_y + oy, tip_x - r, tip_y,
                    tip_x - r, tip_y - oy, tip_x - ox, tip_y - r, tip_x, tip_y - r,
                    tip_x + ox, tip_y - r, tip_x + r, tip_y - oy, tip_x + r, tip_y,
                ))
            }
            "Diamond" => Some(format!(
                "{} {} m\n{} {} l\n{} {} l\n{} {} l\nh\nB\n",
                tip_x + ux * arrow_half_width,
                tip_y + uy * arrow_half_width,
                tip_x + px * arrow_half_width,
                tip_y + py * arrow_half_width,
                tip_x - ux * arrow_half_width,
                tip_y - uy * arrow_half_width,
                tip_x - px * arrow_half_width,
                tip_y - py * arrow_half_width,
            )),
            "Butt" | "Slash" => {
                let slant = if style == "Slash" { 0.5 } else { 0.0 };
                Some(format!(
                    "{} {} m\n{} {} l\nS\n",
                    tip_x + (px + ux * slant) * arrow_half_width,
                    tip_y + (py + uy * slant) * arrow_half_width,
                    tip_x - (px + ux * slant) * arrow_half_width,
                    tip_y - (py + uy * slant) * arrow_half_width,
                ))
            }
            _ => Some(format!(
                "{} {} m\n{} {} l\n{} {} m\n{} {} l\nS\n",
                lx, ly, tip_x, tip_y, rx, ry, tip_x, tip_y
            )),
        }
    }

    // 直线注释的外观流：起点到终点的一条线段，两端再画端点样式（`head` 在起点，`tail` 在终点）。
    // 线宽为 0 时线和端点图形都不画。没有矩形、起点或终点时不生成外观。
    fn build_line_ap_stream(annotation: &LineAnnotation) -> Option<lopdf::Object> {
        let rect = annotation.base.rect.as_ref()?;
        let width = ((rect.right - rect.left).abs() as f32).max(1.0);
        let height = ((rect.top - rect.bottom).abs() as f32).max(1.0);
        let line_width = annotation.width;
        let stroke = annotation
            .base
            .color
            .as_deref()
            .and_then(Color::from_hex)
            .unwrap_or(Color {
                r: 0.894,
                g: 0.259,
                b: 0.204,
            });
        let start = Self::parse_point(annotation.start.as_deref()?)?;
        let end = Self::parse_point(annotation.end.as_deref()?)?;
        let sx = (start.0 - rect.left) as f32;
        let sy = (start.1 - rect.bottom) as f32;
        let ex = (end.0 - rect.left) as f32;
        let ey = (end.1 - rect.bottom) as f32;

        let mut content = format!(
            "q\n{} {} {} RG\n{} {} {} rg\n{} w\n{} {} m\n{} {} l\n{}\n[] 0 d\n",
            stroke.r,
            stroke.g,
            stroke.b,
            stroke.r,
            stroke.g,
            stroke.b,
            line_width,
            sx,
            sy,
            ex,
            ey,
            if line_width > 0.0 { "S" } else { "n" }
        );

        if let Some(path) = (line_width > 0.0)
            .then(|| {
                Self::build_arrowhead_path(sx, sy, ex, ey, line_width * 4.0, &annotation.head_style)
            })
            .flatten()
        {
            content.push_str(&path);
        }
        if let Some(path) = (line_width > 0.0)
            .then(|| {
                Self::build_arrowhead_path(ex, ey, sx, sy, line_width * 4.0, &annotation.tail_style)
            })
            .flatten()
        {
            content.push_str(&path);
        }
        content.push_str("Q\n");

        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            ("FormType", lopdf::Object::Integer(1)),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(width),
                    lopdf::Object::Real(height),
                ]),
            ),
            (
                "Resources",
                lopdf::Object::Dictionary(lopdf::Dictionary::new()),
            ),
        ]);

        Some(lopdf::Object::Stream(lopdf::Stream::new(
            stream_dict,
            content.into_bytes(),
        )))
    }

    // 多边形和折线共用的外观流。多边形会闭合路径，并且只有多边形才用填充色，折线不填充。
    // 顶点不是成对的坐标时不生成外观。
    fn build_polygon_ap_stream(annotation: &PolygonAnnotation) -> Option<lopdf::Object> {
        let rect = annotation.base.rect.as_ref()?;
        let width = ((rect.right - rect.left).abs() as f32).max(1.0);
        let height = ((rect.top - rect.bottom).abs() as f32).max(1.0);
        let stroke = annotation
            .base
            .color
            .as_deref()
            .and_then(Color::from_hex)
            .unwrap_or(Color {
                r: 0.894,
                g: 0.259,
                b: 0.204,
            });
        let coords = annotation.vertices.as_deref()?;
        let raw_values: Vec<f64> = coords
            .split_whitespace()
            .flat_map(|pair| pair.split(','))
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .collect();
        if raw_values.len() < 4 || !raw_values.len().is_multiple_of(2) {
            return None;
        }

        let mut points = Vec::new();
        for chunk in raw_values.chunks(2) {
            points.push((
                (chunk[0] - rect.left) as f32,
                (chunk[1] - rect.bottom) as f32,
            ));
        }
        let (first_x, first_y) = points[0];
        let mut path = format!("{} {} m\n", first_x, first_y);
        for (x, y) in points.iter().skip(1) {
            path.push_str(&format!("{} {} l\n", x, y));
        }
        if annotation.is_closed {
            path.push_str("h\n");
        }

        let fill_color = if annotation.is_closed {
            annotation.interior_color.as_deref()
        } else {
            None
        };
        let fill = fill_color.and_then(Color::from_hex);
        let paint = match (&fill, annotation.width > 0.0) {
            (Some(_), true) => "B",
            (Some(_), false) => "f",
            (None, true) => "S",
            (None, false) => "n",
        };
        let content = format!(
            "q\n{} {} {} RG\n{}{} w\n{}{}\nQ\n",
            stroke.r,
            stroke.g,
            stroke.b,
            fill.as_ref()
                .map(|c| format!("{} {} {} rg\n", c.r, c.g, c.b))
                .unwrap_or_default(),
            annotation.width,
            path,
            paint
        );

        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            ("FormType", lopdf::Object::Integer(1)),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(width),
                    lopdf::Object::Real(height),
                ]),
            ),
            (
                "Resources",
                lopdf::Object::Dictionary(lopdf::Dictionary::new()),
            ),
        ]);

        Some(lopdf::Object::Stream(lopdf::Stream::new(
            stream_dict,
            content.into_bytes(),
        )))
    }

    /// FreeText 的默认资源 `/DR`。`/DA` 里写到的字体要能在这里找到，阅读器才会用它来重新生成外观
    ///（找不到就去页面资源里找，再找不到就用自己的默认字体）。
    ///
    /// 中日韩文字配一个 STSong-Light 的 Type0 字体，编码是 UniGB-UCS2-H，能表示 UTF-16 写的 `/Contents`；
    /// 其他文字按标准 14 款字体声明，不嵌入字体文件。
    fn build_freetext_dr(da: &str, is_cjk: bool) -> lopdf::Dictionary {
        let resource_name =
            parse_font_resource_name_from_da(da).unwrap_or_else(|| "Helvetica".to_string());
        let mut fonts = lopdf::Dictionary::new();

        if is_cjk {
            let mut descriptor = lopdf::Dictionary::new();
            descriptor.set("Type", lopdf::Object::Name(b"FontDescriptor".to_vec()));
            descriptor.set("FontName", lopdf::Object::Name(b"STSong-Light".to_vec()));
            descriptor.set("Flags", lopdf::Object::Integer(6));
            descriptor.set(
                "FontBBox",
                lopdf::Object::Array(vec![
                    lopdf::Object::Integer(-25),
                    lopdf::Object::Integer(-254),
                    lopdf::Object::Integer(1000),
                    lopdf::Object::Integer(880),
                ]),
            );
            descriptor.set("ItalicAngle", lopdf::Object::Real(0.0));
            descriptor.set("Ascent", lopdf::Object::Integer(880));
            descriptor.set("Descent", lopdf::Object::Integer(-120));
            descriptor.set("CapHeight", lopdf::Object::Integer(880));
            descriptor.set("StemV", lopdf::Object::Integer(93));

            let mut cid_font = lopdf::Dictionary::new();
            cid_font.set("Type", lopdf::Object::Name(b"Font".to_vec()));
            cid_font.set("Subtype", lopdf::Object::Name(b"CIDFontType0".to_vec()));
            cid_font.set("BaseFont", lopdf::Object::Name(b"STSong-Light".to_vec()));
            cid_font.set(
                "CIDSystemInfo",
                lopdf::Object::Dictionary({
                    let mut info = lopdf::Dictionary::new();
                    info.set(
                        "Registry",
                        lopdf::Object::String(b"Adobe".to_vec(), lopdf::StringFormat::Literal),
                    );
                    info.set(
                        "Ordering",
                        lopdf::Object::String(b"GB1".to_vec(), lopdf::StringFormat::Literal),
                    );
                    info.set("Supplement", lopdf::Object::Integer(4));
                    info
                }),
            );
            cid_font.set("FontDescriptor", lopdf::Object::Dictionary(descriptor));

            let mut type0 = lopdf::Dictionary::new();
            type0.set("Type", lopdf::Object::Name(b"Font".to_vec()));
            type0.set("Subtype", lopdf::Object::Name(b"Type0".to_vec()));
            type0.set("BaseFont", lopdf::Object::Name(b"STSong-Light".to_vec()));
            type0.set("Encoding", lopdf::Object::Name(b"UniGB-UCS2-H".to_vec()));
            type0.set(
                "DescendantFonts",
                lopdf::Object::Array(vec![lopdf::Object::Dictionary(cid_font)]),
            );

            fonts.set(resource_name.as_bytes(), lopdf::Object::Dictionary(type0));
        } else {
            let mut font = lopdf::Dictionary::new();
            font.set("Type", lopdf::Object::Name(b"Font".to_vec()));
            font.set("Subtype", lopdf::Object::Name(b"Type1".to_vec()));
            font.set(
                "BaseFont",
                lopdf::Object::Name(normalize_base_font_name(&resource_name).into_bytes()),
            );
            fonts.set(resource_name.as_bytes(), lopdf::Object::Dictionary(font));
        }

        let mut dr = lopdf::Dictionary::new();
        dr.set("Font", lopdf::Object::Dictionary(fonts));
        dr
    }

    /// 生成富文本片段（`<span>`）用的 CSS：字体、字号、颜色。
    ///
    /// 有的阅读器（比如 WPS）从 `/RC` 里读 FreeText 的编辑内容，片段没写字号就会把这一段弄丢，
    /// 编辑器里显示字号 0.0、什么都画不出来。所以字号一定要写出来：
    /// 先看 `defaultstyle`，再看默认外观串，都没有时是 12。
    fn build_freetext_rich_text_style(annotation: &FreeTextAnnotation) -> String {
        let mut style = String::new();

        if let Some(ds) = annotation.default_style.as_deref() {
            for segment in ds.split(';') {
                if let Some((property, value)) = segment.split_once(':') {
                    if property.trim().eq_ignore_ascii_case("font") {
                        let value = value.trim();
                        let mut parts = value.split_whitespace();
                        if let Some(family) = parts.next() {
                            style.push_str(&format!("font-family:{};", family));
                        }
                        if let Some(size) = parts.next() {
                            let size = size.trim_end_matches("pt");
                            if size.parse::<f32>().is_ok() {
                                style.push_str(&format!("font-size:{}pt;", size));
                            }
                        }
                    }
                }
            }
        }

        if !style.contains("font-size:") {
            let size = annotation
                .default_appearance
                .as_deref()
                .map(parse_font_size_from_da)
                .unwrap_or(12.0);
            style.push_str(&format!("font-size:{}pt;", size));
        }
        if !style.contains("font-family:") {
            if let Some(name) = annotation
                .default_appearance
                .as_deref()
                .and_then(parse_font_resource_name_from_da)
            {
                style.push_str(&format!("font-family:{};", name));
            }
        }

        let color = parse_color_from_style(annotation.default_style.as_deref())
            .or_else(|| annotation.text_color.clone())
            .and_then(|hex| Color::from_hex(&hex))
            .or_else(|| {
                annotation.default_appearance.as_deref().map(|da| {
                    let (r, g, b) = extract_fill_color_from_da(da);
                    Color { r, g, b }
                })
            });
        if let Some(color) = color {
            style.push_str(&format!(
                "color:#{:02X}{:02X}{:02X};",
                (color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
                (color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
                (color.b.clamp(0.0, 1.0) * 255.0).round() as u8
            ));
        }

        style
    }

    /// FreeText 的 `/RC`（富文本内容）。阅读器自己重新生成外观、或者用户双击进入编辑时会读它。
    ///
    /// 没有 `/RC` 时，Acrobat 等阅读器只用 `/Contents` 加 `/DA` 重画，字体对不上时文字会变成空白
    ///（点一下注释，文字就消失了）。`/RC` 给出一份带样式的 Unicode 文本，Acrobat 自己写 FreeText 时也会带这个字段。
    ///
    /// XFDF 里带了富文本（`contents-richtext`）就原样使用；否则用纯文本正文生成，每行一个 `<p>`。
    /// 没有正文也没有富文本时返回 `None`。
    fn build_freetext_rich_text(annotation: &FreeTextAnnotation) -> Option<String> {
        if let Some(rich) = annotation.base.extra.get("contents-richtext") {
            return Some(rich.clone());
        }
        let contents = annotation.base.contents.as_deref()?.trim();
        if contents.is_empty() {
            return None;
        }

        let escape = |value: &str| {
            value
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };

        let style = Self::build_freetext_rich_text_style(annotation);
        let span_open = if style.is_empty() {
            "<span>".to_string()
        } else {
            format!("<span style=\"{}\">", style)
        };

        let mut body = String::from(
            "<body xfa:APIVersion=\"Acrobat:10.1.3\" xfa:spec=\"2.0.2\" \
             xmlns=\"http://www.w3.org/1999/xhtml\" \
             xmlns:xfa=\"http://www.xfa.org/schema/xfa-data/1.0/\">",
        );
        for line in contents.lines() {
            body.push_str("<p>");
            body.push_str(&span_open);
            body.push_str(&escape(line));
            body.push_str("</span></p>");
        }
        body.push_str("</body>");
        Some(body)
    }

    /// 组装 FreeText 的 PDF 字典，顺序是：公共字段 → 背景色 → `/DS` 与 `/TextColor`（文字色）→
    /// `/RC`（富文本）→ `/DA`、`/DR` 与边框色 → 引出线、内边距 → 外观流。边框字段（`/BS`）由调用方随后写入。
    fn build_freetext_annotation(
        &self,
        document: &mut lopdf::Document,
        annotation: &FreeTextAnnotation,
    ) -> Result<lopdf::Dictionary> {
        let mut dict = Self::build_base_annotation_dict(&Annotation::FreeText(annotation.clone()));
        // FreeText 的 `/C` 是文本框的背景色。公共字段在没写颜色时会补一个黄色，那是给便签用的默认值，
        // 留在这里会把白字注释变成一个空黄的框。所以 XFDF 没写颜色时把 `/C` 去掉。
        if annotation.base.color.is_none() {
            dict.remove(b"C");
        }

        let spec = Self::build_freetext_render_spec(annotation);
        let is_cjk = spec.as_ref().map(|s| s.is_cjk).unwrap_or(false);
        // WebViewer 读 PDF 时把 `/DA` 的 `rg` 当作边框色（见 `border_color_from_da`），文字色另走
        // `/DS` 的 `color:`。以前把文字色写进 `/DA`，所有自由文本的边框都跟着变成了文字色。
        let base_da = Self::freetext_base_da(annotation, is_cjk);
        let (default_style, text_color_key) = Self::build_freetext_ds(annotation, &base_da);
        if let Some(style) = default_style {
            dict.set(
                "DS",
                lopdf::Object::String(style.into_bytes(), lopdf::StringFormat::Literal),
            );
        }
        if let Some(color) = text_color_key {
            dict.set("TextColor", lopdf::Object::Array(color.to_pdf_array()));
        }

        // 多数标注工具写出的注释默认可打印。不带打印位（4）的话，严格按标志位行事的阅读器会跳过它。
        let flags = annotation.base.flags | 4;
        dict.set("F", lopdf::Object::Integer(flags as i64));

        // 源 XFDF 自带富文本时用它（公共字段已经写进了 `/RC`）；没带时才用纯文本正文生成一份。
        if !annotation.base.extra.contains_key("contents-richtext") {
            if let Some(rich) = Self::build_freetext_rich_text(annotation) {
                dict.set("RC", pdf_text_string(&rich));
            }
        }

        let (da, stroke) = Self::freetext_border(annotation, &base_da, spec.as_ref());
        dict.set("DA", pdf_text_string(&da));
        // `/DA` 里的字体名先在注释自己的 `/DR` 里找。不写 `/DR` 的话，
        // 不退回页面资源里找的阅读器（比如 WPS）打开编辑器时字体会不认识、字号是 0。
        dict.set(
            "DR",
            lopdf::Object::Dictionary(Self::build_freetext_dr(&da, is_cjk)),
        );
        dict.set(
            "Q",
            lopdf::Object::Integer(
                spec.as_ref().map(|s| s.align).unwrap_or(annotation.align) as i64
            ),
        );
        if let Some(fringe) = &annotation.fringe {
            dict.set("RD", lopdf::Object::Array(fringe.to_pdf_array()));
        }
        if let Some(callout) = &annotation.callout {
            dict.set(
                "CL",
                lopdf::Object::Array(
                    callout
                        .coordinates()
                        .iter()
                        .map(|v| lopdf::Object::Real(*v as f32))
                        .collect(),
                ),
            );
            if annotation.base.intent.is_none() {
                dict.set("IT", lopdf::Object::Name(b"FreeTextCallout".to_vec()));
            }
        }
        if annotation.callout.is_some() || annotation.head_style != LineEndingStyle::None {
            dict.set(
                "LE",
                lopdf::Object::Name(annotation.head_style.name().as_bytes().to_vec()),
            );
        }
        // 边框只在线宽大于 0、并且有边框色时才画（和 WebViewer 的判断一致）；
        // 其余没有引出线、内边距和透明度的自由文本只画底色（写了颜色时）和文字。
        let border = annotation.width > 0.0 && stroke.is_some();
        let background = Self::freetext_background(annotation);
        let ap_stream = if annotation.callout.is_some()
            || annotation.fringe.is_some()
            || border
            || annotation.base.opacity != 1.0
        {
            // 内边距把矩形占满时画不出文字区域：只影响这一条注释，降级为不写外观并告警，
            // 注释本身的属性照常写入。字体等真正生成外观失败的错误照常上报，不悄悄吞掉。
            if !Self::freetext_has_text_area(annotation) {
                warn!(
                    "第 {} 页的一条 FreeText 未生成外观流: 内边距未留下有效文字区域",
                    annotation.base.page + 1
                );
                None
            } else {
                Self::build_freetext_appearance(
                    document,
                    &mut dict,
                    annotation,
                    spec.as_ref(),
                    stroke,
                    background,
                )?
            }
        } else if let Some(spec) = spec {
            Some(if spec.is_cjk {
                Self::build_cjk_ap_stream(&spec, annotation.base.rect.as_ref())?
            } else {
                Self::build_text_ap_stream(&spec, annotation.base.rect.as_ref())
            })
        } else {
            // 正文为空但写了颜色：仍然是一块有底色的框。
            background.map(|background| {
                Self::build_background_ap_stream(annotation.base.rect.as_ref(), background)
            })
        };
        let Some(ap_stream) = ap_stream else {
            return Ok(dict);
        };
        let ap_stream_id = document.add_object(ap_stream);
        dict.set(
            "AP",
            lopdf::Object::Dictionary({
                let mut ap_dict = lopdf::Dictionary::new();
                ap_dict.set("N", lopdf::Object::Reference(ap_stream_id));
                ap_dict
            }),
        );

        Ok(dict)
    }

    /// 从指定 PDF 中读取注释并转换为 [`XfdfDocument`]。读不了的注释只写日志；
    /// 需要把跳过的条目交给用户时用 [`Self::load_annotations_from_pdf_with_report`]。
    ///
    /// 只读注释：页面内容、表单字段都不转换。整个文件读进内存，原文件不会被修改。
    ///
    /// # 错误
    ///
    /// 文件打不开、PDF 结构读不了（例如页面对象或 `/Annots` 数组有问题）时返回错误。
    /// 单条注释有问题不算错误：那条被跳过，其余照常返回。
    ///
    /// # 示例
    ///
    /// ```no_run
    /// use pdfxml::PdfAnnotationExporter;
    ///
    /// let mut exporter = PdfAnnotationExporter::new();
    /// let doc = exporter.load_annotations_from_pdf(std::path::Path::new("annotated.pdf"))?;
    /// println!("{}", doc.annotations.len());
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn load_annotations_from_pdf(&mut self, input_path: &Path) -> Result<XfdfDocument> {
        self.load_annotations_from_pdf_with_report(input_path)
            .map(|report| report.document)
    }

    /// 读 PDF 注释，同时返回被跳过的注释（页、类型、原因）。
    ///
    /// 和 [`load_annotations_from_pdf`](Self::load_annotations_from_pdf) 读的是同一批数据，
    /// 区别只是把跳过的条目交还给调用方，方便在界面上提示“有几条注释没有导入”。
    /// 表单控件（`Widget`）和不支持的类型（`FileAttachment`、`Redact` 等）都在 `skipped` 里。
    ///
    /// 个别 PDF 把交叉引用表的关键字和第一行数据写在同一行，严格按规范读会失败；
    /// 库会在内存里兼容这种写法，不改动原文件，并写一条日志。
    ///
    /// # 示例
    ///
    /// ```no_run
    /// use pdfxml::PdfAnnotationExporter;
    ///
    /// let mut exporter = PdfAnnotationExporter::new();
    /// let report = exporter.load_annotations_from_pdf_with_report(std::path::Path::new("annotated.pdf"))?;
    /// for skipped in &report.skipped {
    ///     println!("第 {} 页的 {} 没有导入：{}", skipped.page + 1, skipped.subtype, skipped.reason);
    /// }
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn load_annotations_from_pdf_with_report(
        &mut self,
        input_path: &Path,
    ) -> Result<PdfReadReport> {
        let document = reader::load_document(input_path)?;

        let mut xfdf_doc = XfdfDocument {
            xmlns: Some("http://ns.adobe.com/xfdf/".to_string()),
            fields: Vec::new(),
            annotations: Vec::new(),
            metadata: HashMap::new(),
            ..XfdfDocument::default()
        };
        let mut skipped = Vec::new();

        for (page_number, page_id) in document.get_pages() {
            let page_annotations = Self::read_annotations_from_page(
                &document,
                page_id,
                (page_number - 1) as usize,
                &mut skipped,
            )?;
            xfdf_doc.annotations.extend(page_annotations);
        }

        Ok(PdfReadReport {
            document: xfdf_doc,
            skipped,
        })
    }

    // 读一页的 `/Annots`。单条注释读不了只记进 `skipped`，不让整页失败；
    // `/Annots` 数组本身有问题、或者里面引用了取不到的对象时才返回错误。
    fn read_annotations_from_page(
        document: &lopdf::Document,
        page_id: lopdf::ObjectId,
        page_index: usize,
        skipped: &mut Vec<SkippedAnnotation>,
    ) -> Result<Vec<Annotation>> {
        let page_obj = document.get_object(page_id)?;
        let page_dict = page_obj
            .as_dict()
            .map_err(|e| PdfXmlError::PdfProcessing(format!("无效页面对象: {}", e)))?;

        let annots = match page_dict.get(b"Annots") {
            Ok(obj) => Self::resolve_object(document, obj)?
                .as_array()
                .map_err(|e| PdfXmlError::PdfProcessing(format!("Annots 不是数组: {}", e)))?,
            Err(_) => return Ok(Vec::new()),
        };

        let mut annotations = Vec::new();
        for annot_obj in annots {
            let resolved = Self::resolve_object(document, annot_obj)?;
            let annot_dict = resolved
                .as_dict()
                .map_err(|e| PdfXmlError::PdfProcessing(format!("注释对象不是字典: {}", e)))?;

            match Self::annotation_from_pdf_dict(document, annot_dict, page_index) {
                Ok(Some(annotation)) => annotations.push(annotation),
                Ok(None) => {
                    let subtype = annot_dict
                        .get(b"Subtype")
                        .ok()
                        .and_then(|s| s.as_name().ok())
                        .map(|n| String::from_utf8_lossy(n).to_string())
                        .unwrap_or_else(|| "未知".into());
                    let message = format!("不支持的注释类型: {}", subtype);
                    warn!("跳过第 {} 页的一条注释: {}", page_index + 1, message);
                    skipped.push(SkippedAnnotation {
                        page: page_index,
                        subtype,
                        name: Self::dict_string(document, annot_dict, b"NM").unwrap_or(None),
                        reason: message,
                    });
                }
                Err(err) => {
                    let subtype = annot_dict
                        .get(b"Subtype")
                        .ok()
                        .and_then(|s| s.as_name().ok())
                        .map(|n| String::from_utf8_lossy(n).to_string())
                        .unwrap_or_else(|| "未知".into());
                    warn!("跳过第 {} 页的一条注释: {}", page_index + 1, err);
                    skipped.push(SkippedAnnotation {
                        page: page_index,
                        subtype,
                        name: None,
                        reason: err.to_string(),
                    });
                }
            }
        }

        Ok(annotations)
    }

    // 把一条 PDF 注释字典转成 [`Annotation`]，按 `/Subtype` 分派。
    //
    // 返回 `Ok(None)` 表示类型不支持（没有 `/Subtype` 的对象也算），返回错误表示字段有问题，
    // 这条注释读不了。两种情况都会被调用方记进 skipped。
    fn annotation_from_pdf_dict(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        page: usize,
    ) -> Result<Option<Annotation>> {
        let subtype = match dict.get(b"Subtype") {
            Ok(obj) => Self::object_name(Self::resolve_object(document, obj)?)
                .ok_or_else(|| PdfXmlError::PdfProcessing("注释 Subtype 不是名称".to_string()))?,
            Err(_) => return Ok(None),
        };

        let (border_style, dashes) = if matches!(
            subtype.as_str(),
            "FreeText" | "Square" | "Circle" | "Line" | "Polygon" | "PolyLine" | "Ink" | "Link"
        ) {
            Self::read_border_fields(document, dict)?
        } else {
            (None, None)
        };
        let mut base = AnnotationBase {
            name: Self::dict_string(document, dict, b"NM")?,
            page,
            rect: Self::dict_rect(document, dict, b"Rect")?,
            title: Self::dict_string(document, dict, b"T")?,
            subject: Self::dict_string(document, dict, b"Subj")?,
            contents: Self::dict_string(document, dict, b"Contents")?,
            creation_date: Self::dict_string(document, dict, b"CreationDate")?,
            modification_date: Self::dict_string(document, dict, b"M")?,
            color: Self::dict_color(document, dict, b"C")?,
            opacity: Self::dict_number(document, dict, b"CA")?.unwrap_or(1.0) as f32,
            flags: Self::dict_integer(document, dict, b"F")?.unwrap_or(0) as u32,
            intent: Self::dict_name_or_string(document, dict, b"IT")?,
            border_style,
            dashes,
            extra: Self::dict_string(document, dict, b"RC")?
                .map(|rich| HashMap::from([("contents-richtext".into(), rich)]))
                .unwrap_or_default(),
        };
        Self::read_review_fields(document, dict, &mut base.extra)?;

        let annotation = match subtype.as_str() {
            "Text" => Some(Annotation::Text(TextAnnotation {
                base,
                open: Self::dict_bool(document, dict, b"Open")?.unwrap_or(false),
                icon_type: Self::dict_name_or_string(document, dict, b"Name")?
                    .unwrap_or_else(|| "Note".to_string()),
            })),
            "Highlight" => Some(Annotation::Highlight(HighlightAnnotation {
                base,
                coords: Self::dict_number_list(document, dict, b"QuadPoints")?
                    .map(Self::numbers_to_csv),
            })),
            "Underline" => Some(Annotation::Underline(UnderlineAnnotation {
                base,
                coords: Self::dict_number_list(document, dict, b"QuadPoints")?
                    .map(Self::numbers_to_csv),
            })),
            "StrikeOut" => Some(Annotation::StrikeOut(StrikeOutAnnotation {
                base,
                coords: Self::dict_number_list(document, dict, b"QuadPoints")?
                    .map(Self::numbers_to_csv),
            })),
            "Squiggly" => Some(Annotation::Squiggly(SquigglyAnnotation {
                base,
                coords: Self::dict_number_list(document, dict, b"QuadPoints")?
                    .map(Self::numbers_to_csv),
            })),
            "FreeText" => {
                let default_style = Self::dict_string(document, dict, b"DS")?;
                let default_appearance = Self::dict_string(document, dict, b"DA")?;
                // 文字颜色：WebViewer 写的 /TextColor → 默认样式串里的 color → 默认外观串，和 WebViewer 读 PDF 的顺序一致。
                // 不取注释主色 /C：在 FreeText 上它是填充色（背景），不是文字色。三级都取不到时为空，
                // 写 PDF 按黑色、写 XFDF 不带 TextColor。写入那一侧见 `build_freetext_render_spec`。
                let text_color = Self::dict_color(document, dict, b"TextColor")?
                    .or_else(|| parse_color_from_style(default_style.as_deref()))
                    .or_else(|| {
                        default_appearance
                            .as_deref()
                            .and_then(parse_text_color_from_da_hex)
                    });
                let mut base = base;
                base.extra.insert("_width-explicit".into(), "1".into());
                Some(Annotation::FreeText(FreeTextAnnotation {
                    base,
                    default_style,
                    default_appearance,
                    text_color,
                    align: Self::dict_integer(document, dict, b"Q")?.unwrap_or(0) as i32,
                    callout: Self::dict_number_list(document, dict, b"CL")?
                        .map(|values| {
                            CalloutLine::from_coordinates(&values).ok_or_else(|| {
                                PdfXmlError::PdfProcessing("无效 PDF FreeText CL".into())
                            })
                        })
                        .transpose()?,
                    fringe: Self::dict_rect(document, dict, b"RD")?,
                    head_style: Self::dict_name_or_string(document, dict, b"LE")?
                        .map(|name| {
                            LineEndingStyle::from_name(&name).ok_or_else(|| {
                                PdfXmlError::PdfProcessing(format!("无效 PDF FreeText LE: {name}"))
                            })
                        })
                        .transpose()?
                        .unwrap_or_default(),
                    width: Self::annotation_width(document, dict)?.unwrap_or(1.0),
                }))
            }
            "Square" => Some(Annotation::Square(SquareAnnotation {
                base,
                width: Self::annotation_width(document, dict)?.unwrap_or(1.0),
                interior_color: Self::dict_color(document, dict, b"IC")?,
            })),
            "Circle" => Some(Annotation::Circle(CircleAnnotation {
                base,
                width: Self::annotation_width(document, dict)?.unwrap_or(1.0),
                interior_color: Self::dict_color(document, dict, b"IC")?,
            })),
            "Line" => {
                let line = Self::dict_number_list(document, dict, b"L")?;
                let (start, end) = if let Some(values) = line {
                    if values.len() >= 4 {
                        (
                            Some(format!("{},{}", values[0], values[1])),
                            Some(format!("{},{}", values[2], values[3])),
                        )
                    } else {
                        (None, None)
                    }
                } else {
                    (None, None)
                };
                let (head_style, tail_style) = Self::line_ending_styles(document, dict)?;
                Some(Annotation::Line(LineAnnotation {
                    base,
                    start,
                    end,
                    head_style,
                    tail_style,
                    width: Self::annotation_width(document, dict)?.unwrap_or(1.0),
                    interior_color: Self::dict_color(document, dict, b"IC")?,
                }))
            }
            "Polygon" => Some(Annotation::Polygon(Self::polygon_from_pdf(
                document, dict, base, true,
            )?)),
            "PolyLine" => Some(Annotation::Polygon(Self::polygon_from_pdf(
                document, dict, base, false,
            )?)),
            "Ink" => Some(Annotation::Ink(InkAnnotation {
                base,
                ink_list: Self::dict_ink_list(document, dict, b"InkList")?.unwrap_or_default(),
                width: Self::annotation_width(document, dict)?.unwrap_or(1.0),
            })),
            "Stamp" => Some(Annotation::Stamp(StampAnnotation {
                base,
                icon: Self::dict_name_or_string(document, dict, b"Name")?.unwrap_or_default(),
                image_data: Self::stamp_image_data_from_annotation(document, dict)?,
            })),
            "Link" => Some(Annotation::Link(Self::read_link(document, dict, base)?)),
            "Caret" => Some(Annotation::Caret(CaretAnnotation {
                base,
                symbol: match Self::dict_name_or_string(document, dict, b"Sy")?
                    .as_deref()
                    .unwrap_or("None")
                {
                    "None" => CaretSymbol::None,
                    "P" => CaretSymbol::P,
                    other => {
                        return Err(PdfXmlError::PdfProcessing(format!(
                            "无效 Caret symbol: {other}"
                        )))
                    }
                },
                fringe: Self::dict_rect(document, dict, b"RD")?,
            })),
            "Popup" => Some(Annotation::Popup(PopupAnnotation {
                base,
                open: Self::dict_bool(document, dict, b"Open")?.unwrap_or(false),
                parent_name: Self::popup_parent_name(document, dict)?,
            })),
            other => {
                warn!("跳过不支持的注释类型: {}", other);
                None
            }
        };

        Ok(annotation)
    }

    /// 回复关系、状态和旋转。这里只读进 `extra`，XFDF 往返不丢；写回 PDF 的回复关联是后续工作。
    fn read_review_fields(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        extra: &mut HashMap<String, String>,
    ) -> Result<()> {
        if let Some(rotation) = Self::dict_integer(document, dict, b"Rot")?.filter(|r| *r != 0) {
            extra.insert("rotation".into(), rotation.to_string());
        }
        if let Ok(irt) = dict.get(b"IRT") {
            // /IRT 可能是指向父注释的引用，也可能是一份内嵌的父注释副本；两种都取它的 /NM。
            let parent = Self::resolve_object(document, irt)?;
            let name = match parent {
                lopdf::Object::Dictionary(parent) => Self::dict_string(document, parent, b"NM")?,
                other => Self::object_string(other),
            };
            if let Some(name) = name.filter(|n| !n.is_empty()) {
                extra.insert("inreplyto".into(), name);
            }
        }
        if let Some(reply_type) = Self::dict_name_or_string(document, dict, b"RT")? {
            // WebViewer 判断分组用的是小写的 `group`（大小写敏感），PDF 规范里的名字是 `/Group`。
            let reply_type = if reply_type == "Group" {
                "group".to_string()
            } else {
                reply_type
            };
            extra.insert("replyType".into(), reply_type);
        }
        if let Some(state) = Self::dict_string(document, dict, b"State")? {
            extra.insert("state".into(), state);
        }
        if let Some(model) = Self::dict_string(document, dict, b"StateModel")? {
            extra.insert("statemodel".into(), model);
        }
        Ok(())
    }

    fn polygon_from_pdf(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        base: AnnotationBase,
        is_closed: bool,
    ) -> Result<PolygonAnnotation> {
        // PDF 里折线没有单独的端点字段，端点样式和直线一样放在 /LE（起点、终点）。
        let (head_style, tail_style) = if is_closed {
            (String::new(), String::new())
        } else {
            Self::line_ending_styles(document, dict)?
        };
        Ok(PolygonAnnotation {
            base,
            vertices: Self::dict_number_list(document, dict, b"Vertices")?
                .map(Self::numbers_to_vertices),
            is_closed,
            width: Self::annotation_width(document, dict)?.unwrap_or(1.0),
            interior_color: Self::dict_color(document, dict, b"IC")?,
            head_style: LineEndingStyle::from_name(&head_style).unwrap_or_default(),
            tail_style: LineEndingStyle::from_name(&tail_style).unwrap_or_default(),
        })
    }

    // 从图章注释的外观里把图片找出来，转回 XFDF 用的 data URL。
    // 找不到图片、或者图片格式暂时不支持时返回 `Ok(None)` 并告警，图章本身照常读出来。
    fn stamp_image_data_from_annotation(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
    ) -> Result<Option<String>> {
        let ap = match dict.get(b"AP") {
            Ok(obj) => Self::resolve_object(document, obj)?,
            Err(_) => return Ok(None),
        };
        let ap_dict = match ap.as_dict() {
            Ok(dict) => dict,
            Err(_) => {
                warn!("Stamp 注释的 AP 不是字典，跳过 imagedata 导出");
                return Ok(None);
            }
        };
        let normal_ap = match ap_dict.get(b"N") {
            Ok(obj) => obj,
            Err(_) => return Ok(None),
        };
        Self::stamp_image_data_from_ap_stream(document, normal_ap)
    }

    // 在外观流（Form XObject）的资源里找图片。优先用名为 `Im0` 的那个（写 PDF 时用的就是这个名字）；
    // 否则要恰好只有一张图片才用它，有多张时不替调用方挑。
    fn stamp_image_data_from_ap_stream(
        document: &lopdf::Document,
        ap_obj: &lopdf::Object,
    ) -> Result<Option<String>> {
        let ap_stream = match Self::resolve_object(document, ap_obj)? {
            lopdf::Object::Stream(stream) => stream,
            _ => {
                warn!("Stamp 注释的 AP/N 不是流对象，跳过 imagedata 导出");
                return Ok(None);
            }
        };
        let subtype = ap_stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(Self::object_name);
        if subtype.as_deref() != Some("Form") {
            warn!("Stamp 注释的 AP/N 不是 Form XObject，跳过 imagedata 导出");
            return Ok(None);
        }

        let resources = match ap_stream.dict.get(b"Resources") {
            Ok(obj) => Self::resolve_object(document, obj)?,
            Err(_) => return Ok(None),
        };
        let resources_dict = match resources.as_dict() {
            Ok(dict) => dict,
            Err(_) => {
                warn!("Stamp 注释的 AP Resources 不是字典，跳过 imagedata 导出");
                return Ok(None);
            }
        };
        let xobjects = match resources_dict.get(b"XObject") {
            Ok(obj) => Self::resolve_object(document, obj)?,
            Err(_) => return Ok(None),
        };
        let xobjects_dict = match xobjects.as_dict() {
            Ok(dict) => dict,
            Err(_) => {
                warn!("Stamp 注释的 AP XObject 不是字典，跳过 imagedata 导出");
                return Ok(None);
            }
        };

        if let Ok(image_obj) = xobjects_dict.get(b"Im0") {
            return Self::image_data_url_from_xobject(document, image_obj);
        }

        let mut image_candidates = Vec::new();
        for (_, obj) in xobjects_dict.iter() {
            let resolved = Self::resolve_object(document, obj)?;
            if let lopdf::Object::Stream(stream) = resolved {
                let subtype = stream.dict.get(b"Subtype").ok().and_then(Self::object_name);
                if subtype.as_deref() == Some("Image") {
                    image_candidates.push(obj);
                }
            }
        }

        if image_candidates.len() == 1 {
            return Self::image_data_url_from_xobject(document, image_candidates[0]);
        }

        if !image_candidates.is_empty() {
            warn!("Stamp 注释的 AP 含多个图片 XObject，暂不支持自动选择");
        }
        Ok(None)
    }

    // 把图像 XObject 重新编码成 PNG，写成 data URL。只支持 8 位 RGB 的图片，透明通道只认 8 位灰度的 `/SMask`；
    // 其他格式（灰度、CMYK、16 位、带索引色……）直接跳过。
    fn image_data_url_from_xobject(
        document: &lopdf::Document,
        image_obj: &lopdf::Object,
    ) -> Result<Option<String>> {
        let image_stream = match Self::resolve_object(document, image_obj)? {
            lopdf::Object::Stream(stream) => stream,
            _ => return Ok(None),
        };
        let subtype = image_stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(Self::object_name);
        if subtype.as_deref() != Some("Image") {
            return Ok(None);
        }

        let width = match Self::dict_integer(document, &image_stream.dict, b"Width")? {
            Some(v) if v > 0 => v as u32,
            _ => {
                warn!("Stamp 图片缺少有效 Width，跳过 imagedata 导出");
                return Ok(None);
            }
        };
        let height = match Self::dict_integer(document, &image_stream.dict, b"Height")? {
            Some(v) if v > 0 => v as u32,
            _ => {
                warn!("Stamp 图片缺少有效 Height，跳过 imagedata 导出");
                return Ok(None);
            }
        };
        let bits_per_component =
            Self::dict_integer(document, &image_stream.dict, b"BitsPerComponent")?.unwrap_or(8);
        if bits_per_component != 8 {
            warn!(
                "Stamp 图片 BitsPerComponent={} 暂不支持",
                bits_per_component
            );
            return Ok(None);
        }
        let color_space = match image_stream.dict.get(b"ColorSpace") {
            Ok(obj) => Self::resolve_object(document, obj)
                .ok()
                .and_then(Self::object_name),
            Err(_) => None,
        };
        if color_space.as_deref() != Some("DeviceRGB") {
            warn!("Stamp 图片 ColorSpace={:?} 暂不支持", color_space);
            return Ok(None);
        }

        let rgb_bytes = if image_stream.dict.get(b"Filter").is_ok() {
            match image_stream.decompressed_content() {
                Ok(bytes) => bytes,
                Err(err) => {
                    warn!("解压 Stamp 图片流失败: {}", err);
                    return Ok(None);
                }
            }
        } else {
            image_stream.content.clone()
        };
        let expected_rgb_len = (width as usize) * (height as usize) * 3;
        if rgb_bytes.len() != expected_rgb_len {
            warn!(
                "Stamp 图片 RGB 数据长度不匹配: got {}, expected {}",
                rgb_bytes.len(),
                expected_rgb_len
            );
            return Ok(None);
        }

        let alpha_bytes = match image_stream.dict.get(b"SMask") {
            Ok(mask_obj) => match Self::decode_smask_alpha(document, mask_obj, width, height)? {
                Some(bytes) => bytes,
                None => return Ok(None),
            },
            Err(_) => vec![255; (width as usize) * (height as usize)],
        };

        let mut rgba_bytes = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for (rgb, alpha) in rgb_bytes
            .as_chunks::<3>()
            .0
            .iter()
            .zip(alpha_bytes.iter().copied())
        {
            rgba_bytes.extend_from_slice(rgb);
            rgba_bytes.push(alpha);
        }

        let Some(rgba_image) = RgbaImage::from_raw(width, height, rgba_bytes) else {
            warn!("重建 Stamp RGBA 图片失败");
            return Ok(None);
        };

        let dynamic = DynamicImage::ImageRgba8(rgba_image);
        let mut output = Cursor::new(Vec::new());
        if let Err(err) = dynamic.write_to(&mut output, ImageFormat::Png) {
            warn!("编码 Stamp PNG 失败: {}", err);
            return Ok(None);
        }
        let encoded = base64::engine::general_purpose::STANDARD.encode(output.into_inner());
        Ok(Some(format!("data:image/png;base64,{}", encoded)))
    }

    // 读出 `/SMask` 透明通道每个像素的 alpha 值。只认和图片同尺寸的 8 位灰度图，对不上时返回 `None`。
    fn decode_smask_alpha(
        document: &lopdf::Document,
        smask_obj: &lopdf::Object,
        expected_width: u32,
        expected_height: u32,
    ) -> Result<Option<Vec<u8>>> {
        let smask_stream = match Self::resolve_object(document, smask_obj)? {
            lopdf::Object::Stream(stream) => stream,
            _ => {
                warn!("Stamp 图片 SMask 不是流对象");
                return Ok(None);
            }
        };
        let subtype = smask_stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(Self::object_name);
        if subtype.as_deref() != Some("Image") {
            warn!("Stamp 图片 SMask 不是 Image XObject");
            return Ok(None);
        }

        let width =
            Self::dict_integer(document, &smask_stream.dict, b"Width")?.unwrap_or_default() as u32;
        let height =
            Self::dict_integer(document, &smask_stream.dict, b"Height")?.unwrap_or_default() as u32;
        if width != expected_width || height != expected_height {
            warn!(
                "Stamp 图片 SMask 尺寸不匹配: {}x{} vs {}x{}",
                width, height, expected_width, expected_height
            );
            return Ok(None);
        }
        let bits_per_component =
            Self::dict_integer(document, &smask_stream.dict, b"BitsPerComponent")?.unwrap_or(8);
        if bits_per_component != 8 {
            warn!(
                "Stamp 图片 SMask BitsPerComponent={} 暂不支持",
                bits_per_component
            );
            return Ok(None);
        }
        let color_space = match smask_stream.dict.get(b"ColorSpace") {
            Ok(obj) => Self::resolve_object(document, obj)
                .ok()
                .and_then(Self::object_name),
            Err(_) => None,
        };
        if color_space.as_deref() != Some("DeviceGray") {
            warn!("Stamp 图片 SMask ColorSpace={:?} 暂不支持", color_space);
            return Ok(None);
        }

        let alpha = if smask_stream.dict.get(b"Filter").is_ok() {
            match smask_stream.decompressed_content() {
                Ok(bytes) => bytes,
                Err(err) => {
                    warn!("解压 Stamp SMask 流失败: {}", err);
                    return Ok(None);
                }
            }
        } else {
            smask_stream.content.clone()
        };
        let expected_len = (expected_width as usize) * (expected_height as usize);
        if alpha.len() != expected_len {
            warn!(
                "Stamp 图片 SMask 数据长度不匹配: got {}, expected {}",
                alpha.len(),
                expected_len
            );
            return Ok(None);
        }
        Ok(Some(alpha))
    }

    // ---- 读 PDF 字典的小工具。值常常是间接引用，所以每个都先顺着引用取到真正的对象。 ----

    // 取到引用指向的对象；本来就不是引用就原样返回。
    fn resolve_object<'a>(
        document: &'a lopdf::Document,
        object: &'a lopdf::Object,
    ) -> Result<&'a lopdf::Object> {
        match object {
            lopdf::Object::Reference(id) => document
                .get_object(*id)
                .map_err(|e| PdfXmlError::PdfProcessing(format!("读取引用对象失败: {}", e))),
            other => Ok(other),
        }
    }

    // 对象是 PDF 名称（`/Highlight` 这种）时取出名字，去掉开头的斜杠。
    fn object_name(object: &lopdf::Object) -> Option<String> {
        match object {
            lopdf::Object::Name(name) => Some(String::from_utf8_lossy(name).to_string()),
            _ => None,
        }
    }

    // 对象是字符串时解码成文本：带 BOM 的按 UTF-16BE，否则按 decode_pdf_text_bytes 的规则。名称也算字符串。
    fn object_string(object: &lopdf::Object) -> Option<String> {
        match object {
            lopdf::Object::String(bytes, _) => {
                if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF && bytes.len() % 2 == 0
                {
                    let utf16: Vec<u16> = bytes[2..]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| u16::from_be_bytes(*pair))
                        .collect();
                    String::from_utf16(&utf16).ok()
                } else {
                    Some(decode_pdf_text_bytes(bytes))
                }
            }
            lopdf::Object::Name(name) => Some(String::from_utf8_lossy(name).to_string()),
            _ => None,
        }
    }

    // 对象是整数或实数时取出数值。
    fn object_number(object: &lopdf::Object) -> Option<f64> {
        match object {
            lopdf::Object::Integer(v) => Some(*v as f64),
            lopdf::Object::Real(v) => Some(*v as f64),
            _ => None,
        }
    }

    // 读一个文本字段。字段不存在时返回 `Ok(None)`；类型不对时同样是 `None`，不报错。
    fn dict_string(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<String>> {
        match dict.get(key) {
            Ok(obj) => Ok(Self::object_string(Self::resolve_object(document, obj)?)),
            Err(_) => Ok(None),
        }
    }

    // 读一个“名称或字符串”的字段：先按名称读，不是名称再按字符串读。
    fn dict_name_or_string(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<String>> {
        match dict.get(key) {
            Ok(obj) => {
                let resolved = Self::resolve_object(document, obj)?;
                Ok(Self::object_name(resolved).or_else(|| Self::object_string(resolved)))
            }
            Err(_) => Ok(None),
        }
    }

    // 读一个整数字段（实数会被截断成整数）。
    fn dict_integer(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<i64>> {
        match dict.get(key) {
            Ok(obj) => {
                Ok(Self::object_number(Self::resolve_object(document, obj)?).map(|v| v as i64))
            }
            Err(_) => Ok(None),
        }
    }

    // 读一个数字字段。
    fn dict_number(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<f64>> {
        match dict.get(key) {
            Ok(obj) => Ok(Self::object_number(Self::resolve_object(document, obj)?)),
            Err(_) => Ok(None),
        }
    }

    // 读一个布尔值字段。
    fn dict_bool(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<bool>> {
        match dict.get(key) {
            Ok(obj) => match Self::resolve_object(document, obj)? {
                lopdf::Object::Boolean(v) => Ok(Some(*v)),
                _ => Ok(None),
            },
            Err(_) => Ok(None),
        }
    }

    // 读一个数字数组字段。字段不存在时是 `None`；不是数组、或者里面有非数字和非有限数时返回错误，
    // 这条注释会被跳过。
    fn dict_number_list(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<Vec<f64>>> {
        match dict.get(key) {
            Ok(obj) => {
                let arr = Self::resolve_object(document, obj)?
                    .as_array()
                    .map_err(|e| {
                        PdfXmlError::PdfProcessing(format!(
                            "字段 {:?} 不是数组: {}",
                            String::from_utf8_lossy(key),
                            e
                        ))
                    })?;
                let values = arr
                    .iter()
                    .map(|value| {
                        Self::object_number(Self::resolve_object(document, value)?)
                            .filter(|n| n.is_finite())
                            .ok_or_else(|| {
                                PdfXmlError::PdfProcessing(format!(
                                    "字段 {:?} 包含非数字/非有限数",
                                    String::from_utf8_lossy(key)
                                ))
                            })
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(Some(values))
            }
            Err(_) => Ok(None),
        }
    }

    // 读 `[左 下 右 上]` 形式的矩形。不足 4 个数时当作没有。
    fn dict_rect(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<Rect>> {
        let Some(values) = Self::dict_number_list(document, dict, key)? else {
            return Ok(None);
        };
        if values.len() < 4 {
            return Ok(None);
        }
        Ok(Some(Rect {
            left: values[0],
            bottom: values[1],
            right: values[2],
            top: values[3],
        }))
    }

    // 读 `[r g b]` 形式的颜色，写成 `#RRGGBB`。不足 3 个数时当作没有，所以灰度写法（1 个分量）读不出来；
    // 只取前三个分量，所以 CMYK 写法（4 个分量）读出来的颜色是不对的。
    fn dict_color(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<String>> {
        let Some(values) = Self::dict_number_list(document, dict, key)? else {
            return Ok(None);
        };
        if values.len() < 3 {
            return Ok(None);
        }
        Ok(Some(format!(
            "#{:02X}{:02X}{:02X}",
            (values[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (values[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (values[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        )))
    }

    // 读墨迹注释的 `/InkList`：外层数组的每一项是一笔，写成 XFDF 里的 `x,y;x,y`。
    fn dict_ink_list(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<Vec<String>>> {
        match dict.get(key) {
            Ok(obj) => {
                let outer = Self::resolve_object(document, obj)?
                    .as_array()
                    .map_err(|e| PdfXmlError::PdfProcessing(format!("InkList 不是数组: {}", e)))?;
                let mut gestures = Vec::new();
                for gesture in outer {
                    let points = Self::resolve_object(document, gesture)?
                        .as_array()
                        .map_err(|e| {
                            PdfXmlError::PdfProcessing(format!("InkList 子项不是数组: {}", e))
                        })?;
                    let values = points
                        .iter()
                        .filter_map(Self::object_number)
                        .collect::<Vec<_>>();
                    gestures.push(Self::numbers_to_pairs(&values, ";"));
                }
                Ok(Some(gestures))
            }
            Err(_) => Ok(None),
        }
    }

    // 读线宽：先看 `/BS` 字典里的 `/W`，没有时退回旧的 `/Border` 数组的第 3 个数。
    // 两处都没有时返回 `None`，默认值由调用方按注释类型决定。
    fn annotation_width(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
    ) -> Result<Option<f32>> {
        if let Ok(bs) = dict.get(b"BS") {
            let bs_dict = Self::resolve_object(document, bs)?
                .as_dict()
                .map_err(|e| PdfXmlError::PdfProcessing(format!("BS 不是字典: {}", e)))?;
            if let Some(width) = Self::dict_number(document, bs_dict, b"W")? {
                return Ok(Some(width as f32));
            }
        }

        if let Ok(border) = dict.get(b"Border") {
            let values = Self::resolve_object(document, border)?
                .as_array()
                .map_err(|e| PdfXmlError::PdfProcessing(format!("Border 不是数组: {}", e)))?;
            if values.len() >= 3 {
                if let Some(width) = Self::object_number(&values[2]) {
                    return Ok(Some(width as f32));
                }
            }
        }

        Ok(None)
    }

    // 读 `/LE` 数组：第一个是起点（XFDF 的 `head`）的端点样式，第二个是终点（`tail`）的。没写就是两个空串。
    fn line_ending_styles(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
    ) -> Result<(String, String)> {
        match dict.get(b"LE") {
            Ok(obj) => {
                let values = Self::resolve_object(document, obj)?
                    .as_array()
                    .map_err(|e| PdfXmlError::PdfProcessing(format!("LE 不是数组: {}", e)))?;
                let head = values
                    .first()
                    .and_then(Self::object_name)
                    .unwrap_or_default();
                let tail = values
                    .get(1)
                    .and_then(Self::object_name)
                    .unwrap_or_default();
                Ok((head, tail))
            }
            Err(_) => Ok((String::new(), String::new())),
        }
    }

    // 弹窗的父注释名字：顺着 `/Parent` 找到父注释，取它的 `/NM`。
    fn popup_parent_name(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
    ) -> Result<Option<String>> {
        let parent = match dict.get(b"Parent") {
            Ok(obj) => Self::resolve_object(document, obj)?,
            Err(_) => return Ok(None),
        };
        let parent_dict = parent
            .as_dict()
            .map_err(|e| PdfXmlError::PdfProcessing(format!("Popup Parent 不是字典: {}", e)))?;
        Self::dict_string(document, parent_dict, b"NM")
    }

    // 把数字数组写成逗号分隔的字符串（`coords` 用的形式）。
    fn numbers_to_csv(values: Vec<f64>) -> String {
        values
            .into_iter()
            .map(crate::xfdf::format_number)
            .collect::<Vec<_>>()
            .join(",")
    }

    // 把数字数组写成 XFDF 顶点的规范形式：`x,y x,y`，用空格分隔。
    fn numbers_to_vertices(values: Vec<f64>) -> String {
        Self::numbers_to_pairs(&values, " ")
    }

    // 把数字两个一组写成 `x,y`，组之间用 `pair_separator` 分开。落单的最后一个数不写。
    fn numbers_to_pairs(values: &[f64], pair_separator: &str) -> String {
        values
            .chunks(2)
            .filter(|chunk| chunk.len() == 2)
            .map(|chunk| {
                format!(
                    "{},{}",
                    crate::xfdf::format_number(chunk[0]),
                    crate::xfdf::format_number(chunk[1])
                )
            })
            .collect::<Vec<_>>()
            .join(pair_separator)
    }

    /// 把 XFDF 注释导出到一个新的 PDF 文件。
    ///
    /// 不需要原来的 PDF：按 [`XfdfDocument::total_pages`] 新建同样多的空白页，页面大小是 A4
    /// （或 [`with_page_size`](Self::with_page_size) 设的值），每页左上角带一行 `Annotations - Page N`，
    /// 注释写成 PDF 注释对象。`output_path` 已有文件时会被覆盖。
    ///
    /// 转换成 PDF 时做不到的事（表单字段、未实现的注释类型等）不会写进去，
    /// 可以先用 [`XfdfDocument::pdf_conversion_warnings`] 查出来。
    ///
    /// # 错误
    ///
    /// 数据上的问题都在写文件之前检查出来，这类错误不会产生输出文件。常见的几种：
    ///
    /// - 页内链接指向的页在结果里不存在。新 PDF 的页数只按注释所在的页算，
    ///   所以“只有第 1 页有注释、链接指向第 3 页”的 XFDF 会失败。
    /// - 自由文本里有中文，但系统里找不到中文字体。默认在 Windows、macOS、Linux 的常见位置找，
    ///   也可以用环境变量 `PDFXML_CJK_FONT` 指定字体文件。
    ///
    /// 写文件这一步本身出错（磁盘满、没有权限等）同样返回错误，但这时目标文件可能已经不完整。
    ///
    /// # 示例
    ///
    /// ```no_run
    /// use pdfxml::{PdfAnnotationExporter, XfdfDocument};
    ///
    /// let doc = XfdfDocument::parse(r#"<?xml version="1.0" encoding="UTF-8" ?>
    /// <xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
    ///   <annots>
    ///     <text page="0" rect="100,700,250,730">Hello</text>
    ///   </annots>
    /// </xfdf>"#)?;
    ///
    /// let mut exporter = PdfAnnotationExporter::new();
    /// exporter.export_to_new_pdf(&doc, std::path::Path::new("output.pdf"))?;
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn export_to_new_pdf(&mut self, xfdf_doc: &XfdfDocument, output_path: &Path) -> Result<()> {
        self.pending_link_destinations.clear();
        info!("创建新 PDF，共 {} 页", xfdf_doc.total_pages());

        let mut document = lopdf::Document::with_version("1.5");
        let font_name = "BFont";

        let mut font_dict = lopdf::Dictionary::new();
        font_dict.set("Type", lopdf::Object::Name(b"Font".to_vec()));
        font_dict.set("Subtype", lopdf::Object::Name(b"Type1".to_vec()));
        font_dict.set("BaseFont", lopdf::Object::Name(b"Helvetica".to_vec()));
        let font_id_ref = document.add_object(font_dict);

        let total_pages = xfdf_doc.total_pages();
        let mut page_ids = Vec::new();

        for page_num in 0..total_pages {
            info!("处理第 {} 页", page_num + 1);
            let page_annotations = xfdf_doc.get_annotations_for_page(page_num);
            let page_id = self.create_page(
                &mut document,
                font_name,
                font_id_ref,
                &page_annotations,
                page_num,
            )?;
            page_ids.push(page_id);
        }

        self.setup_document_structure(&mut document, &page_ids)?;

        self.resolve_pending_link_destinations(&mut document)?;
        document
            .save(output_path)
            .map_err(|e| PdfXmlError::PdfProcessing(format!("保存PDF失败: {}", e)))?;

        Ok(())
    }

    // PDF 不是简单地把页面放进一个列表里。
    // 它会用一棵“页面树”来管理所有页面。
    // 如果要往现有 PDF 里补新页，就得先找到这棵树的根。
    fn pages_root_id(document: &lopdf::Document) -> Result<lopdf::ObjectId> {
        let root_id = match document.trailer.get(b"Root") {
            Ok(lopdf::Object::Reference(id)) => *id,
            Ok(_) => {
                return Err(PdfXmlError::PdfProcessing(
                    "PDF Catalog Root 不是间接对象".to_string(),
                ));
            }
            Err(e) => {
                return Err(PdfXmlError::PdfProcessing(format!(
                    "无法读取 PDF Catalog Root: {}",
                    e
                )));
            }
        };

        let catalog = document
            .get_object(root_id)?
            .as_dict()
            .map_err(|e| PdfXmlError::PdfProcessing(format!("PDF Catalog 不是字典: {}", e)))?;

        match catalog.get(b"Pages") {
            Ok(lopdf::Object::Reference(id)) => Ok(*id),
            Ok(_) => Err(PdfXmlError::PdfProcessing(
                "PDF Pages 根节点不是间接对象".to_string(),
            )),
            Err(e) => Err(PdfXmlError::PdfProcessing(format!(
                "无法读取 PDF Pages 根节点: {}",
                e
            ))),
        }
    }

    // 现有 PDF 补页时，需要把新页挂回原文档的 Pages 树。
    // 补新页时，除了创建页面对象，还要把它登记进 Pages 树。
    // 这里负责做三件事：
    // 1. 让新页的 Parent 指向 Pages 根
    // 2. 把新页加进 Kids 列表
    // 3. 把总页数 Count 加 1
    fn attach_page_to_pages_root(
        document: &mut lopdf::Document,
        pages_root_id: lopdf::ObjectId,
        page_id: lopdf::ObjectId,
    ) -> Result<()> {
        if let Some(lopdf::Object::Dictionary(dict)) = document.objects.get_mut(&page_id) {
            dict.set("Parent", lopdf::Object::Reference(pages_root_id));
        } else {
            return Err(PdfXmlError::PdfProcessing(
                "新增页面对象不是字典".to_string(),
            ));
        }

        if let Some(lopdf::Object::Dictionary(dict)) = document.objects.get_mut(&pages_root_id) {
            let mut kids = match dict.get(b"Kids") {
                Ok(obj) => obj
                    .as_array()
                    .map_err(|e| PdfXmlError::PdfProcessing(format!("Pages/Kids 不是数组: {}", e)))?
                    .clone(),
                Err(_) => Vec::new(),
            };
            kids.push(lopdf::Object::Reference(page_id));

            let count = dict
                .get(b"Count")
                .ok()
                .and_then(Self::object_number)
                .unwrap_or(0.0) as i64;

            dict.set("Kids", lopdf::Object::Array(kids));
            dict.set("Count", lopdf::Object::Integer(count + 1));
            Ok(())
        } else {
            Err(PdfXmlError::PdfProcessing(
                "PDF Pages 根节点不是字典".to_string(),
            ))
        }
    }
    /// 把 XFDF 注释合并到一个已有 PDF 中。
    ///
    /// 保留原 PDF 的全部内容和已有注释，只把 XFDF 里的注释加进去，结果写到 `output_path`。
    /// `input_path` 只读不写，所以输出应当是另一个文件：写成同一路径时，保存中途出错会把原文件弄坏。
    ///
    /// - 原 PDF 已有的页：XFDF 里这一页的注释追加在页面原有注释的后面。
    /// - XFDF 的页码超出原 PDF 页数：在文档末尾补建空白页来放这些注释，页面大小是 A4
    ///   （或 [`with_page_size`](Self::with_page_size) 设的值），不会悄悄丢掉注释。
    ///
    /// # 错误
    ///
    /// 和 [`export_to_new_pdf`](Self::export_to_new_pdf) 一样，数据上的问题都在写文件之前检查出来。
    /// 另外两种情况：原 PDF 打不开或结构读不了；页内链接指向的页在结果里不存在。
    ///
    /// # 示例
    ///
    /// ```no_run
    /// use pdfxml::{PdfAnnotationExporter, XfdfDocument};
    ///
    /// let doc = XfdfDocument::parse(r#"<?xml version="1.0" encoding="UTF-8" ?>
    /// <xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
    ///   <annots>
    ///     <text page="0" rect="100,700,250,730">Hello</text>
    ///   </annots>
    /// </xfdf>"#)?;
    ///
    /// let mut exporter = PdfAnnotationExporter::new();
    /// exporter.export_to_existing_pdf(
    ///     &doc,
    ///     std::path::Path::new("input.pdf"),
    ///     std::path::Path::new("annotated.pdf"),
    /// )?;
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn export_to_existing_pdf(
        &mut self,
        xfdf_doc: &XfdfDocument,
        input_path: &Path,
        output_path: &Path,
    ) -> Result<()> {
        // 先打开原 PDF，再决定每一页该追加什么；不像 `export_to_new_pdf` 那样从零建整份文档。
        self.pending_link_destinations.clear();
        info!("打开现有 PDF 并合并注释");

        let mut document = reader::load_document(input_path)?;

        let pages = document.get_pages();
        let existing_page_count = pages.len();
        let pages_root_id = Self::pages_root_id(&document)?;
        info!("原始 PDF 共 {} 页", existing_page_count);

        let mut font_dict = lopdf::Dictionary::new();
        font_dict.set("Type", lopdf::Object::Name(b"Font".to_vec()));
        font_dict.set("Subtype", lopdf::Object::Name(b"Type1".to_vec()));
        font_dict.set("BaseFont", lopdf::Object::Name(b"Helvetica".to_vec()));
        let font_id_ref = document.add_object(font_dict);

        // 先处理原 PDF 里已经存在的那些页：只追加注释，不新建页面。
        for page_num in 0..existing_page_count {
            let page_annotations = xfdf_doc.get_annotations_for_page(page_num);
            if page_annotations.is_empty() {
                continue;
            }

            let page_id = pages[&((page_num + 1) as u32)];
            self.add_annotations_to_page(&mut document, page_id, &page_annotations, font_id_ref)?;
            debug!(
                "向第 {} 页添加了 {} 条注释",
                page_num + 1,
                page_annotations.len()
            );
        }

        // 再处理 XFDF 里超出原 PDF 页数的注释：补出新页，否则这些注释会凭空消失。
        for page_num in existing_page_count..xfdf_doc.total_pages() {
            let page_annotations = xfdf_doc.get_annotations_for_page(page_num);
            let page_id = self.create_page(
                &mut document,
                "F1",
                font_id_ref,
                &page_annotations,
                page_num,
            )?;
            Self::attach_page_to_pages_root(&mut document, pages_root_id, page_id)?;
            debug!("为注释新增了第 {} 页", page_num + 1);
        }

        self.resolve_pending_link_destinations(&mut document)?;
        document
            .save(output_path)
            .map_err(|e| PdfXmlError::PdfProcessing(format!("保存PDF失败: {}", e)))?;

        Ok(())
    }
    // 这个函数负责“真正新建一页”。
    // 它会同时准备：
    // 1. 页面本身
    // 2. 页面里要挂的注释
    // 3. 让这页至少有一段能被阅读器识别的内容流
    fn create_page(
        &mut self,
        document: &mut lopdf::Document,
        _font_name: &str,
        font_id: lopdf::ObjectId,
        annotations: &[&Annotation],
        page_number: usize,
    ) -> Result<lopdf::ObjectId> {
        // 空白页也放一段最简单的内容流，保证页面在各个阅读器里都能被识别。
        let content_stream = format!(
            "BT\n/F1 12 Tf\n50 {} Td\n(Annotations - Page {}) Tj\nET\n",
            self.page_size.1 as i32 - 50,
            page_number + 1
        );

        let content_id = document.add_object(lopdf::Stream::new(
            lopdf::Dictionary::new(),
            content_stream.as_bytes().to_vec(),
        ));

        let annot_ids = self.create_annotation_objects(document, annotations)?;
        let annots_array = lopdf::Object::Array(
            annot_ids
                .iter()
                .map(|id| lopdf::Object::Reference(*id))
                .collect::<Vec<_>>(),
        );

        let mut page_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"Page".to_vec())),
            ("Parent", lopdf::Object::Null),
            (
                "MediaBox",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(0.0),
                    lopdf::Object::Real(self.page_size.0 as f32),
                    lopdf::Object::Real(self.page_size.1 as f32),
                ]),
            ),
            ("Contents", lopdf::Object::Reference(content_id)),
            (
                "Resources",
                lopdf::Object::Dictionary({
                    let mut r = lopdf::Dictionary::new();
                    r.set(
                        "Font",
                        lopdf::Dictionary::from_iter(vec![(
                            "F1",
                            lopdf::Object::Reference(font_id),
                        )]),
                    );
                    r
                }),
            ),
        ]);

        if !annot_ids.is_empty() {
            page_dict.set("Annots", annots_array);
        }

        let page_id = document.add_object(page_dict);
        // 新建页面时顺手回填 P，保持注释和页面的双向关联完整。
        // 前面创建注释时，还不知道最终页面对象的编号。
        // 现在 page_id 已经有了，就回过头把每条注释的 `P` 字段补上，
        // 告诉 PDF：“这条注释属于这一页”。
        for annot_id in &annot_ids {
            if let Some(lopdf::Object::Dictionary(dict)) = document.objects.get_mut(annot_id) {
                dict.set("P", lopdf::Object::Reference(page_id));
            }
        }

        Ok(page_id)
    }
    // 这一层负责把“内存里的注释结构体”变成“PDF 里的对象”。
    // 先全部创建出来，再补 Popup 这种需要互相引用的关系。
    fn create_annotation_objects(
        &mut self,
        document: &mut lopdf::Document,
        annotations: &[&Annotation],
    ) -> Result<Vec<lopdf::ObjectId>> {
        let mut ids = Vec::new();
        // 先记住“注释名字 -> 注释对象编号”。
        // 这样后面处理 Popup 时，才能按名字找到它真正对应的父注释对象。
        let mut named_annotations = HashMap::new();
        let mut popup_links = Vec::new();

        for annotation in annotations {
            let annot_dict = self.build_annotation(document, annotation)?;
            let annot_id = document.add_object(annot_dict);
            // 页内链接的目标先记下来，等页面树建完再把页引用填进 Dest（见 resolve_pending_link_destinations）。
            if let Annotation::Link(LinkAnnotation {
                target: Some(LinkTarget::Page { page, .. }),
                ..
            }) = annotation
            {
                self.pending_link_destinations.push((annot_id, *page));
            }

            if let Some(name) = annotation.base().name.as_ref() {
                match named_annotations.entry(name.clone()) {
                    Entry::Vacant(entry) => {
                        entry.insert(annot_id);
                    }
                    Entry::Occupied(_) => {
                        warn!("同一页上出现重复注释名称 {:?}，Popup 关联可能不稳定", name);
                    }
                }
            }

            if let Annotation::Popup(popup) = annotation {
                if let Some(parent_name) = popup.parent_name.as_ref() {
                    popup_links.push((annot_id, parent_name.clone()));
                }
            }

            ids.push(annot_id);
        }

        // Popup 需要靠名字回连到父注释，读回 XFDF 时才能恢复 parent。
        // Popup 不是只保存一个父名字就够了，
        // 在 PDF 里它真正需要的是“指向父注释对象”的引用。
        // 所以这里第二轮再把这些对象引用补上。
        for (popup_id, parent_name) in popup_links {
            if let Some(parent_id) = named_annotations.get(&parent_name).copied() {
                if let Some(lopdf::Object::Dictionary(dict)) = document.objects.get_mut(&popup_id) {
                    dict.set("Parent", lopdf::Object::Reference(parent_id));
                }
                if let Some(lopdf::Object::Dictionary(dict)) = document.objects.get_mut(&parent_id)
                {
                    dict.set("Popup", lopdf::Object::Reference(popup_id));
                }
            } else {
                warn!("未找到 Popup 父注释 {:?}，跳过 Parent 关联", parent_name);
            }
        }

        Ok(ids)
    }

    fn build_annotation(
        &self,
        document: &mut lopdf::Document,
        annotation: &Annotation,
    ) -> Result<lopdf::Dictionary> {
        // 这里是“把一种注释翻译成 PDF 字典”的总入口。
        // 前面解析器已经告诉我们：这是一条 text / square / line / polygon ...
        // 现在要决定：PDF 里该写哪些字段，是否要补 AP，要不要带边框、坐标、文字等。
        let base = annotation.base();
        if !base.opacity.is_finite()
            || !(0.0..=1.0).contains(&base.opacity)
            || base.rect.as_ref().is_some_and(|r| {
                [r.left, r.bottom, r.right, r.top]
                    .iter()
                    .any(|v| !v.is_finite() || !(*v as f32).is_finite())
            })
        {
            return Err(PdfXmlError::PdfProcessing(
                "注释坐标/透明度必须是有效有限数".into(),
            ));
        }
        let mut dict = Self::build_base_annotation_dict(annotation);

        Self::validate_advanced_fields(annotation)?;
        match annotation {
            Annotation::Text(t) => {
                if t.open {
                    dict.set("Open", lopdf::Object::Boolean(true));
                }
                dict.set(
                    "Name",
                    lopdf::Object::Name(t.icon_type.clone().into_bytes()),
                );
            }
            Annotation::Highlight(h) => {
                if let Some(ref coords) = h.coords {
                    if let Some(qp) = Self::parse_quadpoints(coords) {
                        dict.set("QuadPoints", qp);
                    }
                }
            }
            Annotation::Underline(u) => {
                if let Some(ref coords) = u.coords {
                    if let Some(qp) = Self::parse_quadpoints(coords) {
                        dict.set("QuadPoints", qp);
                    }
                }
            }
            Annotation::StrikeOut(s) => {
                if let Some(ref coords) = s.coords {
                    if let Some(qp) = Self::parse_quadpoints(coords) {
                        dict.set("QuadPoints", qp);
                    }
                }
            }
            Annotation::Squiggly(sq) => {
                if let Some(ref coords) = sq.coords {
                    if let Some(qp) = Self::parse_quadpoints(coords) {
                        dict.set("QuadPoints", qp);
                    }
                }
            }
            Annotation::FreeText(f) => {
                dict = self.build_freetext_annotation(document, f)?;
            }
            Annotation::Square(sq) => {
                // square 不只是写“这是个矩形注释”，
                // 还会尽量补显式 AP，让阅读器直接看到我们画好的外观。
                let line_width = sq.width;
                dict.set(
                    "BS",
                    lopdf::Dictionary::from_iter(vec![
                        ("W", lopdf::Object::Real(line_width)),
                        ("S", lopdf::Object::Name(b"S".to_vec())),
                    ]),
                );
                dict.set(
                    "Border",
                    lopdf::Object::Array(vec![
                        lopdf::Object::Integer(0),
                        lopdf::Object::Integer(0),
                        lopdf::Object::Real(line_width),
                    ]),
                );
                dict.set(
                    "RD",
                    lopdf::Object::Array(vec![
                        lopdf::Object::Real(0.0),
                        lopdf::Object::Real(0.0),
                        lopdf::Object::Real(0.0),
                        lopdf::Object::Real(0.0),
                    ]),
                );
                Self::set_interior_color(&mut dict, sq.interior_color.as_deref());
                if let Some(ap_stream) = Self::build_square_ap_stream(sq) {
                    let ap_stream_id = document.add_object(ap_stream);
                    dict.set(
                        "AP",
                        lopdf::Object::Dictionary({
                            let mut ap_dict = lopdf::Dictionary::new();
                            ap_dict.set("N", lopdf::Object::Reference(ap_stream_id));
                            ap_dict
                        }),
                    );
                }
            }
            Annotation::Circle(c) => {
                // circle 的思路和 square 类似：
                // 除了基础字典字段，还会补边框、填充色和显式 AP。
                let line_width = c.width;
                dict.set(
                    "BS",
                    lopdf::Dictionary::from_iter(vec![
                        ("W", lopdf::Object::Real(line_width)),
                        ("S", lopdf::Object::Name(b"S".to_vec())),
                    ]),
                );
                if let Some(ic) = &c.interior_color {
                    if let Some(clr) = Color::from_hex(ic) {
                        dict.set(
                            "IC",
                            lopdf::Object::Array(vec![
                                lopdf::Object::Real(clr.r),
                                lopdf::Object::Real(clr.g),
                                lopdf::Object::Real(clr.b),
                            ]),
                        );
                    }
                }
                if let Some(ap_stream) = Self::build_circle_ap_stream(c) {
                    let ap_stream_id = document.add_object(ap_stream);
                    dict.set(
                        "AP",
                        lopdf::Object::Dictionary({
                            let mut ap_dict = lopdf::Dictionary::new();
                            ap_dict.set("N", lopdf::Object::Reference(ap_stream_id));
                            ap_dict
                        }),
                    );
                }
            }
            Annotation::Line(l) => {
                // line 需要的关键数据是起点、终点，以及两端样式。
                // 如果补了显式 AP，线段和箭头在不同阅读器里会更稳定。
                let line_width = l.width;
                if let (Some(start_str), Some(end_str)) = (&l.start, &l.end) {
                    if let (Some(start), Some(end)) =
                        (Self::parse_point(start_str), Self::parse_point(end_str))
                    {
                        dict.set(
                            "L",
                            lopdf::Object::Array(vec![
                                lopdf::Object::Real(start.0 as f32),
                                lopdf::Object::Real(start.1 as f32),
                                lopdf::Object::Real(end.0 as f32),
                                lopdf::Object::Real(end.1 as f32),
                            ]),
                        );
                    }
                }
                dict.set(
                    "BS",
                    lopdf::Dictionary::from_iter(vec![
                        ("W", lopdf::Object::Real(line_width)),
                        ("S", lopdf::Object::Name(b"S".to_vec())),
                    ]),
                );
                if !l.head_style.is_empty() || !l.tail_style.is_empty() {
                    dict.set(
                        "LE",
                        lopdf::Object::Array(vec![
                            lopdf::Object::Name(if l.head_style.is_empty() {
                                b"None".to_vec()
                            } else {
                                l.head_style.as_bytes().to_vec()
                            }),
                            lopdf::Object::Name(if l.tail_style.is_empty() {
                                b"None".to_vec()
                            } else {
                                l.tail_style.as_bytes().to_vec()
                            }),
                        ]),
                    );
                }
                // 直线的填充色用于填充实心的线端（闭合箭头、圆点、方块）。
                Self::set_interior_color(&mut dict, l.interior_color.as_deref());
                if let Some(ap_stream) = Self::build_line_ap_stream(l) {
                    let ap_stream_id = document.add_object(ap_stream);
                    dict.set(
                        "AP",
                        lopdf::Object::Dictionary({
                            let mut ap_dict = lopdf::Dictionary::new();
                            ap_dict.set("N", lopdf::Object::Reference(ap_stream_id));
                            ap_dict
                        }),
                    );
                }
            }
            Annotation::Polygon(p) => {
                // polygon / polyline 的核心数据是顶点列表。
                // closed=true 时按封闭图形处理，否则按折线处理。
                if let Some(ref vertices_str) = p.vertices {
                    if let Some(verts) = Self::parse_vertices(vertices_str) {
                        dict.set("Vertices", verts);
                    }
                }
                if !p.is_closed
                    && (p.head_style != LineEndingStyle::None
                        || p.tail_style != LineEndingStyle::None)
                {
                    dict.set(
                        "LE",
                        lopdf::Object::Array(vec![
                            lopdf::Object::Name(p.head_style.name().as_bytes().to_vec()),
                            lopdf::Object::Name(p.tail_style.name().as_bytes().to_vec()),
                        ]),
                    );
                }
                if p.is_closed {
                    Self::set_interior_color(&mut dict, p.interior_color.as_deref());
                }
                if let Some(ap_stream) = Self::build_polygon_ap_stream(p) {
                    let ap_stream_id = document.add_object(ap_stream);
                    dict.set(
                        "AP",
                        lopdf::Object::Dictionary({
                            let mut ap_dict = lopdf::Dictionary::new();
                            ap_dict.set("N", lopdf::Object::Reference(ap_stream_id));
                            ap_dict
                        }),
                    );
                }
            }
            Annotation::Ink(ink) => {
                if !ink.ink_list.is_empty() {
                    let inklist_arrays: Vec<lopdf::Object> = ink
                        .ink_list
                        .iter()
                        .filter_map(|gesture| Self::parse_ink_gesture(gesture))
                        .map(lopdf::Object::Array)
                        .collect();
                    if !inklist_arrays.is_empty() {
                        dict.set("InkList", lopdf::Object::Array(inklist_arrays));
                    }
                }
                dict.set(
                    "BS",
                    lopdf::Dictionary::from_iter(vec![
                        ("W", lopdf::Object::Real(ink.width)),
                        ("S", lopdf::Object::Name(b"S".to_vec())),
                    ]),
                );
            }
            Annotation::Stamp(s) => {
                if s.icon.is_empty() {
                    dict.set("Name", lopdf::Object::Name(b"Approved".to_vec()));
                } else {
                    dict.set("Name", lopdf::Object::Name(s.icon.clone().into_bytes()));
                }
                if let Some(ap_stream) = self.build_stamp_ap_stream(document, s)? {
                    let ap_stream_id = document.add_object(ap_stream);
                    dict.set(
                        "AP",
                        lopdf::Object::Dictionary({
                            let mut ap_dict = lopdf::Dictionary::new();
                            ap_dict.set("N", lopdf::Object::Reference(ap_stream_id));
                            ap_dict
                        }),
                    );
                }
            }
            Annotation::Link(link) => Self::build_link_fields(&mut dict, link)?,
            Annotation::Caret(caret) => {
                dict.set(
                    "Sy",
                    lopdf::Object::Name(match caret.symbol {
                        CaretSymbol::None => b"None".to_vec(),
                        CaretSymbol::P => b"P".to_vec(),
                    }),
                );
                if let Some(fringe) = &caret.fringe {
                    if [fringe.left, fringe.bottom, fringe.right, fringe.top]
                        .iter()
                        .any(|n| !n.is_finite() || *n < 0.0 || !(*n as f32).is_finite())
                    {
                        return Err(PdfXmlError::PdfProcessing("无效 Caret fringe".into()));
                    }
                    dict.set("RD", lopdf::Object::Array(fringe.to_pdf_array()));
                }
                if let Some(stream) = Self::build_caret_appearance(caret) {
                    let id = document.add_object(stream);
                    let mut appearance = lopdf::Dictionary::new();
                    appearance.set("N", lopdf::Object::Reference(id));
                    dict.set("AP", appearance);
                }
            }
            Annotation::Popup(p) => {
                if p.open {
                    dict.set("Open", lopdf::Object::Boolean(true));
                }
            }
        }

        if let Some(width) = Self::border_width(annotation) {
            Self::apply_border_fields(&mut dict, annotation.base(), width);
        }
        if matches!(
            annotation,
            Annotation::Square(_)
                | Annotation::Circle(_)
                | Annotation::Line(_)
                | Annotation::Polygon(_)
        ) {
            Self::apply_shape_appearance_properties(document, &dict, base)?;
        }
        Ok(dict)
    }

    /// 把十六进制填充色写成 PDF 的 `/IC`；颜色无效或没给时不写。
    fn set_interior_color(dict: &mut lopdf::Dictionary, color: Option<&str>) {
        if let Some(color) = color.and_then(Color::from_hex) {
            dict.set(
                "IC",
                lopdf::Object::Array(vec![
                    lopdf::Object::Real(color.r),
                    lopdf::Object::Real(color.g),
                    lopdf::Object::Real(color.b),
                ]),
            );
        }
    }

    // 把 XFDF 的 `coords`（`x1,y1,…,x4,y4`，每 8 个数是一个四边形）转成 PDF 的 `/QuadPoints` 数组。
    // 个数不是 8 的倍数、或者有解析不了的数时不写这个字段，并告警。
    fn parse_quadpoints(coords: &str) -> Option<lopdf::Object> {
        let parts: Vec<&str> = coords.split(',').collect();
        if parts.len() < 8 || !parts.len().is_multiple_of(8) {
            warn!("无效的 QuadPoints 坐标数: {} (需要是8的倍数)", parts.len());
            return None;
        }
        let values: Vec<lopdf::Object> = parts
            .iter()
            .filter_map(|s| {
                s.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && (*v as f32).is_finite())
            })
            .map(|v| lopdf::Object::Real(v as f32))
            .collect();
        if values.len() == parts.len() {
            Some(lopdf::Object::Array(values))
        } else {
            None
        }
    }

    // 解析 `x,y` 形式的一个点。
    fn parse_point(point_str: &str) -> Option<(f64, f64)> {
        let parts: Vec<&str> = point_str.split(',').collect();
        if parts.len() != 2 {
            return None;
        }
        let x = parts[0].trim().parse::<f64>().ok()?;
        let y = parts[1].trim().parse::<f64>().ok()?;
        Some((x, y))
    }

    fn parse_vertices(vertices_str: &str) -> Option<lopdf::Object> {
        // 分隔符：点之间可以是空格或分号，坐标之间是逗号。
        let values: Vec<lopdf::Object> = vertices_str
            .split(|c: char| c == ';' || c.is_whitespace())
            .flat_map(|pair| pair.split(','))
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .map(|v| lopdf::Object::Real(v as f32))
            .collect();
        if values.is_empty() || !values.len().is_multiple_of(2) {
            return None;
        }
        Some(lopdf::Object::Array(values))
    }

    // 把一笔墨迹（`x,y;x,y;…`）转成 PDF 的点数组。解析不了的点直接跳过；一个点都没有时返回 `None`。
    fn parse_ink_gesture(gesture: &str) -> Option<Vec<lopdf::Object>> {
        let points: Vec<lopdf::Object> = gesture
            .split(';')
            .filter_map(|pair| {
                let parts: Vec<&str> = pair.split(',').collect();
                if parts.len() >= 2 {
                    let x = parts[0].trim().parse::<f64>().ok()?;
                    let y = parts[1].trim().parse::<f64>().ok()?;
                    Some(vec![
                        lopdf::Object::Real(x as f32),
                        lopdf::Object::Real(y as f32),
                    ])
                } else {
                    None
                }
            })
            .flatten()
            .collect();
        if points.is_empty() {
            None
        } else {
            Some(points)
        }
    }

    fn add_annotations_to_page(
        &mut self,
        document: &mut lopdf::Document,
        page_id: lopdf::ObjectId,
        annotations: &[&Annotation],
        _font_id: lopdf::ObjectId,
    ) -> Result<()> {
        let new_ids = self.create_annotation_objects(document, annotations)?;
        let new_refs: Vec<lopdf::Object> = new_ids
            .iter()
            .map(|id| lopdf::Object::Reference(*id))
            .collect();

        for annot_id in &new_ids {
            if let Some(lopdf::Object::Dictionary(dict)) =
                document.objects.get_mut(&(annot_id.0, annot_id.1))
            {
                dict.set("P", lopdf::Object::Reference(page_id));
            }
        }

        let (existing_annots, indirect_annots) = {
            let page_dict = document
                .get_object(page_id)?
                .as_dict()
                .map_err(|e| PdfXmlError::PdfProcessing(format!("无效页面对象: {}", e)))?;
            let annots = page_dict.get(b"Annots").ok();
            (
                annots.and_then(|o| o.as_array().ok().cloned()),
                annots.and_then(|o| o.as_reference().ok()),
            )
        };

        // /Annots 可以是页面里的直接数组，也可以是指向间接对象的引用（很多阅读器保存时这样写）。
        // 间接引用时必须在原数组上追加；换成新的直接数组会把原有注释全部丢掉。
        if let Some(annots_id) = indirect_annots {
            if let Some(lopdf::Object::Array(existing)) = document.objects.get_mut(&annots_id) {
                existing.extend(new_refs.iter().cloned());
                return Ok(());
            }
        }

        let new_annots = if let Some(mut arr) = existing_annots {
            arr.extend(new_refs);
            arr
        } else {
            new_refs
        };

        if let Some(lopdf::Object::Dictionary(dict)) =
            document.objects.get_mut(&(page_id.0, page_id.1))
        {
            dict.set("Annots", lopdf::Object::Array(new_annots));
        }

        Ok(())
    }

    // 给新建的页面搭文档结构：`/Pages` 节点挂上所有页面，`/Catalog` 指向它，再写进 trailer 的 `/Root`。
    fn setup_document_structure(
        &self,
        document: &mut lopdf::Document,
        page_ids: &[lopdf::ObjectId],
    ) -> Result<()> {
        let kids: Vec<lopdf::Object> = page_ids
            .iter()
            .map(|id| lopdf::Object::Reference(*id))
            .collect();
        let pg_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"Pages".to_vec())),
            ("Kids", lopdf::Object::Array(kids)),
            ("Count", lopdf::Object::Integer(page_ids.len() as i64)),
        ]);
        let pg_id = document.add_object(pg_dict);

        for id in page_ids {
            if let Some(lopdf::Object::Dictionary(dict)) = document.objects.get_mut(&(id.0, id.1)) {
                dict.set("Parent", lopdf::Object::Reference(pg_id));
            }
        }

        let catalog_id = document.add_object(lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"Catalog".to_vec())),
            ("Pages", lopdf::Object::Reference(pg_id)),
        ]));
        document
            .trailer
            .set("Root", lopdf::Object::Reference(catalog_id));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn test_contains_chinese() {
        assert!(contains_chinese("Hello 世界"));
        assert!(!contains_chinese("Hello World"));
    }

    #[test]
    fn test_to_utf16be() {
        let bytes = to_utf16be("你好");
        assert_eq!(bytes[0], 0xFE);
        assert_eq!(bytes[1], 0xFF);
        assert_eq!(bytes.len(), 6);
    }

    #[test]
    fn test_escape_pdf_literal_string() {
        assert_eq!(escape_pdf_literal_string("(a)\\b"), "\\(a\\)\\\\b");
    }

    #[test]
    fn test_parse_alignment_from_style_with_spaces() {
        assert_eq!(
            parse_alignment_from_style(Some("font:12px; text-align: center; color:#000")),
            1
        );
        assert_eq!(parse_alignment_from_style(Some("text-align : right")), 2);
        assert_eq!(parse_alignment_from_style(Some("font-weight:bold")), 0);
    }

    #[test]
    fn test_freetext_ap_should_use_requested_font() {
        let annotation = FreeTextAnnotation {
            base: AnnotationBase {
                name: None,
                page: 0,
                rect: Some(Rect {
                    left: 100.0,
                    bottom: 100.0,
                    right: 240.0,
                    top: 160.0,
                }),
                title: None,
                subject: None,
                contents: Some("Hello font".to_string()),
                creation_date: None,
                modification_date: None,
                color: None,
                opacity: 1.0,
                flags: 0,
                intent: None,
                border_style: None,
                dashes: None,
                extra: HashMap::new(),
            },
            default_style: None,
            default_appearance: Some("/Courier 14 Tf".to_string()),
            text_color: None,
            align: 0,
            callout: None,
            fringe: None,
            head_style: LineEndingStyle::None,
            width: 0.0,
        };

        let mut document = lopdf::Document::with_version("1.5");
        let exporter = PdfAnnotationExporter::new();
        let dict = exporter
            .build_freetext_annotation(&mut document, &annotation)
            .unwrap();

        let ap = dict.get(b"AP").unwrap().as_dict().unwrap();
        let ap_id = match ap.get(b"N").unwrap() {
            lopdf::Object::Reference(id) => *id,
            other => panic!("Expected appearance stream reference, got {:?}", other),
        };
        let stream = document.get_object(ap_id).unwrap().as_stream().unwrap();
        let content = String::from_utf8_lossy(&stream.content);
        assert!(content.contains("/Courier 14 Tf"));

        let resources = stream.dict.get(b"Resources").unwrap().as_dict().unwrap();
        let fonts = resources.get(b"Font").unwrap().as_dict().unwrap();
        let font = fonts.get(b"Courier").unwrap().as_dict().unwrap();
        assert_eq!(
            font.get(b"BaseFont").unwrap().as_name().unwrap(),
            b"Courier"
        );
    }

    #[test]
    fn test_quadratic_curve_conversion_uses_current_point() {
        let mut builder = GlyphPathBuilder::new();
        builder.move_to(10.0, 20.0);
        builder.quad_to(16.0, 26.0, 30.0, 40.0);
        assert!(builder.path.contains("14 24 20.666666 30.666666 30 40 c"));
    }

    #[test]
    fn test_circle_annotation_should_emit_explicit_ap() {
        let circle = CircleAnnotation {
            base: AnnotationBase {
                name: None,
                page: 0,
                rect: Some(Rect {
                    left: 100.0,
                    bottom: 100.0,
                    right: 180.0,
                    top: 160.0,
                }),
                title: None,
                subject: None,
                contents: None,
                creation_date: None,
                modification_date: None,
                color: Some("#E44234".to_string()),
                opacity: 1.0,
                flags: 0,
                intent: None,
                border_style: None,
                dashes: None,
                extra: HashMap::new(),
            },
            width: 2.0,
            interior_color: Some("#FFF2CC".to_string()),
        };

        let mut document = lopdf::Document::with_version("1.5");
        let exporter = PdfAnnotationExporter::new();
        let dict = exporter
            .build_annotation(&mut document, &Annotation::Circle(circle))
            .unwrap();

        assert!(dict.get(b"AP").is_ok(), "circle 应补显式 AP");
    }

    #[test]
    fn test_line_annotation_should_emit_explicit_ap() {
        let line = LineAnnotation {
            base: AnnotationBase {
                name: None,
                page: 0,
                rect: Some(Rect {
                    left: 100.0,
                    bottom: 100.0,
                    right: 220.0,
                    top: 180.0,
                }),
                title: None,
                subject: None,
                contents: None,
                creation_date: None,
                modification_date: None,
                color: Some("#E44234".to_string()),
                opacity: 1.0,
                flags: 0,
                intent: None,
                border_style: None,
                dashes: None,
                extra: HashMap::new(),
            },
            start: Some("110,110".to_string()),
            end: Some("210,170".to_string()),
            head_style: "OpenArrow".to_string(),
            tail_style: "ClosedArrow".to_string(),
            width: 2.0,
            interior_color: None,
        };

        let mut document = lopdf::Document::with_version("1.5");
        let exporter = PdfAnnotationExporter::new();
        let dict = exporter
            .build_annotation(&mut document, &Annotation::Line(line.clone()))
            .unwrap();

        assert!(dict.get(b"AP").is_ok(), "line 应补显式 AP");
        let ap = PdfAnnotationExporter::build_line_ap_stream(&line).unwrap();
        let stream = ap.as_stream().unwrap();
        let content = String::from_utf8_lossy(&stream.content);
        assert!(
            content.contains("B\n") || content.matches("S\n").count() >= 2,
            "line 端点应写入 AP 图形"
        );
    }

    #[test]
    fn test_polygon_annotation_should_emit_explicit_ap() {
        let polygon = PolygonAnnotation {
            base: AnnotationBase {
                name: None,
                page: 0,
                rect: Some(Rect {
                    left: 100.0,
                    bottom: 100.0,
                    right: 220.0,
                    top: 220.0,
                }),
                title: None,
                subject: None,
                contents: None,
                creation_date: None,
                modification_date: None,
                color: Some("#E44234".to_string()),
                opacity: 1.0,
                flags: 0,
                intent: None,
                border_style: None,
                dashes: None,
                extra: HashMap::new(),
            },
            vertices: Some("110,110 210,120 180,210 120,200".to_string()),
            is_closed: true,
            width: 1.0,
            interior_color: None,
            head_style: LineEndingStyle::None,
            tail_style: LineEndingStyle::None,
        };

        let mut document = lopdf::Document::with_version("1.5");
        let exporter = PdfAnnotationExporter::new();
        let dict = exporter
            .build_annotation(&mut document, &Annotation::Polygon(polygon))
            .unwrap();

        assert!(dict.get(b"AP").is_ok(), "polygon 应补显式 AP");
        assert_eq!(dict.get(b"Subtype").unwrap().as_name().unwrap(), b"Polygon");
    }

    #[test]
    fn test_polyline_xfdf_should_emit_polyline_ap() {
        let xml = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>",
            "<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">",
            "  <annots>",
            "    <polyline page=\"0\" rect=\"100,100,220,220\" color=\"#E44234\" vertices=\"110,110 210,120 180,210\"/>",
            "  </annots>",
            "</xfdf>"
        );

        let doc = XfdfDocument::parse(xml).unwrap();
        assert_eq!(doc.annotations.len(), 1);

        let mut document = lopdf::Document::with_version("1.5");
        let exporter = PdfAnnotationExporter::new();
        let dict = exporter
            .build_annotation(&mut document, &doc.annotations[0])
            .unwrap();

        assert!(dict.get(b"AP").is_ok(), "polyline 应补显式 AP");
        assert_eq!(
            dict.get(b"Subtype").unwrap().as_name().unwrap(),
            b"PolyLine"
        );
    }
}
