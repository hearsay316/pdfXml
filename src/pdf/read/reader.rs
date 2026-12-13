use crate::error::{PdfXmlError, Result};
use log::warn;
use lopdf::xref::XrefRecovery;
use lopdf::Document;
use std::fs;
use std::path::Path;

// 把整个 PDF 读进内存并解析。只接受照文件原样读出来的交叉引用表，
// 唯一的例外是一种已知的不规范写法（见 inline_xref_separator），在内存里兼容它。
pub(in crate::pdf) fn load_document(input_path: &Path) -> Result<Document> {
    let mut bytes = fs::read(input_path)
        .map_err(|error| PdfXmlError::PdfProcessing(format!("加载PDF失败: {error}")))?;

    if let Some(separator) = inline_xref_separator(&bytes) {
        // 把 `xref` 后面那个分隔符换成换行。只改内存里的这一个字节，长度不变，
        // 所以对象在文件里的偏移都不受影响；原文件一个字节都不动。
        bytes[separator] = b'\n';
        return match read_as_written(&bytes) {
            Ok(document) => {
                warn!("PDF 兼容读取：xref 与首个分段共行，在内存中兼容其分隔符；原文件和对象偏移未改变");
                Ok(document)
            }
            Err(reason) => Err(PdfXmlError::PdfProcessing(format!(
                "加载PDF失败: {reason}（xref 和分段号共行的文件，在内存里做过兼容仍然读不了）"
            ))),
        };
    }

    read_as_written(&bytes)
        .map_err(|reason| PdfXmlError::PdfProcessing(format!("加载PDF失败: {reason}")))
}

// 读不出交叉引用表时，lopdf 不报错，而是自己修：偏移写错了就用旁边找到的那一段，
// 实在找不到就扫描整个文件重建一份。重建出来的对象可能缺失，也可能来自较早的修订。
// 这两种结果都不采用，照 0.2.x 的做法报错。
fn read_as_written(bytes: &[u8]) -> std::result::Result<Document, String> {
    match Document::load_mem(bytes) {
        Ok(document) => match document.xref_recovery {
            None => Ok(document),
            Some(XrefRecovery::OffsetCorrected) => {
                Err("交叉引用表的位置写错了".to_string())
            }
            Some(_) => Err(
                "交叉引用表读不出来；可以扫描整个文件重建一份，但重建的结果可能缺少对象，或者用的是较早的修订"
                    .to_string(),
            ),
        },
        Err(error) => Err(error.to_string()),
    }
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
