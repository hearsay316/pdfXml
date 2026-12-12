use crate::error::{PdfXmlError, Result};
use log::warn;
use lopdf::Document;
use std::fs;
use std::path::Path;

// 把整个 PDF 读进内存并解析。正常文件走标准路径；
// 个别工具生成的 PDF 在交叉引用表上不合规范（见 inline_xref_separator），先按原样解析失败后再做一次兼容尝试。
pub(super) fn load_document(input_path: &Path) -> Result<Document> {
    let mut bytes = fs::read(input_path)
        .map_err(|error| PdfXmlError::PdfProcessing(format!("加载PDF失败: {error}")))?;
    let original_error = match Document::load_mem(&bytes) {
        Ok(document) => return Ok(document),
        Err(error) => error,
    };

    // 只有“结构解析”失败才值得做兼容重试；文件损坏、加密之类的问题重试也没有用。
    if matches!(&original_error, lopdf::Error::Parse(_)) {
        if let Some(separator) = inline_xref_separator(&bytes) {
            // 把 `xref` 后面那个分隔符换成换行。只改内存里的这一个字节，长度不变，
            // 所以对象在文件里的偏移都不受影响；原文件一个字节都不动。
            bytes[separator] = b'\n';
            return match Document::load_mem(&bytes) {
                Ok(document) => {
                    warn!("PDF 兼容读取：xref 与首个分段共行，在内存中兼容其分隔符；原文件和对象偏移未改变");
                    Ok(document)
                }
                Err(error) => Err(PdfXmlError::PdfProcessing(format!(
                    "加载PDF失败: {original_error}；xref 分隔符兼容重试失败: {error}"
                ))),
            };
        }
    }

    Err(PdfXmlError::PdfProcessing(format!(
        "加载PDF失败: {original_error}"
    )))
}

// 找出需要兼容的位置：文件末尾 `startxref` 指向的传统交叉引用表里，`xref` 关键字和第一行分段
//（`xref 0 10`）写在了同一行。规范要求 `xref` 后面紧跟换行，有的生成工具用空格代替，
// 严格的解析器会在这里失败。只有文件确实存在这种写法时，才返回 `xref` 后面那个分隔符的位置。
fn inline_xref_separator(bytes: &[u8]) -> Option<usize> {
    let header_offset = bytes.windows(5).position(|window| window == b"%PDF-")?;
    let document = &bytes[header_offset..];
    let eof_offset = document.windows(5).rposition(|window| window == b"%%EOF")?;
    let footer_offset = document[..eof_offset]
        .windows(9)
        .rposition(|window| window == b"startxref")?;
    if footer_offset == 0 || !is_pdf_whitespace(document[footer_offset - 1]) {
        return None;
    }

    if !is_pdf_whitespace(*document.get(footer_offset + 9)?) {
        return None;
    }
    let mut fields = document[footer_offset + 9..eof_offset]
        .split(|byte| is_pdf_whitespace(*byte))
        .filter(|field| !field.is_empty());
    let offset_field = fields.next()?;
    if fields.next().is_some() || !offset_field.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let xref_offset = std::str::from_utf8(offset_field)
        .ok()?
        .parse::<usize>()
        .ok()?;
    if xref_offset >= footer_offset {
        return None;
    }

    let section = &document[xref_offset..footer_offset];
    if !section.starts_with(b"xref")
        || !matches!(section.get(4), Some(b' ' | b'\t'))
        || !section.get(5).is_some_and(u8::is_ascii_digit)
    {
        return None;
    }
    Some(header_offset + xref_offset + 4)
}

fn is_pdf_whitespace(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | 12 | b'\r' | b' ')
}
